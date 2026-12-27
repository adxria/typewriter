//! Reads pictures on a background thread, so that the app never freezes.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender},
    thread,
};

use anyhow::{Result, anyhow, ensure};
use image::RgbaImage;
use typewriter::ocr::{self, Language, ScreenAi};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

use crate::post::Target;

/// Posted to the window with a [`Report`] for every result.
pub const WM_REPORT: u32 = WM_APP + 1;

/// The text, which is empty if there was none in the picture.
pub type Report = Result<String>;

pub struct Reader {
    pictures: Sender<(RgbaImage, Language)>,
}

impl Reader {
    pub fn start(screen_ai: PathBuf, window: Target) -> Self {
        let (pictures, queue) = mpsc::channel::<(RgbaImage, Language)>();
        thread::spawn(move || {
            let mut engine = load(&screen_ai);
            if let Err(error) = &engine {
                window.post::<Report>(WM_REPORT, Err(anyhow!("{error:#}")));
            }
            for (picture, language) in queue {
                let result = match &mut engine {
                    Ok(engine) => ocr::read(engine, &picture, language),
                    Err(error) => Err(anyhow!("{error:#}")),
                };
                window.post::<Report>(WM_REPORT, result);
            }
        });
        Self { pictures }
    }

    pub fn read(&self, picture: RgbaImage, language: Language) {
        // This only fails if the thread has crashed.
        let _ = self.pictures.send((picture, language));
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
