//! Notices when the shortcut is pressed, whatever program is in front, and keeps
//! it away from the other programs. Also records a new shortcut for the page,
//! because browsers do not see every key.
//!
//! Windows asks about every key press before any program gets it, and waits for
//! the answer. That is why this has its own thread, which never does anything
//! slow. Key presses are only compared with the shortcut and never stored.
//!
//! Games that read the mouse directly still notice mouse buttons.

use std::{
    cell::RefCell,
    sync::mpsc::{self, Sender},
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;
use typewriter::shortcut::{MOUSE_4, MOUSE_5, MOUSE_MIDDLE, Shortcut, is_main_key};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{
            GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
        },
    },
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
            MOD_WIN, RegisterHotKey, UnregisterHotKey, VK_CONTROL, VK_ESCAPE, VK_LCONTROL,
            VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
            VK_SHIFT,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, HC_ACTION, HHOOK, HOOKPROC, KBDLLHOOKSTRUCT, MSG,
            MSLLHOOKSTRUCT, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
            WINDOWS_HOOK_ID, WM_APP, WM_HOTKEY, WM_KEYDOWN, WM_MBUTTONDOWN, WM_MBUTTONUP,
            WM_SYSKEYDOWN, WM_XBUTTONDOWN, WM_XBUTTONUP, XBUTTON1,
        },
    },
};

use crate::post::{self, Target};

/// Posted to the window when the shortcut is pressed.
pub const WM_SHORTCUT: u32 = WM_APP + 4;

/// Posted to the thread with a [`Task`].
const WM_TASK: u32 = WM_APP;

const HOTKEY_ID: i32 = 1;

/// Windows repeats a held key at least this often. The release can go missing,
/// for example when the computer is locked.
const REPEAT_TIME: Duration = Duration::from_millis(1500);

pub enum Task {
    /// Without a shortcut, it is turned off.
    Change(Option<Shortcut>),
    /// Sends the next shortcut that is pressed. No other program gets the keys
    /// until then. The sender is dropped if the user cancels with Esc.
    Record(Sender<Shortcut>),
    StopRecording,
}

pub struct Hotkey {
    thread: Target,
}

impl Hotkey {
    pub fn start(window: Target, shortcut: Option<Shortcut>) -> Result<Self> {
        let (sender, started) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(Listener::new(window).map(|mut listener| {
                listener.handle(Task::Change(shortcut));
                LISTENER.set(Some(listener));
                Target::Thread(unsafe { GetCurrentThreadId() })
            }));
            listen();
        });
        Ok(Self {
            thread: started.recv()??,
        })
    }

    pub fn send(&self, task: Task) {
        self.thread.post(WM_TASK, task);
    }
}

struct Listener {
    window: Target,
    shortcut: Option<Shortcut>,
    recording: Option<Sender<Shortcut>>,
    /// Keys whose press was kept away from other programs, and when they were
    /// last reported as down. Their release is kept away too.
    held: Vec<(u16, Instant)>,
    _keyboard: Hook,
    /// Every movement of the mouse goes through this, so it is only there if
    /// needed.
    mouse: Option<Hook>,
}

thread_local! {
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

fn with_listener<T: Default>(action: impl FnOnce(&mut Listener) -> T) -> T {
    LISTENER.with_borrow_mut(|listener| listener.as_mut().map(action).unwrap_or_default())
}

/// Windows calls the hooks while this waits for messages.
fn listen() {
    let mut message = MSG::default();
    unsafe {
        // Games can keep the processor busy.
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            match message.message {
                WM_TASK => {
                    let task = post::take::<Task>(message.lParam);
                    with_listener(|listener| listener.handle(task));
                }
                WM_HOTKEY => with_listener(|listener| listener.window.post(WM_SHORTCUT, ())),
                _ => {}
            }
        }
    }
}

impl Listener {
    fn new(window: Target) -> Result<Self> {
        Ok(Self {
            window,
            shortcut: None,
            recording: None,
            held: Vec::new(),
            _keyboard: Hook::new(WH_KEYBOARD_LL, Some(on_keyboard))?,
            mouse: None,
        })
    }

    fn handle(&mut self, task: Task) {
        match task {
            Task::Change(shortcut) => {
                reserve(shortcut.as_ref());
                self.shortcut = shortcut;
            }
            Task::Record(answer) => {
                // The computer may have been locked before a key was released.
                self.held.clear();
                self.recording = Some(answer);
            }
            Task::StopRecording => self.recording = None,
        }
        self.update_mouse();
    }

    fn update_mouse(&mut self) {
        let is_needed = self.recording.is_some()
            || self.shortcut.as_ref().is_some_and(|it| is_button(it.key))
            || self.held.iter().any(|&(key, _)| is_button(key));
        if !is_needed {
            self.mouse = None;
        } else if self.mouse.is_none() {
            // This only fails if Windows has run out of memory.
            self.mouse = Hook::new(WH_MOUSE_LL, Some(on_mouse)).ok();
        }
    }

