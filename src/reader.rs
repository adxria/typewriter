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

use crate::{overlay::Grab, post::Target};

/// Posted to the window with a [`Report`] for every result.
pub const WM_REPORT: u32 = WM_APP + 1;

pub type Report = Result<Reading>;

pub struct Reading {
    /// Empty if there was no text in the picture.
    pub text: String,
    /// What was around the text, if the user wants to keep that.
    pub scene: Option<RgbaImage>,
}

pub struct Reader {
    grabs: Sender<(Grab, Language)>,
}

impl Reader {
    pub fn start(screen_ai: PathBuf, window: Target) -> Self {
        let (grabs, queue) = mpsc::channel::<(Grab, Language)>();
        thread::spawn(move || {
            let mut engine = load(&screen_ai);
            if let Err(error) = &engine {
                window.post::<Report>(WM_REPORT, Err(anyhow!("{error:#}")));
            }
            for (Grab { picture, scene }, language) in queue {
                let result = match &mut engine {
                    Ok(engine) => {
                        ocr::read(engine, &picture, language).map(|text| Reading { text, scene })
                    }
                    Err(error) => Err(anyhow!("{error:#}")),
                };
                window.post::<Report>(WM_REPORT, result);
            }
        });
        Self { grabs }
    }

    pub fn read(&self, grab: Grab, language: Language) {
        // This only fails if the thread has crashed.
        let _ = self.grabs.send((grab, language));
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
