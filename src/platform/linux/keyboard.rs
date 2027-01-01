//! Says what the keys mean in the layouts that the user has chosen.

use std::os::fd::OwnedFd;

use xkbcommon::xkb::{self, Keycode, Keysym};

/// Wayland counts the keys from a different start than layouts do.
const KEYCODE_OFFSET: u32 = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Modifiers {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub win: bool,
}

#[derive(Default)]
pub struct Keyboard {
    /// Nothing until the desktop has sent the layouts.
    state: Option<xkb::State>,
}

impl Keyboard {
    pub fn set_layouts(&mut self, file: OwnedFd, size: u32) {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        // The desktop never changes a file that it has sent.
        let layouts = unsafe {
            xkb::Keymap::new_from_fd(
                &context,
                file,
                size as usize,
                xkb::KEYMAP_FORMAT_TEXT_V1,
                xkb::KEYMAP_COMPILE_NO_FLAGS,
            )
        };
        self.state = layouts.ok().flatten().map(|it| xkb::State::new(&it));
    }

    pub fn set_modifiers(&mut self, pressed: u32, latched: u32, locked: u32, layout: u32) {
        if let Some(state) = &mut self.state {
            state.update_mask(pressed, latched, locked, 0, 0, layout);
        }
    }

    pub fn modifiers(&self) -> Modifiers {
        let holds = |name| {
            self.state
                .as_ref()
                .is_some_and(|it| it.mod_name_is_active(name, xkb::STATE_MODS_DEPRESSED))
        };
        Modifiers {
            alt: holds(xkb::MOD_NAME_ALT),
            ctrl: holds(xkb::MOD_NAME_CTRL),
            shift: holds(xkb::MOD_NAME_SHIFT),
            win: holds(xkb::MOD_NAME_LOGO),
        }
    }

    /// What the key means without other keys, in each layout. A Russian layout has no Q,
    /// but usually there is a second layout that does.
    pub fn meanings(&self, key: u32) -> Vec<Keysym> {
        let Some(state) = &self.state else {
            return Vec::new();
        };
        let (layouts, key) = (state.get_keymap(), Keycode::new(key + KEYCODE_OFFSET));
        (0..layouts.num_layouts_for_key(key))
            .flat_map(|layout| layouts.key_get_syms_by_level(key, layout, 0))
            .copied()
            .collect()
    }
}