    /// Returns whether to keep the key away from other programs.
    fn on_key(&mut self, key: u16, is_down: bool) -> bool {
        if let Some(index) = self.held.iter().position(|&(held, _)| held == key) {
            let (_, last) = self.held.swap_remove(index);
            if !is_down {
                return true;
            }
            if last.elapsed() < REPEAT_TIME {
                self.held.push((key, Instant::now()));
                return true;
            }
        }
        if !is_down {
            return false;
        }
        let is_ours = self.recording.is_some()
            || (self.shortcut.as_ref()).is_some_and(|it| it.key == key && modifiers_match(it));
        if is_ours {
            self.held.push((key, Instant::now()));
            if self.recording.is_some() {
                self.record(key);
            } else {
                self.window.post(WM_SHORTCUT, ());
            }
        }
        is_ours
    }

    fn record(&mut self, key: u16) {
        if !is_main_key(key) {
            return;
        }
        let holds = |left, right| self.held.iter().any(|&(it, _)| it == left || it == right);
        let shortcut = Shortcut {
            alt: holds(VK_LMENU.0, VK_RMENU.0),
            ctrl: holds(VK_LCONTROL.0, VK_RCONTROL.0),
            shift: holds(VK_LSHIFT.0, VK_RSHIFT.0),
            win: holds(VK_LWIN.0, VK_RWIN.0),
            key,
        };
        let is_cancelled = key == VK_ESCAPE.0 && self.held.len() == 1;
        if let Some(answer) = self.recording.take()
            && !is_cancelled
        {
            let _ = answer.send(shortcut);
        }
    }
}

/// Hooks do not get any keys while a program with administrator rights is in
/// front, but this works there. It fails if another program has reserved the same
/// shortcut, which only matters in that case.
fn reserve(shortcut: Option<&Shortcut>) {
    let _ = unsafe { UnregisterHotKey(None, HOTKEY_ID) };
    let Some(shortcut) = shortcut.filter(|it| !is_button(it.key)) else {
        return;
    };
    let modifiers = [
        (shortcut.alt, MOD_ALT),
        (shortcut.ctrl, MOD_CONTROL),
        (shortcut.shift, MOD_SHIFT),
        (shortcut.win, MOD_WIN),
    ]
    .into_iter()
    .filter(|(used, _)| *used)
    .fold(MOD_NOREPEAT, |all: HOT_KEY_MODIFIERS, (_, one)| all | one);
    let _ = unsafe { RegisterHotKey(None, HOTKEY_ID, modifiers, shortcut.key.into()) };
}

fn modifiers_match(shortcut: &Shortcut) -> bool {
    let down = |key: u16| unsafe { GetAsyncKeyState(key.into()) } < 0;
    shortcut.alt == down(VK_MENU.0)
        && shortcut.ctrl == down(VK_CONTROL.0)
        && shortcut.shift == down(VK_SHIFT.0)
        && shortcut.win == (down(VK_LWIN.0) || down(VK_RWIN.0))
}

fn is_button(key: u16) -> bool {
    matches!(key, MOUSE_MIDDLE | MOUSE_4 | MOUSE_5)
}

struct Hook(HHOOK);

impl Hook {
    fn new(kind: WINDOWS_HOOK_ID, function: HOOKPROC) -> Result<Self> {
        unsafe {
            let module = GetModuleHandleW(None)?.into();
            Ok(Self(SetWindowsHookExW(kind, function, Some(module), 0)?))
        }
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

unsafe extern "system" fn on_keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let key = || {
        let key = unsafe { (*(lparam.0 as *const KBDLLHOOKSTRUCT)).vkCode } as u16;
        let is_down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        Some((key, is_down))
    };
    on_input(code, wparam, lparam, key)
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let button = || {
        let side_button = || {
            let data = unsafe { (*(lparam.0 as *const MSLLHOOKSTRUCT)).mouseData };
            if (data >> 16) as u16 == XBUTTON1 {
                MOUSE_4
            } else {
                MOUSE_5
            }
        };
        match wparam.0 as u32 {
            WM_MBUTTONDOWN => Some((MOUSE_MIDDLE, true)),
            WM_MBUTTONUP => Some((MOUSE_MIDDLE, false)),
            WM_XBUTTONDOWN => Some((side_button(), true)),
            WM_XBUTTONUP => Some((side_button(), false)),
            _ => None,
        }
    };
    on_input(code, wparam, lparam, button)
}

/// `read` returns the key and whether it went down.
fn on_input(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
    read: impl FnOnce() -> Option<(u16, bool)>,
) -> LRESULT {
    let input = (code == HC_ACTION as i32).then(read).flatten();
    let is_ours = input.is_some_and(|(key, is_down)| {
        with_listener(|listener| {
            let is_ours = listener.on_key(key, is_down);
            listener.update_mouse();
            is_ours
        })
    });
    if is_ours {
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
