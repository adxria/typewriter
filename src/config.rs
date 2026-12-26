//! User settings and where the app keeps its files.

use std::{env, fs, io::ErrorKind, path::PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::{ocr::Language, shortcut::Shortcut};

const DEFAULT_CONFIG: &str = r#"# typewriter settings. Restart typewriter after changing them.

# Freezes the screen so you can drag a box over the text you want.
# Combine Ctrl, Alt, Shift and Win with a letter, a digit, F1 to F24, Space,
# Insert, Delete, Home, End, PageUp, PageDown, Pause or PrintScreen.
shortcut = "Alt+Q"

# "ja" fixes typical mistakes in Japanese text and leaves out furigana.
# "other" keeps the text exactly as it was recognized.
language = "ja"
"#;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_shortcut")]
    pub shortcut: Shortcut,
    #[serde(default)]
    pub language: Language,
}

fn default_shortcut() -> Shortcut {
    Shortcut {
        alt: true,
        ctrl: false,
        shift: false,
        win: false,
        key: b'Q'.into(),
    }
}

/// The app's files live in a `data` folder next to the program if there is
/// one, which makes it portable, and in the user's profile otherwise.
pub struct Paths {
    pub config: PathBuf,
    pub screen_ai: PathBuf,
}

impl Paths {
    pub fn find() -> Result<Self> {
        let portable = env::current_exe()?.with_file_name("data");
        let data = if portable.is_dir() {
            portable
        } else {
            PathBuf::from(env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?)
                .join("typewriter")
        };
        fs::create_dir_all(&data)
            .with_context(|| format!("could not create {}", data.display()))?;
        Ok(Self {
            config: data.join("config.toml"),
            screen_ai: data.join("screen-ai"),
        })
    }
}

impl Config {
    /// Reads the settings, creating the file with defaults the first time.
    pub fn load(paths: &Paths) -> Result<Self> {
        let path = &paths.config;
        let text = match fs::read_to_string(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                fs::write(path, DEFAULT_CONFIG).map(|()| DEFAULT_CONFIG.to_owned())
            }
            result => result,
        }
        .with_context(|| format!("could not open {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("there is a mistake in {}", path.display()))
    }

    fn parse(text: &str) -> Result<Self> {
        // Notepad can add a byte order mark, which TOML does not allow.
        Ok(toml::from_str(text.trim_start_matches('\u{feff}'))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_matches_the_built_in_defaults() {
        let written = Config::parse(DEFAULT_CONFIG).unwrap();
        let built_in = Config::parse("").unwrap();
        assert_eq!(written.shortcut, built_in.shortcut);
        assert_eq!(written.language, built_in.language);
    }

    #[test]
    fn reports_mistakes() {
        assert!(Config::parse("shortcut = \"Q\"").is_err());
        assert!(Config::parse("shortcutt = \"Alt+Q\"").is_err());
        assert!(Config::parse("\u{feff}language = \"other\"").is_ok());
    }
}
