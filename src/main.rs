#![windows_subsystem = "windows"]

mod canvas;
mod clipboard;
mod hotkey;
mod overlay;
mod post;
mod reader;
mod tray;

use std::{
    cell::{Cell, OnceCell, RefCell},
    process::Command as Process,
    sync::Arc,
};

use anyhow::{Context, Error, Result, ensure};
use typewriter::{
    config::{self, Config, Output, Paths},
    history::{History, NewLine, Source},
    photographer::{Photographer, Subject},
    recorder::{News, Recorder},
    server::{Event, Page},
    shortcut::Shortcut,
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
                RegisterWindowMessageW, SW_SHOWNORMAL, TranslateMessage, WINDOW_EX_STYLE, WM_APP,
                WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW, WS_POPUP,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use hotkey::{Hotkey, Task, WM_SHORTCUT};
use post::Target;
use reader::{Reader, Reading, Report, WM_REPORT};
use tray::{Command, Tray, WM_TRAY};

/// Posted to the window with an [`Event`] when the page wants something.
const WM_PAGE: u32 = WM_APP + 3;

/// Posted to the window with a [`Problem`] when something fails in the background.
const WM_PROBLEM: u32 = WM_APP + 5;

/// What does not work, and why.
type Problem = (&'static str, Error);

struct App {
    window: HWND,
    paths: Paths,
    tray: Tray,
    hotkey: Hotkey,
    reader: Reader,
    photographer: Photographer,
    recorder: Recorder,
    history: Arc<History>,
    config: RefCell<Config>,
    /// The page, or why there is none.
    page: Result<Arc<Page>>,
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
        let target = Target::window(window);
        let page = Page::start(
            history.clone(),
            paths.config.clone(),
            config.port,
            move |event| target.post::<Event>(WM_PAGE, event),
        )
        .with_context(|| {
            format!(
                "Another program may already use port {}. Choose a different one in the settings.",
                config.port
            )
        });
        let app = App {
            window,
            tray: Tray::new(window, tip(config.shortcut.as_ref()))?,
            hotkey: Hotkey::start(target, config.shortcut.clone())?,
            reader: Reader::start(paths.screen_ai.clone(), target),
            photographer: Photographer::start(history.clone(), move |error| {
                target.post::<Problem>(WM_PROBLEM, ("Could not take a picture", error));
            }),
            recorder: Recorder::start(history.clone(), move |error| {
                let title = "Could not record the sound of the game";
                target.post::<Problem>(WM_PROBLEM, (title, error));
            }),
            history,
            config: RefCell::new(config),
            page,
            is_double_click: Cell::new(false),
            paths,
            taskbar_restarted: RegisterWindowMessageW(w!("TaskbarCreated")),
        };

        if let Err(error) = &app.page {
            app.complain("The page does not work", error);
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

fn tip(shortcut: Option<&Shortcut>) -> String {
    match shortcut {
        Some(shortcut) => format!("typewriter: {shortcut}"),
        None => "typewriter: shortcut turned off".to_owned(),
    }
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
            WM_SHORTCUT => self.grab(),
            WM_REPORT => self.deliver(unsafe { post::take::<Report>(lparam) }),
            WM_PAGE => match unsafe { post::take::<Event>(lparam) } {
                Event::Changed(config) => self.apply(config),
                Event::Record(answer) => self.hotkey.send(Task::Record(answer)),
                Event::StopRecording => self.hotkey.send(Task::StopRecording),
                Event::Picture(line, process, time) => {
                    if self.config.borrow().pictures {
                        self.photographer
                            .take(line, Subject::Program(process, time));
                    }
                }
                // Lines that have started before the sound was turned off still
                // need their end.
                Event::Sound(time, news) => {
                    if self.config.borrow().sound || matches!(news, News::Changed(..)) {
                        self.recorder.tell(time, news);
                    }
                }
            },
            WM_PROBLEM => {
                let (title, error) = unsafe { post::take::<Problem>(lparam) };
                self.complain(title, &error);
            }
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
        // Letting go of Alt or Win alone would open a menu, and the other
        // programs did not get the rest of the shortcut.
        overlay::send_unassigned_key();
        // Pressing the shortcut again closes the frozen screen.
        if overlay::cancel() {
            return;
        }
        let with_scene = {
            let config = self.config.borrow();
            config.pictures && config.output.to_page()
        };
        match overlay::select(with_scene) {
            Ok(Some(grab)) => {
                let language = self.config.borrow().language;
                self.reader.read(grab, language);
            }
            Ok(None) => {}
            Err(error) => self.complain("Could not freeze the screen", &error),
        }
    }

    fn deliver(&self, report: Report) {
        let Reading { text, scene } = match report {
            Ok(reading) => reading,
            Err(error) => return self.complain("Could not read the text", &error),
        };
        if text.is_empty() {
            self.tray
                .notify("No text found", "Try a slightly larger box.");
            return;
        }
        let (output, category) = {
            let config = self.config.borrow();
            (config.output, config.category.clone())
        };
        if output.to_clipboard()
            && let Err(error) = clipboard::set_text(self.window, &text)
        {
            self.complain("Could not copy the text", &error);
        }
        if output.to_page() {
            let line = NewLine {
                text,
                game: Some(category),
                ..NewLine::default()
            };
            match self.history.add(line, Source::Grab) {
                Ok(line) => {
                    if let Some(scene) = scene {
                        self.photographer.take(line, Subject::Scene(scene));
                    }
                }
                Err(error) => self.complain("Could not send the text to the page", &error),
            }
        }
    }

    fn complain(&self, title: &str, error: &Error) {
        self.tray.notify(title, &format!("{error:#}"));
    }

    /// The page has saved these settings already.
    fn apply(&self, config: Config) {
        self.tray.set_tip(tip(config.shortcut.as_ref()));
        self.hotkey.send(Task::Change(config.shortcut.clone()));
        self.config.replace(config);
    }

    fn open_page(&self) {
        match &self.page {
            Ok(page) => self.open(&format!("http://{}", page.address())),
            Err(error) => self.complain("The page does not work", error),
        }
    }

    fn open_settings(&self) {
        if let Ok(page) = &self.page {
            return self.open(&format!("http://{}/#settings", page.address()));
        }
        // Without the page, its port can only be changed in the file.
        if let Err(error) = Process::new("notepad.exe").arg(&self.paths.config).spawn() {
            self.tray
                .notify("Could not open the settings", &error.to_string());
        }
    }

    fn open(&self, address: &str) {
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(address),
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
        self.config.borrow_mut().output = output;
        if let Err(error) = config::update(&self.paths.config, |config| config.output = output) {
            self.complain("Could not save this setting", &error);
        }
    }

    fn open_menu(&self) {
        let output = self.config.borrow().output;
        match self.tray.show_menu(output) {
            Ok(Some(Command::OpenPage)) => self.open_page(),
            Ok(Some(Command::Output(output))) => self.change_output(output),
            Ok(Some(Command::Settings)) => self.open_settings(),
            Ok(Some(Command::Quit)) => unsafe {
                let _ = DestroyWindow(self.window);
            },
            Ok(None) | Err(_) => {}
        }
    }
}
