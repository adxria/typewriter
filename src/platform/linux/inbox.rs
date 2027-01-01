//! What the main thread has to do.

use std::{
    cell::{Cell, OnceCell},
    rc::{Rc, Weak},
    sync::mpsc::Receiver,
};

use anyhow::Result;

use crate::{
    app::{App, Event},
    platform::Grab,
};

pub enum Message {
    App(Event),
    /// The user has dragged a box or cancelled.
    Selected(Result<Option<Grab>>),
}

type AfterEvent = Box<dyn Fn(&App)>;

pub struct Inbox {
    messages: Receiver<Message>,
    app: OnceCell<Weak<App>>,
    after_event: OnceCell<AfterEvent>,
    has_quit: Cell<bool>,
}

impl Inbox {
    pub fn new(messages: Receiver<Message>) -> Self {
        Self {
            messages,
            app: OnceCell::new(),
            after_event: OnceCell::new(),
            has_quit: Cell::new(false),
        }
    }

    /// The app gets its events from now on. `after_event` is called after each.
    pub fn connect(&self, app: &Rc<App>, after_event: impl Fn(&App) + 'static) {
        // There is only one app.
        let _ = self.app.set(Rc::downgrade(app));
        let _ = self.after_event.set(Box::new(after_event));
    }

    /// Lets [`Self::handle`] return.
    pub fn quit(&self) {
        self.has_quit.set(true);
    }

    /// Passes events on to the app until the user has selected something. Returns nothing
    /// if the app has to end. The app calls this again while it handles an event.
    pub fn handle(&self) -> Option<Result<Option<Grab>>> {
        while !self.has_quit.get() {
            match self.messages.recv().ok()? {
                Message::App(event) => {
                    if let Some(app) = self.app.get().and_then(Weak::upgrade) {
                        app.handle(event);
                        if let Some(after_event) = self.after_event.get() {
                            after_event(&app);
                        }
                    }
                }
                Message::Selected(selected) => return Some(selected),
            }
        }
        None
    }
}
