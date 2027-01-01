//! Windows 10 and 11.

pub mod camera;
mod canvas;
mod clipboard;
pub mod encoder;
mod hotkey;
mod overlay;
mod post;
pub mod sound;
mod tray;

use std::{
    cell::{Cell, OnceCell},
    env,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Command as Process,
    rc::Rc,
    sync::mpsc::Sender,
};

use anyhow::{Context, Error, Result, ensure};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW},
            Threading::{
                CreateMutexW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
            },
        },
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

use super::{Desktop, Features, Folders, Grab, Grabber};
use crate::{
    app::{App, Command, Event},
    config::{Config, Paths},
    shortcut::Shortcut,
};
use hotkey::{Hotkey, Task};
use post::{Target, WM_EVENT};
use tray::{Tray, WM_TRAY};

/// The icon, the shortcut and a window that receives their messages.
struct Shell {
    window: HWND,
    tray: Tray,
    hotkey: Hotkey,
}

struct Running {
    app: App,
    shell: Rc<Shell>,
    /// The second click of a double-click is not over yet.
    is_double_click: Cell<bool>,
    taskbar_restarted: u32,
}

thread_local! {
    /// Window messages arrive in a plain function, which finds the app here.
    static RUNNING: OnceCell<Running> = const { OnceCell::new() };
}

pub fn show_error(error: &Error) {
    let text = HSTRING::from(format!("{error:#}"));
    unsafe { MessageBoxW(None, &text, w!("typewriter"), MB_ICONERROR) };
}

pub fn folders() -> Result<Folders> {
    let folder = PathBuf::from(env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?)
        .join("typewriter");
    Ok(Folders {
        config: folder.clone(),
        data: folder,
    })
}

pub fn steam_folder() -> Option<PathBuf> {
    let mut path = [0; 1024];
    let mut size = size_of_val(&path) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Valve\\Steam"),
            w!("SteamPath"),
            RRF_RT_REG_SZ,
            None,
            Some((&raw mut path).cast()),
            Some(&mut size),
        )
    };
    let length = path.iter().position(|&c| c == 0)?;
    result
        .is_ok()
        .then(|| String::from_utf16_lossy(&path[..length]).into())
}

/// Every program sees the same numbers here.
pub fn program_of(process: u32, _sender: Option<SocketAddr>, _port: u16) -> Option<u32> {
    Some(process)
}

pub fn lower_priority() {
    // Everything also works with the normal priority.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

pub fn run() -> Result<()> {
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
        overlay::register();
        let window = create_window()?;
        let target = Target::window(window);
        let shell = Rc::new(Shell {
            window,
            tray: Tray::new(window, tip(config.shortcut.as_ref()))?,
            hotkey: Hotkey::start(target, config.shortcut.clone())?,
        });
        let tell = move |event| target.post::<Event>(WM_EVENT, event);
        let app = App::start(shell.clone(), paths, config, tell)
            // Otherwise the icon would stay there without the app.
            .inspect_err(|_| shell.tray.remove())?;
        let running = Running {
            app,
            shell,
            is_double_click: Cell::new(false),
            taskbar_restarted: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        RUNNING.with(|cell| cell.set(running).ok().context("the app was started twice"))?;

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

/// Describes the icon.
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
    let handled = RUNNING.with(|running| {
        running
            .get()
            .is_some_and(|running| running.handle(message, lparam))
    });
    if handled {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }
}

impl Running {
    fn handle(&self, message: u32, lparam: LPARAM) -> bool {
        match message {
            WM_EVENT => {
                let event = unsafe { post::take::<Event>(lparam) };
                if matches!(event, Event::Shortcut) {
                    // Letting go of Alt or Win alone would open a menu, and the
                    // other programs did not get the rest of the shortcut.
                    overlay::send_unassigned_key();
                }
                self.app.handle(event);
            }
            WM_TRAY => match lparam.0 as u32 {
                WM_LBUTTONDBLCLK => self.is_double_click.set(true),
                WM_LBUTTONUP if !self.is_double_click.take() => {
                    self.app.handle(Event::Command(Command::OpenPage));
                }
                WM_RBUTTONUP => {
                    if let Ok(Some(command)) = self.shell.tray.show_menu(self.app.output()) {
                        self.app.handle(Event::Command(command));
                    }
                }
                _ => {}
            },
            WM_DESTROY => {
                self.shell.tray.remove();
                unsafe { PostQuitMessage(0) };
            }
            _ if message == self.taskbar_restarted => self.shell.tray.show(),
            _ => return false,
        }
        true
    }
}

impl Desktop for Shell {
    fn notify(&self, title: &str, text: &str) {
        self.tray.notify(title, text);
    }

    fn open(&self, address: &str) -> Result<()> {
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
        let code = result.0 as usize;
        ensure!(code > 32, "Windows answered with error {code}");
        Ok(())
    }

    fn edit(&self, file: &Path) -> Result<()> {
        Process::new("notepad.exe").arg(file).spawn()?;
        Ok(())
    }

    fn quit(&self) {
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }

    fn grabber(&self) -> Option<&dyn Grabber> {
        Some(self)
    }
}

impl Grabber for Shell {
    fn features(&self) -> Features {
        Features {
            grab: true,
            shortcut: true,
            recording_takes_focus: false,
        }
    }

    fn set_shortcut(&self, shortcut: Option<Shortcut>) {
        self.tray.set_tip(tip(shortcut.as_ref()));
        self.hotkey.send(Task::Change(shortcut));
    }

    fn record_shortcut(&self, answer: Sender<Shortcut>) {
        self.hotkey.send(Task::Record(answer));
    }

    fn stop_recording(&self) {
        self.hotkey.send(Task::StopRecording);
    }

    fn select(&self, with_scene: bool) -> Result<Option<Grab>> {
        overlay::select(with_scene)
    }

    fn cancel(&self) -> bool {
        overlay::cancel()
    }

    fn copy(&self, text: &str) -> Result<()> {
        clipboard::set_text(self.window, text)
    }
}
