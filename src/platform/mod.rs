//! Everything that depends on the operating system. Nothing outside of this folder
//! calls the system directly.
//!
//! Each system has a folder that offers the same things, so the compiler notices if
//! something is missing:
//!
//! | Name                    | Meaning                                        |
//! | ----------------------- | ---------------------------------------------- |
//! | `run`                   | starts the app and returns when the user quits |
//! | `show_error`            | tells the user why the app cannot run          |
//! | `folders`               | where the files of the app belong              |
//! | `steam_folder`          | where Steam is installed                       |
//! | `program_of`            | which program a game mod means                 |
//! | `lower_priority`        | lets games go before the current thread        |
//! | `camera::Camera`        | takes pictures of the window of a program      |
//! | `sound::listen`         | receives the sound of a program                |
//! | `sound::prepare_thread` | goes before compressing sound on a thread      |
//! | `encoder::to_m4a`       | compresses sound                               |
//!
//! What the app wants from a running desktop is in [`Desktop`].

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

use std::{
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};

use anyhow::Result;
use image::RgbaImage;
use serde::Serialize;

use crate::shortcut::Shortcut;

#[cfg(target_os = "linux")]
use self::linux as system;
#[cfg(windows)]
use self::windows as system;

pub use system::{
    camera, encoder, folders, lower_priority, program_of, run, show_error, sound, steam_folder,
};

/// Can be the same folder.
pub struct Folders {
    pub config: PathBuf,
    pub data: PathBuf,
}

/// What the user sees of the app outside of the page.
pub trait Desktop {
    fn notify(&self, title: &str, text: &str);

    /// Opens a website in the browser.
    fn open(&self, address: &str) -> Result<()>;

    /// Opens a text file in an editor.
    fn edit(&self, file: &Path) -> Result<()>;

    /// Lets [`run`] return soon.
    fn quit(&self);

    /// Nothing if this desktop does not let the app show a frozen screen.
    fn grabber(&self) -> Option<&dyn Grabber>;
}

/// What the page needs to know about grabbing text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Features {
    /// Whether the user can grab text from the screen.
    pub grab: bool,
    /// Whether the app notices the shortcut by itself. Otherwise, the desktop has to run
    /// `typewriter grab`.
    pub shortcut: bool,
    /// Whether the page loses the keyboard while a shortcut is recorded.
    pub recording_takes_focus: bool,
}

/// Lets the user grab text from the screen.
pub trait Grabber {
    fn features(&self) -> Features;

    /// Without a shortcut, it is turned off.
    fn set_shortcut(&self, shortcut: Option<Shortcut>);

    /// Sends the next shortcut that is pressed. No other program gets the keys until
    /// then. The sender is dropped if the user cancels.
    fn record_shortcut(&self, answer: Sender<Shortcut>);

    fn stop_recording(&self);

    /// Freezes the screen and waits until the user has dragged a box or cancelled.
    /// The app handles other events in the meantime.
    fn select(&self, with_scene: bool) -> Result<Option<Grab>>;

    /// Cancels the selection if one is going on.
    fn cancel(&self) -> bool;

    fn copy(&self, text: &str) -> Result<()>;
}

/// What the user has selected.
pub struct Grab {
    pub picture: RgbaImage,
    /// The whole game around it.
    pub scene: Option<RgbaImage>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::soundtrack::{Frame, RATE};

    #[test]
    fn sound_becomes_a_small_file() {
        let wave = |index: usize| ((index as f32 * 0.06).sin() * 8000.0) as i16;
        let sound: Vec<Frame> = (0..RATE as usize * 2)
            .map(|index| [wave(index); 2])
            .collect();
        let file = encoder::to_m4a(&sound).unwrap();
        assert_eq!(&file[4..8], b"ftyp");
        // Two seconds.
        assert!((10_000..40_000).contains(&file.len()), "{}", file.len());
    }
}
