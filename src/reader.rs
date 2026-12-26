//! Reads pictures on a background thread, so that the app never freezes.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender},
    thread,
};

use anyhow::{Result, anyhow, ensure};
use typewriter::ocr::{self, Language, ScreenAi};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

use crate::overlay::Selection;

/// Posted to the window for every result. Pass its `lparam` to [`take_report`].
pub const WM_REPORT: u32 = WM_APP + 1;

pub struct Grab {
    /// Empty if there was no text in the picture.
    pub text: String,
    pub game: Option<String>,
}

pub type Report = Result<Grab>;

pub struct Reader {
    selections: Sender<Selection>,
}

impl Reader {
    pub fn start(screen_ai: PathBuf, language: Language, window: HWND) -> Self {
        let (selections, queue) = mpsc::channel::<Selection>();
        // Window handles are plain numbers that any thread may post to.
        let window = window.0 as isize;
        thread::spawn(move || {
            let mut engine = load(&screen_ai);
            if let Err(error) = &engine {
                report(window, Err(anyhow!("{error:#}")));
            }
            for Selection { picture, game } in queue {
                let result = match &mut engine {
                    Ok(engine) => ocr::read(engine, &picture, language),
                    Err(error) => Err(anyhow!("{error:#}")),
                };
                report(window, result.map(|text| Grab { text, game }));
            }
        });
        Self { selections }
    }

    pub fn read(&self, selection: Selection) {
        // This only fails if the thread has crashed.
        let _ = self.selections.send(selection);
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
