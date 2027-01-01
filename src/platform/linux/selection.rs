//! The frozen screen on which the user drags a box.

use std::{cell::RefCell, rc::Rc};

use anyhow::Result;
use xkbcommon::xkb::Keysym;

use super::{
    canvas::{Area, Point},
    cover::{Cover, Input, Reaction},
    keys::{BUTTON_LEFT, BUTTON_RIGHT, Trigger},
};
use crate::platform::Grab;

/// Smaller boxes are treated as an accidental click.
const MIN_SIZE: i32 = 5;

/// Returns nothing if the user has cancelled.
pub fn select(cover: Cover, with_scene: bool) -> Result<Option<Grab>> {
    let pictures = cover.capture()?;
    let selection = Rc::new(RefCell::new(Selection::default()));
    cover.freeze(&pictures, {
        let selection = selection.clone();
        move |input| selection.borrow_mut().react(input)
    })?;
    let selected = selection.borrow().selected;
    Ok(selected.map(|(monitor, area)| {
        let picture = &pictures[monitor];
        Grab {
            picture: picture.crop(area),
            // Wayland does not say where the window of the game is.
            scene: with_scene.then(|| picture.crop(picture.whole())),
        }
    }))
}

#[derive(Default)]
struct Selection {
    monitor: usize,
    pointer: Point,
    /// The corner where the drag began, while the button is down.
    start: Option<Point>,
    /// The key or button that cancels when the user lets go of it. Without waiting for
    /// that, the game would notice it.
    cancelling: Option<u32>,
    selected: Option<(usize, Area)>,
}

impl Selection {
    fn react(&mut self, input: Input) -> Reaction {
        match input {
            Input::Moved { monitor, to, held } => {
                self.monitor = monitor;
                let before = std::mem::replace(&mut self.pointer, to);
                let Some(start) = &mut self.start else {
                    return Reaction::Nothing;
                };
                // With Ctrl, the first corner follows and the box moves.
                if held.ctrl {
                    start.x += to.x - before.x;
                    start.y += to.y - before.y;
                }
                Reaction::Highlight(Some((monitor, Area::between(*start, to))))
            }
            Input::Pressed { code, meanings, .. } => {
                let has = |trigger| meanings.contains(&trigger);
                if has(Trigger::Button(BUTTON_LEFT)) {
                    self.start = Some(self.pointer);
                } else if has(Trigger::Button(BUTTON_RIGHT)) || has(Trigger::Key(Keysym::Escape)) {
                    self.cancelling = Some(code);
                }
                Reaction::Nothing
            }
            Input::Released { code } if self.cancelling == Some(code) => Reaction::Finish,
            Input::Released { code: BUTTON_LEFT } => {
                let Some(start) = self.start.take() else {
                    return Reaction::Nothing;
                };
                let area = Area::between(start, self.pointer);
                if area.width() < MIN_SIZE || area.height() < MIN_SIZE {
                    return Reaction::Highlight(None);
                }
                self.selected = Some((self.monitor, area));
                Reaction::Finish
            }
            Input::Released { .. } => Reaction::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::linux::keyboard::Modifiers;

    const ESCAPE: u32 = 1;

    fn press(selection: &mut Selection, trigger: Trigger, code: u32) -> Reaction {
        selection.react(Input::Pressed {
            code,
            meanings: vec![trigger],
            held: Modifiers::default(),
        })
    }

    fn move_to(selection: &mut Selection, x: i32, y: i32, ctrl: bool) -> Reaction {
        let held = Modifiers {
            ctrl,
            ..Modifiers::default()
        };
        let to = Point { x, y };
        selection.react(Input::Moved {
            monitor: 1,
            to,
            held,
        })
    }

    #[test]
    fn selects_a_box() {
        let mut selection = Selection::default();
        move_to(&mut selection, 50, 60, false);
        press(&mut selection, Trigger::Button(BUTTON_LEFT), BUTTON_LEFT);
        move_to(&mut selection, 20, 10, false);
        // Moves the whole box.
        move_to(&mut selection, 30, 15, true);
        let end = selection.react(Input::Released { code: BUTTON_LEFT });
        assert!(matches!(end, Reaction::Finish));
        let area = Area {
            left: 30,
            top: 15,
            right: 60,
            bottom: 65,
        };
        assert_eq!(selection.selected, Some((1, area)));
    }

    #[test]
    fn ignores_a_click() {
        let mut selection = Selection::default();
        press(&mut selection, Trigger::Button(BUTTON_LEFT), BUTTON_LEFT);
        move_to(&mut selection, 40, 4, false);
        let end = selection.react(Input::Released { code: BUTTON_LEFT });
        assert!(matches!(end, Reaction::Highlight(None)));
        assert_eq!(selection.selected, None);
    }

    #[test]
    fn cancels_when_the_key_is_up_again() {
        let mut selection = Selection::default();
        // It was pressed in the game.
        let early = selection.react(Input::Released { code: ESCAPE });
        assert!(matches!(early, Reaction::Nothing));
        let down = press(&mut selection, Trigger::Key(Keysym::Escape), ESCAPE);
        assert!(matches!(down, Reaction::Nothing));
        let up = selection.react(Input::Released { code: ESCAPE });
        assert!(matches!(up, Reaction::Finish));
        assert_eq!(selection.selected, None);
    }
}
