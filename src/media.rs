//! The files with the pictures and the sound. Each one is named after its text, so
//! that the folder alone says which texts have them.

use std::{
    collections::HashMap,
    ffi::OsString,
    fmt::{self, Display, Formatter},
    fs,
    io::ErrorKind,
    path::PathBuf,
};

use anyhow::{Context, Result};

use crate::history::{Line, replace};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Picture,
    Sound,
}

pub struct Media {
    folder: PathBuf,
    /// Files of deleted texts, which can be restored until the app is closed.
    deleted: PathBuf,
}

impl Kind {
    pub const ALL: &[Self] = &[Self::Picture, Self::Sound];

    /// The kind with this name in the addresses of the page.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "pictures" => Some(Self::Picture),
            "sounds" => Some(Self::Sound),
            _ => None,
        }
    }

    /// Numbers are used again after the last text was deleted, so the time is
    /// needed too.
    pub fn name_of(self, line: &Line) -> String {
        let extension = match self {
            Self::Picture => "jpg",
            Self::Sound => "m4a",
        };
        format!("{}-{}.{extension}", line.id, line.time)
    }

    /// The size that is noted in a line.
    pub fn size_in(self, line: &mut Line) -> &mut Option<u64> {
        match self {
            Self::Picture => &mut line.picture,
            Self::Sound => &mut line.sound,
        }
    }

    fn is_in(self, line: &Line) -> bool {
        match self {
            Self::Picture => line.picture.is_some(),
            Self::Sound => line.sound.is_some(),
        }
    }
}

impl Display for Kind {
    fn fmt(&self, formatter: &mut Formatter) -> fmt::Result {
        formatter.write_str(match self {
            Self::Picture => "picture",
            Self::Sound => "sound",
        })
    }
}

/// The files of these lines, according to the sizes that are noted in them.
pub fn files<'a>(kinds: &'a [Kind], lines: &'a [Line]) -> impl Iterator<Item = (Kind, &'a Line)> {
    let all = lines
        .iter()
        .flat_map(|line| kinds.iter().map(move |&kind| (kind, line)));
    all.filter(|(kind, line)| kind.is_in(line))
}

impl Media {
    pub fn open(folder: PathBuf) -> Self {
        let deleted = folder.join("deleted");
        // What cannot be removed now is removed the next time.
        let _ = fs::remove_dir_all(&deleted);
        Self { folder, deleted }
    }

    /// Notes which of the lines have files, and their sizes.
    pub fn find(&self, lines: &mut [Line]) {
        let sizes: HashMap<OsString, u64> = fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| Some((file.file_name(), file.metadata().ok()?.len())))
            .collect();
        for line in lines {
            for kind in Kind::ALL {
                let name = OsString::from(kind.name_of(line));
                *kind.size_in(line) = sizes.get(&name).copied();
            }
        }
    }

    pub fn save(&self, kind: Kind, line: &Line, content: &[u8]) -> Result<()> {
        fs::create_dir_all(&self.folder)?;
        replace(&self.folder.join(kind.name_of(line)), content)
    }

    /// Returns nothing if there is no such file.
    pub fn read(&self, kind: Kind, line: &Line) -> Option<Vec<u8>> {
        fs::read(self.folder.join(kind.name_of(line))).ok()
    }

    /// Puts the files of these lines aside, or none if one of them fails.
    pub fn delete(&self, kinds: &[Kind], lines: &[Line]) -> Result<()> {
        if files(kinds, lines).next().is_none() {
            return Ok(());
        }
        fs::create_dir_all(&self.deleted)?;
        for (kind, line) in files(kinds, lines) {
            let name = kind.name_of(line);
            match fs::rename(self.folder.join(&name), self.deleted.join(&name)) {
                // The user may have removed the file.
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    self.restore(files(kinds, lines));
                    return Err(error).with_context(|| format!("could not delete a {kind}"));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Brings back these files, as far as they are still there.
    pub fn restore<'a>(&self, files: impl IntoIterator<Item = (Kind, &'a Line)>) {
        for (kind, line) in files {
            let name = kind.name_of(line);
            let _ = fs::rename(self.deleted.join(&name), self.folder.join(&name));
        }
    }
}
