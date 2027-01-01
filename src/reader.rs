//! Reads pictures on a background thread, so that the app never freezes.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender},
    thread,
};

use anyhow::{Result, anyhow, ensure};
use image::RgbaImage;

use crate::{
    ocr::{self, Language, ScreenAi},
    platform::Grab,
};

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
    /// `tell` is called from the background thread for every result.
    pub fn start(screen_ai: PathBuf, tell: impl Fn(Report) + Send + 'static) -> Self {
        let (grabs, queue) = mpsc::channel::<(Grab, Language)>();
        thread::spawn(move || {
            let mut engine = load(&screen_ai);
            if let Err(error) = &engine {
                tell(Err(anyhow!("{error:#}")));
            }
            for (Grab { picture, scene }, language) in queue {
                let result = match &mut engine {
                    Ok(engine) => {
                        ocr::read(engine, &picture, language).map(|text| Reading { text, scene })
                    }
                    Err(error) => Err(anyhow!("{error:#}")),
                };
                tell(result);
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
