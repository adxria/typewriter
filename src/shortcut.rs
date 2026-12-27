//! Keyboard shortcuts written as text, such as `Alt+Q` or `Ctrl+Shift+F8`.

use std::{fmt, str::FromStr};

use anyhow::{Context, Error, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Shortcut {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub win: bool,
    /// Windows virtual key code, which mouse buttons have too.
    pub key: u16,
}

pub const MOUSE_MIDDLE: u16 = 0x04;
pub const MOUSE_4: u16 = 0x05;
pub const MOUSE_5: u16 = 0x06;

/// No keyboard has this key, so pressing it has no effect in any program. The
/// app presses it itself, which must not count as the shortcut.
pub const UNASSIGNED_KEY: u16 = 0xe8;

/// Signs are named after their place on an American keyboard.
const NAMED_KEYS: &[(&str, u16)] = &[
    ("MouseMiddle", MOUSE_MIDDLE),
    ("Mouse4", MOUSE_4),
    ("Mouse5", MOUSE_5),
    ("Backspace", 0x08),
    ("Tab", 0x09),
    ("Enter", 0x0d),
    ("Pause", 0x13),
    ("CapsLock", 0x14),
    ("Esc", 0x1b),
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("PrintScreen", 0x2c),
    ("Insert", 0x2d),
    ("Delete", 0x2e),
    ("Menu", 0x5d),
    ("NumpadMultiply", 0x6a),
    ("NumpadPlus", 0x6b),
    ("NumpadMinus", 0x6d),
    ("NumpadDot", 0x6e),
    ("NumpadDivide", 0x6f),
    ("NumLock", 0x90),
    ("ScrollLock", 0x91),
    (";", 0xba),
    ("=", 0xbb),
    (",", 0xbc),
    ("-", 0xbd),
    (".", 0xbe),
    ("/", 0xbf),
    ("`", 0xc0),
    ("[", 0xdb),
    ("\\", 0xdc),
    ("]", 0xdd),
    ("'", 0xde),
];
/// Names that end with a number: the number of the first key, its code and how
/// many keys there are.
const NUMBERED_KEYS: &[(&str, u16, u16, u16)] = &[
    ("F", 1, 0x70, 24),
    ("Numpad", 0, 0x60, 10),
    // Any other key, by its code.
    ("Key", 1, 0x01, 0xfe),
];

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
        ensure!(
            shortcut.key != 0,
            "\"{text}\" needs a main key, for example Alt+Q"
        );
        Ok(shortcut)
    }
}

/// Whether a shortcut can have this as its main key. With the left or right
/// mouse button the computer could not be used anymore.
pub fn is_main_key(code: u16) -> bool {
    let is_click = matches!(code, 0x01 | 0x02);
    let is_modifier = matches!(code, 0x10..=0x12 | 0x5b | 0x5c | 0xa0..=0xa5);
    (0x01..=0xfe).contains(&code) && !is_click && !is_modifier && code != UNASSIGNED_KEY
}

fn key_code(name: &str) -> Option<u16> {
    if let [byte] = name.as_bytes()
        && byte.is_ascii_alphanumeric()
    {
        return Some(byte.to_ascii_uppercase().into());
    }
    let named = NAMED_KEYS
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map(|&(_, code)| code);
    let numbered = || {
        let digits = name.find(|c: char| c.is_ascii_digit())?;
        let (word, number) = name.split_at(digits);
        let number: u16 = number.parse().ok()?;
        let &(_, first, code, count) = NUMBERED_KEYS
            .iter()
            .find(|(known, ..)| known.eq_ignore_ascii_case(word))?;
        let index = number.checked_sub(first).filter(|index| *index < count)?;
        Some(code + index)
    };
    named.or_else(numbered).filter(|&code| is_main_key(code))
}

fn key_name(code: u16) -> String {
    if let Some((name, _)) = NAMED_KEYS.iter().find(|&&(_, known)| known == code) {
        return (*name).to_owned();
    }
    if let 0x30..=0x39 | 0x41..=0x5a = code {
        return char::from(code as u8).into();
    }
    NUMBERED_KEYS
        .iter()
        .find(|(_, _, start, count)| (*start..start + count).contains(&code))
        .map(|(word, first, start, _)| format!("{word}{}", code - start + first))
        .unwrap_or_default()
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
        f.write_str(&key_name(self.key))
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

/// For settings where the shortcut can be turned off, which is written as "none".
pub mod or_none {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    use super::Shortcut;

    const NONE: &str = "none";

    pub fn serialize<S: Serializer>(
        shortcut: &Option<Shortcut>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match shortcut {
            Some(shortcut) => serializer.collect_str(shortcut),
            None => serializer.serialize_str(NONE),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Shortcut>, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text.eq_ignore_ascii_case(NONE) {
            return Ok(None);
        }
        text.parse().map(Some).map_err(D::Error::custom)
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
            ("f", "F"),
            ("alt+`", "Alt+`"),
            ("backspace", "Backspace"),
            ("Ctrl+mouse4", "Ctrl+Mouse4"),
            ("numpad0", "Numpad0"),
            ("Key192", "`"),
        ] {
            assert_eq!(text.parse::<Shortcut>().unwrap().to_string(), normal);
        }
        assert_eq!("Alt+Q".parse::<Shortcut>().unwrap().key, 0x51);
    }

    #[test]
    fn every_key_has_a_name_that_can_be_read() {
        for code in (0..=0x100).filter(|&code| is_main_key(code)) {
            assert_eq!(key_code(&key_name(code)), Some(code), "{code}");
        }
    }

    #[test]
    fn rejects_unusable_shortcuts() {
        for text in [
            "", "Alt", "Alt+", "Alt+Q+W", "Alt+F25", "Alt+F0", "Alt+ö", "Key1", "Key16", "Key232",
            "Key255", "Numpad",
        ] {
            assert!(text.parse::<Shortcut>().is_err(), "{text}");
        }
    }
}
