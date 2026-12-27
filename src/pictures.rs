//! The files with the pictures. Each one is named after its text, so that the
//! folder alone says which texts have a picture.

use std::{collections::HashMap, ffi::OsString, fs, io::ErrorKind, path::PathBuf};

use anyhow::{Context, Result};

use crate::history::{Line, replace};

pub struct Pictures {
    folder: PathBuf,
    /// Pictures of deleted texts, which can be restored until the app is closed.
    deleted: PathBuf,
}

/// Numbers are used again after the last text was deleted, so the time is needed
/// too.
pub fn name_of(line: &Line) -> String {
    format!("{}-{}.jpg", line.id, line.time)
}

pub fn with_picture(lines: &[Line]) -> impl Iterator<Item = &Line> {
    lines.iter().filter(|line| line.picture.is_some())
}

impl Pictures {
    pub fn open(folder: PathBuf) -> Self {
        let deleted = folder.join("deleted");
        // What cannot be removed now is removed the next time.
        let _ = fs::remove_dir_all(&deleted);
        Self { folder, deleted }
    }

    /// Notes which of the lines have a picture, and its size.
    pub fn find(&self, lines: &mut [Line]) {
        let sizes: HashMap<OsString, u64> = fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| Some((file.file_name(), file.metadata().ok()?.len())))
            .collect();
        for line in lines {
            line.picture = sizes.get(&OsString::from(name_of(line))).copied();
        }
    }

    pub fn save(&self, line: &Line, jpeg: &[u8]) -> Result<()> {
        fs::create_dir_all(&self.folder)?;
        replace(&self.folder.join(name_of(line)), jpeg)
    }

    /// Returns nothing if there is no picture.
    pub fn read(&self, line: &Line) -> Option<Vec<u8>> {
        fs::read(self.folder.join(name_of(line))).ok()
    }

    /// Puts the pictures of these lines aside, or none if one of them fails.
    pub fn delete(&self, lines: &[Line]) -> Result<()> {
        if with_picture(lines).next().is_none() {
            return Ok(());
        }
        fs::create_dir_all(&self.deleted)?;
        for line in with_picture(lines) {
            let name = name_of(line);
            match fs::rename(self.folder.join(&name), self.deleted.join(&name)) {
                // The user may have removed the file.
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    self.restore(with_picture(lines));
                    return Err(error).context("could not delete a picture");
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Brings back the pictures of these lines, as far as they are still there.
    pub fn restore<'a>(&self, lines: impl IntoIterator<Item = &'a Line>) {
        for line in lines {
            let name = name_of(line);
            let _ = fs::rename(self.deleted.join(&name), self.folder.join(&name));
        }
    }
}
