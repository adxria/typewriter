//! Linux with Wayland or X11.
//!
//! Text, pictures and sound from game mods work, also from Windows games that run with
//! Proton or Wine. Grabbing text from the screen does not work yet.

pub mod camera;
mod desktop;
pub mod encoder;
mod mp4;
mod program;
pub mod sound;

use std::{
    env,
    fs::{File, TryLockError},
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
};

use anyhow::{Context, Error, Result};

use super::Folders;
use crate::{
    app::App,
    config::{Config, Paths},
};
use desktop::Shell;

pub use program::program_of;

pub const CAN_GRAB: bool = false;

/// Where Steam can be in the home folder, as a normal program or from Flatpak.
const STEAM_FOLDERS: [&str; 3] = [
    ".local/share/Steam",
    ".steam/steam",
    ".var/app/com.valvesoftware.Steam/.local/share/Steam",
];

/// Lower than normal, which is 0. The lowest priority is 19.
const LOW_PRIORITY: i32 = 10;

pub fn run() -> Result<()> {
    let paths = Paths::find()?;
    let config = Config::load(&paths.config)?;
    let Some(_lock) = lock(&paths.history.with_file_name("lock"))? else {
        // Not every desktop shows icons, so this is another way to the page.
        return desktop::open(&format!("http://127.0.0.1:{}", config.port));
    };

    let (events, queue) = mpsc::channel();
    let tell = move |event| {
        // This only fails when the app is about to end.
        let _ = events.send(event);
    };
    let shell = Rc::new(Shell::new(tell.clone()));
    let app = App::start(shell.clone(), paths, config, tell)?;
    for event in queue {
        app.handle(event);
        if shell.has_quit() {
            break;
        }
    }
    Ok(())
}

/// Returns nothing if the app is already running. The lock ends with the app, even
/// after a crash.
fn lock(path: &Path) -> Result<Option<File>> {
    let file =
        File::create(path).with_context(|| format!("could not create {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => {
            Err(error).with_context(|| format!("could not lock {}", path.display()))
        }
    }
}

pub fn show_error(error: &Error) {
    desktop::notify("typewriter could not start", &format!("{error:#}"));
}

pub fn folders() -> Result<Folders> {
    let home = env::home_dir().context("there is no home folder")?;
    let folder = |variable, default| {
        // The specification says that relative paths do not count.
        env::var_os(variable)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(default))
            .join("typewriter")
    };
    Ok(Folders {
        config: folder("XDG_CONFIG_HOME", ".config"),
        data: folder("XDG_DATA_HOME", ".local/share"),
    })
}

pub fn steam_folder() -> Option<PathBuf> {
    let home = env::home_dir()?;
    STEAM_FOLDERS
        .iter()
        .map(|folder| home.join(folder))
        .find(|folder| folder.join("steamapps/libraryfolders.vdf").is_file())
}

pub fn lower_priority() {
    // On Linux, this only affects the current thread. Everything also works with the
    // normal priority.
    unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, LOW_PRIORITY) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder::TestFolder;

    #[test]
    fn only_one_app_can_run() {
        let folder = TestFolder::new();
        let path = folder.path.join("lock");
        let first = lock(&path).unwrap();
        assert!(first.is_some());
        assert!(lock(&path).unwrap().is_none());
        drop(first);
        assert!(lock(&path).unwrap().is_some());
    }
}
