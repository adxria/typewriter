//! Notices when the shortcut is pressed, whatever program is in front.
//!
//! The usual way is `RegisterHotKey`, which also keeps the key press away from
//! other programs. Many games switch such shortcuts off while they are in
//! front, so the keyboard is watched through raw input as well. Key presses are
//! only compared with the shortcut and never stored.

use std::cell::Cell;

use anyhow::Result;
use typewriter::shortcut::Shortcut;
use windows::Win32::{
    Foundation::{HWND, LPARAM},
    UI::{
        Input::{
            GetRawInputData, HRAWINPUT,
            KeyboardAndMouse::{
                GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
                MOD_WIN, RegisterHotKey, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
            },
            RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIM_TYPEKEYBOARD,
            RegisterRawInputDevices,
        },
        WindowsAndMessaging::{GetMessageTime, RI_KEY_BREAK, WM_HOTKEY, WM_INPUT},
    },
};

const HOTKEY_ID: i32 = 1;

/// One key press can be reported twice, a moment apart.
const SAME_PRESS_MS: u32 = 100;

/// Windows repeats a held key at least this often. The release can go missing,
/// for example when the computer is locked.
const REPEAT_MS: u32 = 1500;

pub struct Hotkey {
    shortcut: Shortcut,
    /// When the main key was last reported as down, until it is released.
    held_at: Cell<Option<u32>>,
    last_press: Cell<Option<u32>>,
    /// Another program has reserved the same shortcut.
    pub taken: bool,
}

impl Hotkey {
    /// `window` receives the messages that [`Self::is_pressed`] looks at.
    pub fn register(window: HWND, shortcut: Shortcut) -> Result<Self> {
        let modifiers = [
            (shortcut.alt, MOD_ALT),
            (shortcut.ctrl, MOD_CONTROL),
            (shortcut.shift, MOD_SHIFT),
            (shortcut.win, MOD_WIN),
        ]
        .into_iter()
        .filter(|(used, _)| *used)
        .fold(MOD_NOREPEAT, |all: HOT_KEY_MODIFIERS, (_, one)| all | one);

        let keyboard = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 6,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: window,
        };
        unsafe {
            RegisterRawInputDevices(&[keyboard], size_of::<RAWINPUTDEVICE>() as u32)?;
            let taken =
                RegisterHotKey(Some(window), HOTKEY_ID, modifiers, shortcut.key.into()).is_err();
            Ok(Self {
                shortcut,
                held_at: Cell::new(None),
                last_press: Cell::new(None),
                taken,
            })
        }
    }

    /// Whether this window message means that the shortcut was just pressed.
    pub fn is_pressed(&self, message: u32, lparam: LPARAM) -> bool {
        let pressed = match message {
            WM_HOTKEY => true,
            WM_INPUT => self.is_pressed_raw(lparam),
            _ => false,
        };
        if !pressed {
            return false;
        }
        let now = unsafe { GetMessageTime() } as u32;
        let last = self.last_press.replace(Some(now));
        last.is_none_or(|last| now.wrapping_sub(last).min(last.wrapping_sub(now)) > SAME_PRESS_MS)
    }

    fn is_pressed_raw(&self, lparam: LPARAM) -> bool {
        let Some((key, down)) = read_key(HRAWINPUT(lparam.0 as *mut _)) else {
            return false;
        };
        if key != self.shortcut.key {
            return false;
        }
        let now = unsafe { GetMessageTime() } as u32;
        let last = self.held_at.replace(down.then_some(now));
        let is_repeat = last.is_some_and(|last| now.wrapping_sub(last) <= REPEAT_MS);
        down && !is_repeat && self.modifiers_match()
    }

    fn modifiers_match(&self) -> bool {
        let down = |key: u16| unsafe { GetAsyncKeyState(key.into()) } < 0;
        self.shortcut.alt == down(VK_MENU.0)
            && self.shortcut.ctrl == down(VK_CONTROL.0)
            && self.shortcut.shift == down(VK_SHIFT.0)
            && self.shortcut.win == (down(VK_LWIN.0) || down(VK_RWIN.0))
    }
}

/// Returns the virtual key code and whether the key went down.
fn read_key(input: HRAWINPUT) -> Option<(u16, bool)> {
    let mut data = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    unsafe {
        let copied = GetRawInputData(
            input,
            RID_INPUT,
            Some((&raw mut data).cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        );
        if copied == u32::MAX || data.header.dwType != RIM_TYPEKEYBOARD.0 {
            return None;
        }
        let keyboard = data.data.keyboard;
        Some((keyboard.VKey, u32::from(keyboard.Flags) & RI_KEY_BREAK == 0))
    }
}
