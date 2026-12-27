//! Reads pictures on a background thread, so that the app never freezes.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender},
    thread,
};

use anyhow::{Result, anyhow, ensure};
use typewriter::ocr::{self, Language, ScreenAi};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

use crate::{overlay::Selection, post::Target};

/// Posted to the window with a [`Report`] for every result.
pub const WM_REPORT: u32 = WM_APP + 1;

pub struct Grab {
    /// Empty if there was no text in the picture.
    pub text: String,
    pub game: Option<String>,
}

pub type Report = Result<Grab>;

pub struct Reader {
    selections: Sender<(Selection, Language)>,
}

impl Reader {
    pub fn start(screen_ai: PathBuf, window: Target) -> Self {
        let (selections, queue) = mpsc::channel::<(Selection, Language)>();
        thread::spawn(move || {
            let mut engine = load(&screen_ai);
            if let Err(error) = &engine {
                window.post::<Report>(WM_REPORT, Err(anyhow!("{error:#}")));
            }
            for (Selection { picture, game }, language) in queue {
                let result = match &mut engine {
                    Ok(engine) => ocr::read(engine, &picture, language),
                    Err(error) => Err(anyhow!("{error:#}")),
                };
                window.post::<Report>(WM_REPORT, result.map(|text| Grab { text, game }));
            }
        });
        Self { selections }
    }

    pub fn read(&self, selection: Selection, language: Language) {
        // This only fails if the thread has crashed.
        let _ = self.selections.send((selection, language));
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
