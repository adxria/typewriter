//! Keyboard shortcuts written as text, such as `Alt+Q` or `Ctrl+Shift+F8`.

use std::{fmt, str::FromStr};

use anyhow::{Context, Error, Result, bail, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Shortcut {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub win: bool,
    /// Windows virtual key code.
    pub key: u16,
}

const NAMED_KEYS: &[(&str, u16)] = &[
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("PrintScreen", 0x2c),
    ("Insert", 0x2d),
    ("Delete", 0x2e),
    ("Pause", 0x13),
];
const F1: u16 = 0x70;

impl FromStr for Shortcut {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let mut shortcut = Self {
            alt: false,
            ctrl: false,
            shift: false,
            win: false,
            key: 0,
        };
        for part in text.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "alt" => shortcut.alt = true,
                "ctrl" => shortcut.ctrl = true,
                "shift" => shortcut.shift = true,
                "win" => shortcut.win = true,
                _ => {
                    ensure!(shortcut.key == 0, "\"{text}\" has more than one main key");
                    shortcut.key = key_code(part)
                        .with_context(|| format!("\"{part}\" in \"{text}\" is not a known key"))?;
                }
            }
        }
        if shortcut.key == 0 {
            bail!("\"{text}\" needs a main key, for example Alt+Q");
        }
        let types_text = matches!(shortcut.key, 0x20 | 0x30..=0x39 | 0x41..=0x5a);
        ensure!(
            !types_text || shortcut.alt || shortcut.ctrl || shortcut.win,
            "\"{text}\" would block normal typing, add Alt, Ctrl or Win"
        );
        Ok(shortcut)
    }
}

fn key_code(name: &str) -> Option<u16> {
    if let [byte] = name.as_bytes()
        && byte.is_ascii_alphanumeric()
    {
        return Some(byte.to_ascii_uppercase().into());
    }
    if let Some(number) = name.strip_prefix(['F', 'f'])
        && let Ok(number @ 1..=24) = number.parse::<u16>()
    {
        return Some(F1 + number - 1);
    }
    NAMED_KEYS
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map(|&(_, code)| code)
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (used, name) in [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.win, "Win"),
        ] {
            if used {
                write!(f, "{name}+")?;
            }
        }
        if let Some((name, _)) = NAMED_KEYS.iter().find(|&&(_, code)| code == self.key) {
            write!(f, "{name}")
        } else if self.key >= F1 {
            write!(f, "F{}", self.key - F1 + 1)
        } else {
            write!(f, "{}", char::from(self.key as u8))
        }
    }
}

impl TryFrom<String> for Shortcut {
    type Error = Error;

    fn try_from(text: String) -> Result<Self> {
        text.parse()
    }
}

impl From<Shortcut> for String {
    fn from(shortcut: Shortcut) -> Self {
        shortcut.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_shortcuts() {
        for (text, normal) in [
            ("Alt+Q", "Alt+Q"),
            ("shift + ctrl + f8", "Ctrl+Shift+F8"),
            ("F24", "F24"),
            ("win+space", "Win+Space"),
            ("PrintScreen", "PrintScreen"),
        ] {
            assert_eq!(text.parse::<Shortcut>().unwrap().to_string(), normal);
        }
        assert_eq!("Alt+Q".parse::<Shortcut>().unwrap().key, 0x51);
    }

    #[test]
    fn rejects_unusable_shortcuts() {
        for text in [
            "", "Alt", "Alt+", "Q", "Shift+Q", "Alt+Q+W", "Alt+F25", "Alt+ö",
        ] {
            assert!(text.parse::<Shortcut>().is_err(), "{text}");
        }
    }
}
