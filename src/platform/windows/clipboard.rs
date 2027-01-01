use std::{ptr, thread, time::Duration};

use anyhow::{Context, Result};
use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HWND},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        Ole::CF_UNICODETEXT,
    },
};

pub fn set_text(window: HWND, text: &str) -> Result<()> {
    let text: Vec<u16> = text
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .collect();

    open(window).context("another program is using the clipboard")?;
    let result = unsafe { fill(&text) };
    unsafe {
        let _ = CloseClipboard();
    }
    result.context("could not copy the text")
}

/// Clipboard managers can hold the clipboard for a moment after every change.
fn open(window: HWND) -> windows::core::Result<()> {
    let mut attempts = 10;
    loop {
        match unsafe { OpenClipboard(Some(window)) } {
            Err(_) if attempts > 1 => attempts -= 1,
            result => return result,
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// # Safety
/// The clipboard must be open.
unsafe fn fill(text: &[u16]) -> windows::core::Result<()> {
    unsafe {
        EmptyClipboard()?;
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text))?;
        let target = GlobalLock(memory).cast::<u16>();
        if target.is_null() {
            let error = windows::core::Error::from_thread();
            let _ = GlobalFree(Some(memory));
            return Err(error);
        }
        ptr::copy_nonoverlapping(text.as_ptr(), target, text.len());
        let _ = GlobalUnlock(memory);
        // On success the memory belongs to the clipboard.
        if let Err(error) = SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(error);
        }
        Ok(())
    }
}
