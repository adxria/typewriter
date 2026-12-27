//! Finds the covers of installed games, which Steam keeps on this computer.

use std::{
    fs,
    path::{Path, PathBuf},
};

use windows::{
    Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW},
    core::w,
};

/// Steam has used both names.
const COVER_NAMES: [&str; 2] = ["library_600x900.jpg", "library_capsule.jpg"];

/// Returns the cover as a JPEG picture.
pub fn cover(game: &str) -> Option<Vec<u8>> {
    cover_in(&folder()?, game)
}

fn folder() -> Option<PathBuf> {
    let mut path = [0; 1024];
    let mut size = size_of_val(&path) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Valve\\Steam"),
            w!("SteamPath"),
            RRF_RT_REG_SZ,
            None,
            Some((&raw mut path).cast()),
            Some(&mut size),
        )
    };
    let length = path.iter().position(|&c| c == 0)?;
    result
        .is_ok()
        .then(|| String::from_utf16_lossy(&path[..length]).into())
}

fn cover_in(steam: &Path, game: &str) -> Option<Vec<u8>> {
    let game = simplify(game);
    let libraries = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).ok()?;
    let id = values(&libraries, "path")
        .filter_map(|library| fs::read_dir(Path::new(&library).join("steamapps")).ok())
        .flat_map(|files| files.flatten())
        .filter(|file| file.path().extension().is_some_and(|it| it == "acf"))
        .filter_map(|file| fs::read_to_string(file.path()).ok())
        .find(|about| values(about, "name").any(|name| simplify(&name) == game))
        .and_then(|about| values(&about, "appid").next())?;

    let pictures = steam.join("appcache/librarycache").join(id);
    // Newer covers are one folder further down.
    let folders = fs::read_dir(&pictures).ok()?.flatten();
    folders
        .map(|folder| folder.path())
        .chain([pictures.clone()])
        .flat_map(|folder| COVER_NAMES.map(|name| folder.join(name)))
        .find_map(|path| fs::read(path).ok())
}

/// The values with this name in a file of Steam, which has one on each line:
/// `"name"  "value"`.
fn values(text: &str, name: &str) -> impl Iterator<Item = String> {
    text.lines().filter_map(move |line| {
        let mut parts = line.split('"').skip(1).step_by(2);
        let is_wanted = parts.next() == Some(name);
        let value = parts.next().filter(|_| is_wanted)?;
        Some(value.replace(r"\\", r"\"))
    })
}

/// The same game can be written as "RESIDENT EVIL 3" and "Resident Evil™ 3".
fn simplify(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder::TestFolder;

    #[test]
    fn finds_covers_by_name() {
        let folder = TestFolder::new();
        let steam = &folder.path;
        let write = |path: &str, text: &str| {
            let path = steam.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        let library = steam.join("games");
        let library = library.display().to_string().replace('\\', r"\\");
        let libraries = format!("\"0\"\n{{\n\t\"path\"\t\t\"{library}\"\n}}\n");
        write("steamapps/libraryfolders.vdf", &libraries);
        for (id, name) in [("10", "Resident Evil™ 3"), ("20", "鬼武者"), ("30", "Bare")] {
            let about =
                format!("\"AppState\"\n{{\n\t\"appid\"\t\"{id}\"\n\t\"name\"\t\"{name}\"\n}}");
            write(&format!("games/steamapps/appmanifest_{id}.acf"), &about);
        }
        write("appcache/librarycache/10/library_600x900.jpg", "old");
        write("appcache/librarycache/10/logo.png", "logo");
        write("appcache/librarycache/20/ab12/library_capsule.jpg", "new");

        assert_eq!(cover_in(steam, "RESIDENT EVIL 3").unwrap(), b"old");
        assert_eq!(cover_in(steam, "鬼武者").unwrap(), b"new");
        for game in ["Resident Evil 2", "Bare", "", ".."] {
            assert_eq!(cover_in(steam, game), None, "{game}");
        }
    }
}
