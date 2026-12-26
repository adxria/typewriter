#![windows_subsystem = "windows"]

mod canvas;
mod clipboard;
mod hotkey;
mod overlay;
mod reader;
mod tray;

use std::{
    cell::{Cell, OnceCell},
    process::Command as Process,
    sync::Arc,
};

use anyhow::{Context, Error, Result, ensure};
use typewriter::{
    config::{self, Config, Output, Paths},
    history::{History, NewLine, Source},
    server::{self, Page},
};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
                MB_ICONERROR, MSG, MessageBoxW, PostQuitMessage, RegisterClassW,
                RegisterWindowMessageW, SW_SHOWNORMAL, TranslateMessage, WINDOW_EX_STYLE,
                WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW, WS_POPUP,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use hotkey::Hotkey;
use reader::{Reader, Report, WM_REPORT};
use tray::{Command, Tray, WM_TRAY};

struct App {
    window: HWND,
    paths: Paths,
    tray: Tray,
    hotkey: Hotkey,
    reader: Reader,
    history: Arc<History>,
    output: Cell<Output>,
    /// The address of the page, or why there is none.
    page: Result<String>,
    /// The second click of a double-click is not over yet.
    is_double_click: Cell<bool>,
    taskbar_restarted: u32,
}

thread_local! {
    /// Window messages arrive in a plain function, which finds the app here.
    static APP: OnceCell<App> = const { OnceCell::new() };
}

fn main() {
    if let Err(error) = run() {
        let text = HSTRING::from(format!("{error:#}"));
        unsafe { MessageBoxW(None, &text, w!("typewriter"), MB_ICONERROR) };
    }
}

fn run() -> Result<()> {
    unsafe {
        // Without this, Windows would hand out scaled coordinates.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;

        let _instance = CreateMutexW(None, false, w!("Local\\typewriter"))?;
        ensure!(
            GetLastError() != ERROR_ALREADY_EXISTS,
            "typewriter is already running. Look for its icon near the clock."
        );

        let paths = Paths::find()?;
        let config = Config::load(&paths.config)?;
        let history = Arc::new(History::open(paths.history.clone())?);
        overlay::register();
        let window = create_window()?;
        let page = Page {
            history: history.clone(),
            config: paths.config.clone(),
            shortcut: config.shortcut.clone(),
            language: config.language,
        };
        let page = server::start(page, config.port)
            .map(|address| format!("http://{address}"))
            .with_context(|| {
                format!(
                    "Another program may already use port {}. Choose a different one in the settings.",
                    config.port
                )
            });
        let app = App {
            window,
            tray: Tray::new(window, format!("typewriter: {}", config.shortcut))?,
            hotkey: Hotkey::register(window, config.shortcut.clone())?,
            reader: Reader::start(paths.screen_ai.clone(), config.language, window),
            history,
            output: Cell::new(config.output),
            page,
            is_double_click: Cell::new(false),
            paths,
            taskbar_restarted: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        if app.hotkey.taken {
            app.tray.notify(
                &format!("{} is already taken", config.shortcut),
                "Another program uses this shortcut too. Choose a different one in the settings.",
            );
        }
        // Tells the user if there is no page.
        app.page_address();
        APP.with(|cell| cell.set(app).ok().context("the app was started twice"))?;

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

unsafe fn create_window() -> Result<HWND> {
    unsafe {
        let class_name = w!("typewriter");
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&class);
        // Never shown. It only receives messages.
        Ok(CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            class_name,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )?)
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = APP.with(|app| app.get().is_some_and(|app| app.handle(message, lparam)));
    if handled {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }
}

impl App {
    fn handle(&self, message: u32, lparam: LPARAM) -> bool {
        match message {
            _ if self.hotkey.is_pressed(message, lparam) => self.grab(),
            WM_REPORT => self.deliver(unsafe { reader::take_report(lparam) }),
            WM_TRAY => match lparam.0 as u32 {
                WM_LBUTTONDBLCLK => self.is_double_click.set(true),
                WM_LBUTTONUP if !self.is_double_click.take() => self.open_page(),
                WM_RBUTTONUP => self.open_menu(),
                _ => {}
            },
            WM_DESTROY => {
                self.tray.remove();
                unsafe { PostQuitMessage(0) };
            }
            _ if message == self.taskbar_restarted => {
                self.tray.show();
            }
            _ => return false,
        }
        true
    }

    fn grab(&self) {
        // Pressing the shortcut again closes the frozen screen.
        if overlay::cancel() {
            return;
        }
        match overlay::select() {
            Ok(Some(selection)) => self.reader.read(selection),
            Ok(None) => {}
            Err(error) => self.complain("Could not freeze the screen", &error),
        }
    }

    fn deliver(&self, report: Report) {
        let grab = match report {
            Ok(grab) => grab,
            Err(error) => return self.complain("Could not read the text", &error),
        };
        if grab.text.is_empty() {
            self.tray
                .notify("No text found", "Try a slightly larger box.");
            return;
        }
        let output = self.output.get();
        if output.to_clipboard()
            && let Err(error) = clipboard::set_text(self.window, &grab.text)
        {
            self.complain("Could not copy the text", &error);
        }
        if output.to_page() {
            let line = NewLine {
                text: grab.text,
                label: None,
                game: grab.game,
            };
            if let Err(error) = self.history.add(line, Source::Grab) {
                self.complain("Could not send the text to the page", &error);
            }
        }
    }

    fn complain(&self, title: &str, error: &Error) {
        self.tray.notify(title, &format!("{error:#}"));
    }

    fn page_address(&self) -> Option<HSTRING> {
        match &self.page {
            Ok(address) => Some(address.into()),
            Err(error) => {
                self.complain("The page does not work", error);
                None
            }
        }
    }

    fn open_page(&self) {
        let Some(address) = self.page_address() else {
            return;
        };
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &address,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // Numbers up to 32 are errors.
        if result.0 as usize <= 32 {
            self.tray.notify(
                "Could not open the page",
                &format!("Open {address} instead."),
            );
        }
    }

    fn change_output(&self, output: Output) {
        self.output.set(output);
        if let Err(error) = config::save_output(&self.paths.config, output) {
            self.complain("Could not save this setting", &error);
        }
    }

    fn open_menu(&self) {
        match self.tray.show_menu(self.output.get()) {
            Ok(Some(Command::OpenPage)) => self.open_page(),
            Ok(Some(Command::Output(output))) => self.change_output(output),
            Ok(Some(Command::Settings)) => {
                if let Err(error) = Process::new("notepad.exe").arg(&self.paths.config).spawn() {
                    self.tray
                        .notify("Could not open the settings", &error.to_string());
                }
            }
            Ok(Some(Command::Quit)) => unsafe {
                let _ = DestroyWindow(self.window);
            },
            Ok(None) | Err(_) => {}
        }
    }
}
