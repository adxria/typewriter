//! Translates between the keys of [`Shortcut`](crate::shortcut::Shortcut), which have
//! the numbers of Windows, and the ones of Linux.

use xkbcommon::xkb::{Keysym, keysyms as sym};

use crate::shortcut::{MOUSE_4, MOUSE_5, MOUSE_MIDDLE};

/// What the mouse buttons are called in `linux/input-event-codes.h`.
pub const BUTTON_LEFT: u32 = 0x110;
pub const BUTTON_RIGHT: u32 = 0x111;
const BUTTONS: [(u16, u32); 5] = [
    (MOUSE_MIDDLE, 0x112),
    (MOUSE_4, 0x113),
    (MOUSE_5, 0x114),
    // Some mice report these for the same two buttons.
    (MOUSE_4, 0x116),
    (MOUSE_5, 0x115),
];

/// What a key stands for without Shift and Num Lock.
const KEYS: [(u16, u32); 49] = [
    (0x08, sym::KEY_BackSpace),
    (0x09, sym::KEY_Tab),
    (0x0d, sym::KEY_Return),
    (0x13, sym::KEY_Pause),
    (0x14, sym::KEY_Caps_Lock),
    (0x1b, sym::KEY_Escape),
    (0x20, sym::KEY_space),
    (0x21, sym::KEY_Prior),
    (0x22, sym::KEY_Next),
    (0x23, sym::KEY_End),
    (0x24, sym::KEY_Home),
    (0x25, sym::KEY_Left),
    (0x26, sym::KEY_Up),
    (0x27, sym::KEY_Right),
    (0x28, sym::KEY_Down),
    (0x2c, sym::KEY_Print),
    (0x2d, sym::KEY_Insert),
    (0x2e, sym::KEY_Delete),
    (0x5d, sym::KEY_Menu),
    (0x60, sym::KEY_KP_Insert),
    (0x61, sym::KEY_KP_End),
    (0x62, sym::KEY_KP_Down),
    (0x63, sym::KEY_KP_Next),
    (0x64, sym::KEY_KP_Left),
    (0x65, sym::KEY_KP_Begin),
    (0x66, sym::KEY_KP_Right),
    (0x67, sym::KEY_KP_Home),
    (0x68, sym::KEY_KP_Up),
    (0x69, sym::KEY_KP_Prior),
    (0x6a, sym::KEY_KP_Multiply),
    (0x6b, sym::KEY_KP_Add),
    (0x6d, sym::KEY_KP_Subtract),
    (0x6e, sym::KEY_KP_Delete),
    (0x6f, sym::KEY_KP_Divide),
    (0x90, sym::KEY_Num_Lock),
    (0x91, sym::KEY_Scroll_Lock),
    (0xba, sym::KEY_semicolon),
    (0xbb, sym::KEY_equal),
    (0xbc, sym::KEY_comma),
    (0xbd, sym::KEY_minus),
    (0xbe, sym::KEY_period),
    (0xbf, sym::KEY_slash),
    (0xc0, sym::KEY_grave),
    (0xdb, sym::KEY_bracketleft),
    (0xdc, sym::KEY_backslash),
    (0xdd, sym::KEY_bracketright),
    (0xde, sym::KEY_apostrophe),
    (0xe2, sym::KEY_less),
    // The second Enter key has the same number.
    (0x0d, sym::KEY_KP_Enter),
];

const F1: u16 = 0x70;
const F24: u16 = 0x87;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Trigger {
    Key(Keysym),
    Button(u32),
}

/// Returns nothing for keys that only exist on Windows.
pub fn trigger_of(key: u16) -> Option<Trigger> {
    let button = BUTTONS.iter().find(|(known, _)| *known == key);
    if let Some(&(_, button)) = button {
        return Some(Trigger::Button(button));
    }
    let keysym = match key {
        // Digits and letters have the same numbers, but Linux uses the small letters.
        0x30..=0x39 => key.into(),
        0x41..=0x5a => u32::from(key) + 0x20,
        F1..=F24 => sym::KEY_F1 + u32::from(key - F1),
        _ => KEYS.iter().find(|(known, _)| *known == key)?.1,
    };
    Some(Trigger::Key(keysym.into()))
}

pub fn key_of(trigger: Trigger) -> Option<u16> {
    let keysym = match trigger {
        Trigger::Key(keysym) => keysym.raw(),
        Trigger::Button(button) => {
            let (key, _) = BUTTONS.iter().find(|(_, known)| *known == button)?;
            return Some(*key);
        }
    };
    match keysym {
        0x30..=0x39 => Some(keysym as u16),
        0x61..=0x7a => Some(keysym as u16 - 0x20),
        sym::KEY_F1..=sym::KEY_F24 => Some((keysym - sym::KEY_F1) as u16 + F1),
        _ => KEYS
            .iter()
            .find(|(_, known)| *known == keysym)
            .map(|(key, _)| *key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::Shortcut;

    #[test]
    fn knows_every_key_with_a_name() {
        for name in [
            "Q",
            "5",
            "F1",
            "F24",
            "`",
            "PageUp",
            "Numpad5",
            "NumpadDot",
            "MouseMiddle",
            "Mouse4",
            "Mouse5",
            "PrintScreen",
            "Esc",
            "/",
        ] {
            let key = name.parse::<Shortcut>().unwrap().key;
            let trigger = trigger_of(key).unwrap();
            assert_eq!(key_of(trigger), Some(key), "{name}");
        }
        let all = (1..=0xfe).filter_map(|key| Some((key, trigger_of(key)?)));
        for (key, trigger) in all {
            assert_eq!(key_of(trigger), Some(key));
        }
    }

    #[test]
    fn uses_the_names_of_linux() {
        assert_eq!(trigger_of(0x51), Some(Trigger::Key(Keysym::q)));
        assert_eq!(trigger_of(0x87), Some(Trigger::Key(Keysym::F24)));
        assert_eq!(trigger_of(0x07), None);
    }
}
