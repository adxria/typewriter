//! Waits for a new shortcut, because browsers do not see every key.

use std::{cell::RefCell, rc::Rc};

use anyhow::Result;

use super::{
    cover::{Cover, Input, Reaction},
    keyboard::Modifiers,
    keys::{self, BUTTON_LEFT, BUTTON_RIGHT, Trigger},
};
use crate::shortcut::{self, Shortcut};

/// The number of Esc in shortcuts.
const ESCAPE: u16 = 0x1b;

/// Returns nothing if the user has cancelled with Esc or a click.
pub fn record(cover: Cover) -> Result<Option<Shortcut>> {
    let recording = Rc::new(RefCell::new(Recording::default()));
    cover.listen({
        let recording = recording.clone();
        move |input| recording.borrow_mut().react(input)
    })?;
    Ok(recording.take().shortcut)
}

#[derive(Default)]
struct Recording {
    shortcut: Option<Shortcut>,
    /// The key or button that has decided. Other programs would notice it if this did
    /// not wait until it is up again.
    decided: Option<u32>,
}

impl Recording {
    fn react(&mut self, input: Input) -> Reaction {
        match input {
            Input::Pressed {
                code,
                meanings,
                held,
            } if self.decided.is_none() => {
                let click = [BUTTON_LEFT, BUTTON_RIGHT].map(Trigger::Button);
                if meanings.iter().any(|it| click.contains(it)) {
                    self.decided = Some(code);
                }
                let key = meanings
                    .into_iter()
                    .filter_map(keys::key_of)
                    .find(|key| shortcut::is_main_key(*key));
                if let Some(key) = key {
                    self.decided = Some(code);
                    if key != ESCAPE || held != Modifiers::default() {
                        self.shortcut = Some(Shortcut {
                            alt: held.alt,
                            ctrl: held.ctrl,
                            shift: held.shift,
                            win: held.win,
                            key,
                        });
                    }
                }
                Reaction::Nothing
            }
            Input::Released { code } if self.decided == Some(code) => Reaction::Finish,
            _ => Reaction::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use xkbcommon::xkb::Keysym;

    use super::*;

    const CODE: u32 = 16;

    fn record(held: Modifiers, meanings: &[Trigger]) -> Option<String> {
        let mut recording = Recording::default();
        recording.react(Input::Pressed {
            code: CODE,
            meanings: meanings.to_vec(),
            held,
        });
        let end = recording.react(Input::Released { code: CODE });
        assert!(matches!(end, Reaction::Finish));
        recording.shortcut.map(|it| it.to_string())
    }

    #[test]
    fn finds_the_key_in_any_layout() {
        let held = Modifiers {
            alt: true,
            ..Modifiers::default()
        };
        let meanings = [Keysym::Cyrillic_shorti, Keysym::q].map(Trigger::Key);
        assert_eq!(record(held, &meanings).as_deref(), Some("Alt+Q"));
        let escape = [Trigger::Key(Keysym::Escape)];
        assert_eq!(record(held, &escape).as_deref(), Some("Alt+Esc"));
    }

    #[test]
    fn cancels_with_escape_or_a_click() {
        for trigger in [Trigger::Key(Keysym::Escape), Trigger::Button(BUTTON_LEFT)] {
            assert_eq!(record(Modifiers::default(), &[trigger]), None);
        }
        let side = [Trigger::Button(0x113)];
        let recorded = record(Modifiers::default(), &side);
        assert_eq!(recorded.as_deref(), Some("Mouse4"));
    }

    #[test]
    fn waits_for_a_main_key() {
        let mut recording = Recording::default();
        recording.react(Input::Pressed {
            code: 56,
            meanings: vec![Trigger::Key(Keysym::Alt_L)],
            held: Modifiers::default(),
        });
        let up = recording.react(Input::Released { code: 56 });
        assert!(matches!(up, Reaction::Nothing));
    }
}
