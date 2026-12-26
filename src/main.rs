#![windows_subsystem = "windows"]

mod canvas;
mod clipboard;
mod overlay;
mod reader;
mod tray;

use std::{cell::OnceCell, process::Command as Process};

use anyhow::{Context, Result, ensure};
use typewriter::{
    config::{Config, Paths},
    shortcut::Shortcut,
};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{
                HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
                RegisterHotKey,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
                MB_ICONERROR, MSG, MessageBoxW, PostQuitMessage, RegisterClassW,
                RegisterWindowMessageW, TranslateMessage, WINDOW_EX_STYLE, WM_DESTROY, WM_HOTKEY,
                WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW, WS_POPUP,
            },
        },
    },
    core::{HSTRING, w},
};

use reader::{Reader, Report, WM_REPORT};
use tray::{Command, Tray, WM_TRAY};

const HOTKEY_ID: i32 = 1;

struct App {
    window: HWND,
    paths: Paths,
    tray: Tray,
    reader: Reader,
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
        let config = Config::load(&paths)?;
        overlay::register();
        let window = create_window()?;
        let app = App {
            window,
            tray: Tray::new(window, format!("typewriter: {}", config.shortcut))?,
            reader: Reader::start(paths.screen_ai.clone(), config.language, window),
            paths,
            taskbar_restarted: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        if register_shortcut(window, &config.shortcut).is_err() {
            app.tray.notify(
                &format!("{} is already taken", config.shortcut),
                "Another program uses this shortcut. Choose a different one in the settings.",
            );
        }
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

fn register_shortcut(window: HWND, shortcut: &Shortcut) -> windows::core::Result<()> {
    let modifiers = [
        (shortcut.alt, MOD_ALT),
        (shortcut.ctrl, MOD_CONTROL),
        (shortcut.shift, MOD_SHIFT),
        (shortcut.win, MOD_WIN),
    ]
    .into_iter()
    .filter(|(used, _)| *used)
    .fold(MOD_NOREPEAT, |all: HOT_KEY_MODIFIERS, (_, one)| all | one);
    unsafe { RegisterHotKey(Some(window), HOTKEY_ID, modifiers, shortcut.key.into()) }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = APP.with(|app| {
        app.get()
            .is_some_and(|app| app.handle(message, wparam, lparam))
    });
    if handled {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }
}

impl App {
    fn handle(&self, message: u32, _wparam: WPARAM, lparam: LPARAM) -> bool {
        match message {
            WM_HOTKEY => self.grab(),
            WM_REPORT => self.deliver(unsafe { reader::take_report(lparam) }),
            WM_TRAY if matches!(lparam.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP) => self.open_menu(),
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
            Ok(Some(picture)) => self.reader.read(picture),
            Ok(None) => {}
            Err(error) => self
                .tray
                .notify("Could not freeze the screen", &format!("{error:#}")),
        }
    }

    fn deliver(&self, report: Report) {
        let result = match report {
            Ok(text) if text.is_empty() => {
                self.tray
                    .notify("No text found", "Try a slightly larger box.");
                Ok(())
            }
            Ok(text) => clipboard::set_text(self.window, &text),
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            self.tray
                .notify("Could not read the text", &format!("{error:#}"));
        }
    }

    fn open_menu(&self) {
        match self.tray.show_menu() {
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
