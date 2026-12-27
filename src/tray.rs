//! The icon near the clock, its menu and its notifications.

use std::cell::RefCell;

use anyhow::Result;
use typewriter::config::Output;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        UI::{
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NOTIFY_ICON_DATA_FLAGS, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CheckMenuRadioItem, CreateIconFromResourceEx, CreatePopupMenu,
                DestroyMenu, GetCursorPos, GetSystemMetrics, HICON, LR_DEFAULTCOLOR, MF_BYCOMMAND,
                MF_GRAYED, MF_SEPARATOR, MF_STRING, PostMessageW, SM_CXSMICON, SM_CYSMICON,
                SetForegroundWindow, SetMenuDefaultItem, TPM_NONOTIFY, TPM_RETURNCMD,
                TrackPopupMenu, WM_APP, WM_NULL,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// Posted to the window when the icon is clicked.
pub const WM_TRAY: u32 = WM_APP + 2;

const ICON: &[u8] = include_bytes!("../assets/icon.png");
const ICON_ID: u32 = 1;
const OPEN_PAGE: usize = 1;
const SETTINGS: usize = 2;
const QUIT: usize = 3;
/// Followed by one number for each of [`OUTPUTS`].
const FIRST_OUTPUT: usize = 4;
const OUTPUTS: [(Output, PCWSTR); 3] = [
    (Output::Both, w!("Send text to page and clipboard")),
    (Output::Page, w!("Send text to page only")),
    (Output::Clipboard, w!("Send text to clipboard only")),
];

#[derive(Clone, Copy)]
pub enum Command {
    OpenPage,
    Output(Output),
    Settings,
    Quit,
}

pub struct Tray {
    window: HWND,
    icon: HICON,
    tip: RefCell<String>,
}

impl Tray {
    pub fn new(window: HWND, tip: String) -> Result<Self> {
        let icon = unsafe {
            CreateIconFromResourceEx(
                ICON,
                true,
                0x0003_0000,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_DEFAULTCOLOR,
            )?
        };
        let tray = Self {
            window,
            icon,
            tip: RefCell::new(tip),
        };
        tray.show();
        Ok(tray)
    }

    /// Adds the icon. Needed again when the taskbar appears, which can be after
    /// the app has started.
    pub fn show(&self) {
        let mut data = self.data(NIF_ICON | NIF_MESSAGE | NIF_TIP);
        data.hIcon = self.icon;
        data.uCallbackMessage = WM_TRAY;
        copy_text(&mut data.szTip, &self.tip.borrow());
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &data);
        }
    }

    /// Changes the text that appears when the pointer is over the icon.
    pub fn set_tip(&self, tip: String) {
        let mut data = self.data(NIF_TIP);
        copy_text(&mut data.szTip, &tip);
        self.tip.replace(tip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// Without this, a dead icon stays until the pointer moves over it.
    pub fn remove(&self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data(NOTIFY_ICON_DATA_FLAGS(0)));
        }
    }

    pub fn notify(&self, title: &str, text: &str) {
        let mut data = self.data(NIF_INFO);
        copy_text(&mut data.szInfoTitle, title);
        copy_text(&mut data.szInfo, text);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// `output` is the current setting.
    pub fn show_menu(&self, output: Output) -> Result<Option<Command>> {
        unsafe {
            let menu = CreatePopupMenu()?;
            let tip = HSTRING::from(&*self.tip.borrow());
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &tip)?;
            AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
            AppendMenuW(menu, MF_STRING, OPEN_PAGE, w!("Open page"))?;
            SetMenuDefaultItem(menu, OPEN_PAGE as u32, 0)?;
            AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
            for (number, (_, name)) in (FIRST_OUTPUT..).zip(OUTPUTS) {
                AppendMenuW(menu, MF_STRING, number, name)?;
            }
            let selected = OUTPUTS.iter().position(|&(choice, _)| choice == output);
            if let Some(index) = selected {
                CheckMenuRadioItem(
                    menu,
                    FIRST_OUTPUT as u32,
                    (FIRST_OUTPUT + OUTPUTS.len() - 1) as u32,
                    (FIRST_OUTPUT + index) as u32,
                    MF_BYCOMMAND.0,
                )?;
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
            AppendMenuW(menu, MF_STRING, SETTINGS, w!("Settings"))?;
            AppendMenuW(menu, MF_STRING, QUIT, w!("Quit"))?;

            let mut pointer = POINT::default();
            GetCursorPos(&mut pointer)?;
            // Without these two steps the menu stays open when the user clicks
            // somewhere else.
            let _ = SetForegroundWindow(self.window);
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY,
                pointer.x,
                pointer.y,
                None,
                self.window,
                None,
            );
            let _ = PostMessageW(Some(self.window), WM_NULL, WPARAM(0), LPARAM(0));
            DestroyMenu(menu)?;
            Ok(match choice.0 as usize {
                OPEN_PAGE => Some(Command::OpenPage),
                SETTINGS => Some(Command::Settings),
                QUIT => Some(Command::Quit),
                number => number
                    .checked_sub(FIRST_OUTPUT)
                    .and_then(|index| OUTPUTS.get(index))
                    .map(|&(output, _)| Command::Output(output)),
            })
        }
    }

    fn data(&self, flags: NOTIFY_ICON_DATA_FLAGS) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: ICON_ID,
            uFlags: flags,
            ..Default::default()
        }
    }
}

/// Copies as much text as fits, always leaving a zero at the end.
fn copy_text<const N: usize>(target: &mut [u16; N], text: &str) {
    let mut length = 0;
    for c in text.chars() {
        if length + c.len_utf16() >= N {
            break;
        }
        length += c.encode_utf16(&mut target[length..]).len();
    }
}
