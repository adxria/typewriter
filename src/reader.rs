//! Reads pictures on a background thread, so that the app never freezes.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender},
    thread,
};

use anyhow::{Result, anyhow, ensure};
use image::RgbaImage;
use typewriter::ocr::{self, Language, ScreenAi};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

/// Posted to the window for every result. Pass its `lparam` to [`take_report`].
pub const WM_REPORT: u32 = WM_APP + 1;

/// The recognized text, which is empty if there was none.
pub type Report = Result<String>;

pub struct Reader {
    pictures: Sender<RgbaImage>,
}

impl Reader {
    pub fn start(screen_ai: PathBuf, language: Language, window: HWND) -> Self {
        let (pictures, queue) = mpsc::channel::<RgbaImage>();
        // Window handles are plain numbers that any thread may post to.
        let window = window.0 as isize;
        thread::spawn(move || {
            let mut engine = load(&screen_ai);
            if let Err(error) = &engine {
                report(window, Err(anyhow!("{error:#}")));
            }
            for picture in queue {
                let result = match &mut engine {
                    Ok(engine) => ocr::read(engine, &picture, language),
                    Err(error) => Err(anyhow!("{error:#}")),
                };
                report(window, result);
            }
        });
        Self { pictures }
    }

    pub fn read(&self, picture: RgbaImage) {
        // This only fails if the thread has crashed.
        let _ = self.pictures.send(picture);
    }
}

fn load(folder: &Path) -> Result<ScreenAi> {
    ensure!(
        folder.is_dir(),
        "Screen AI is missing. It belongs in {}",
        folder.display()
    );
    ScreenAi::load(folder)
}

fn report(window: isize, report: Report) {
    let report = Box::into_raw(Box::new(report));
    unsafe {
        let window = HWND(window as *mut _);
        if PostMessageW(Some(window), WM_REPORT, WPARAM(0), LPARAM(report as isize)).is_err() {
            drop(Box::from_raw(report));
        }
    }
}

/// # Safety
/// `lparam` must come from a [`WM_REPORT`] message and may only be used once.
pub unsafe fn take_report(lparam: LPARAM) -> Report {
    unsafe { *Box::from_raw(lparam.0 as *mut Report) }
}
