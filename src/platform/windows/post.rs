//! Hands values from one thread to another as window messages.

use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{PostMessageW, PostThreadMessageW, WM_APP},
};

/// Posted to the window with an [`Event`](crate::app::Event).
pub const WM_EVENT: u32 = WM_APP + 1;

/// Something that handles messages. Any thread may post to it.
#[derive(Clone, Copy)]
pub enum Target {
    Window(isize),
    Thread(u32),
}

impl Target {
    pub fn window(window: HWND) -> Self {
        Self::Window(window.0 as isize)
    }

    /// The receiver gets the value by passing the message's `lparam` to [`take`].
    pub fn post<T: Send>(self, message: u32, value: T) {
        let value = Box::into_raw(Box::new(value));
        let (wparam, lparam) = (WPARAM(0), LPARAM(value as isize));
        unsafe {
            let result = match self {
                Self::Window(window) => {
                    PostMessageW(Some(HWND(window as *mut _)), message, wparam, lparam)
                }
                Self::Thread(thread) => PostThreadMessageW(thread, message, wparam, lparam),
            };
            if result.is_err() {
                drop(Box::from_raw(value));
            }
        }
    }
}

/// # Safety
/// `lparam` must come from a message that was posted with a value of this type,
/// and may only be used once.
pub unsafe fn take<T>(lparam: LPARAM) -> T {
    unsafe { *Box::from_raw(lparam.0 as *mut T) }
}
