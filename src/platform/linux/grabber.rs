//! Lets the user grab text from the screen.
//!
//! | Part          | What it does                         | Needs from the compositor     |
//! | ------------- | ------------------------------------ | ----------------------------- |
//! | [`hotkey`]    | notices the shortcut                 | xx-hotkey, not required       |
//! | `screen`      | copies what is on the monitors       | ext-image-copy-capture        |
//! | `cover`       | shows something above everything else | wlr-layer-shell               |
//! | [`clipboard`] | copies the text                      | ext-data-control              |
//!
//! Only Hyprland is supported for now. Nothing outside of these files knows how they do
//! it, so another desktop can get another way for each of them.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, mpsc::Sender},
    thread,
};

use anyhow::{Error, Result};

use super::{
    clipboard,
    cover::{Cover, Stopper},
    hotkey::Hotkey,
    inbox::{Inbox, Message},
    recording, selection, wayland,
};
use crate::{
    app::Event,
    platform::{Features, Grab, Grabber},
    shortcut::Shortcut,
};

pub struct ScreenGrabber {
    /// Nothing if the desktop has to notice the shortcut.
    hotkey: Option<Arc<Hotkey>>,
    inbox: Rc<Inbox>,
    messages: Sender<Message>,
    selecting: RefCell<Option<Stopper>>,
    recording: RefCell<Option<Stopper>>,
}

impl ScreenGrabber {
    /// Returns nothing if the desktop does not allow it.
    pub fn new(
        inbox: Rc<Inbox>,
        messages: Sender<Message>,
        shortcut: Option<Shortcut>,
    ) -> Option<Self> {
        if !wayland::can_freeze() {
            return None;
        }
        let tell = {
            let messages = messages.clone();
            // This only fails when the app is about to end.
            move |event| drop(messages.send(Message::App(event)))
        };
        let hotkey = Hotkey::start(tell).ok();
        if let Some(hotkey) = &hotkey {
            hotkey.set(shortcut);
        }
        Some(Self {
            hotkey,
            inbox,
            messages,
            selecting: RefCell::default(),
            recording: RefCell::default(),
        })
    }
}

impl Grabber for ScreenGrabber {
    fn features(&self) -> Features {
        Features {
            grab: true,
            shortcut: self.hotkey.is_some(),
            recording_takes_focus: true,
        }
    }

    fn set_shortcut(&self, shortcut: Option<Shortcut>) {
        if let Some(hotkey) = &self.hotkey {
            hotkey.set(shortcut);
        }
    }

    fn record_shortcut(&self, answer: Sender<Shortcut>) {
        self.stop_recording();
        let complain = {
            let messages = self.messages.clone();
            move |error: Error| {
                let problem = ("Could not record a shortcut", error);
                let _ = messages.send(Message::App(Event::Problem(problem)));
            }
        };
        let cover = match Cover::open() {
            Ok(cover) => cover,
            Err(error) => return complain(error),
        };
        self.recording.replace(Some(cover.stopper()));
        // Otherwise the current shortcut could not be chosen again.
        let pause = self.hotkey.as_ref().map(Hotkey::pause);
        thread::spawn(move || {
            let recorded = recording::record(cover);
            drop(pause);
            match recorded {
                // This only fails if nobody waits for it anymore.
                Ok(Some(shortcut)) => drop(answer.send(shortcut)),
                Ok(None) => {}
                Err(error) => complain(error),
            }
        });
    }

    fn stop_recording(&self) {
        if let Some(recording) = self.recording.take() {
            recording.stop();
        }
    }

    fn select(&self, with_scene: bool) -> Result<Option<Grab>> {
        let cover = Cover::open()?;
        self.selecting.replace(Some(cover.stopper()));
        let messages = self.messages.clone();
        thread::spawn(move || {
            let selected = selection::select(cover, with_scene);
            let _ = messages.send(Message::Selected(selected));
        });
        let selected = self.inbox.handle();
        self.selecting.take();
        selected.unwrap_or(Ok(None))
    }

    fn cancel(&self) -> bool {
        let selecting = self.selecting.borrow();
        if let Some(selecting) = &*selecting {
            selecting.stop();
        }
        selecting.is_some()
    }

    fn copy(&self, text: &str) -> Result<()> {
        clipboard::set_text(text)
    }
}
