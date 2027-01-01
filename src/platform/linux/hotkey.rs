//! Notices when the shortcut is pressed, whatever program is in front.
//!
//! The compositor does this for the app and keeps the keys away from other programs. It
//! can also refuse a shortcut, for example because the user has given it another meaning
//! in the settings of the desktop.
//!
//! The protocol is still an experiment, and so far only Hyprland has it, since 0.57. Other
//! desktops would need another way here, such as the portal for global shortcuts. Without
//! one, the user can let the desktop run `typewriter grab`.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
};

use anyhow::{Result, anyhow};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry::{self, WlRegistry},
};

use self::protocol::{
    xx_hotkey_manager_v1::{Modifiers, XxHotkeyManagerV1},
    xx_hotkey_v1::{self, XxHotkeyV1},
};
use super::{
    keys::{self, Trigger},
    wayland,
};
use crate::{app::Event, shortcut::Shortcut};

/// Made from the description in the folder `protocols`, which comes from Hyprland.
#[allow(clippy::all)]
mod protocol {
    use wayland_client;
    use wayland_client::protocol::*;

    mod interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("src/platform/linux/protocols/xx-hotkey-v1.xml");
    }
    use self::interfaces::*;

    wayland_scanner::generate_client_code!("src/platform/linux/protocols/xx-hotkey-v1.xml");
}

const PROBLEM: &str = "The shortcut does not work";

type Tell = Arc<dyn Fn(Event) + Send + Sync>;

pub struct Hotkey {
    connection: Connection,
    queue: QueueHandle<Listener>,
    manager: XxHotkeyManagerV1,
    tell: Tell,
    current: Mutex<Current>,
}

#[derive(Default)]
struct Current {
    shortcut: Option<Shortcut>,
    /// What the compositor knows of it.
    bound: Option<XxHotkeyV1>,
    /// How many [`Pause`]s there are.
    pauses: usize,
}

/// As long as this exists, the shortcut does nothing.
pub struct Pause(Arc<Hotkey>);

struct Listener {
    tell: Tell,
}

impl Hotkey {
    /// Fails if the compositor does not offer this.
    pub fn start(tell: impl Fn(Event) + Send + Sync + 'static) -> Result<Arc<Self>> {
        let connection = wayland::connect()?;
        let (globals, mut events) = registry_queue_init::<Listener>(&connection)?;
        let queue = events.handle();
        let manager: XxHotkeyManagerV1 = globals.bind(&queue, 1..=1, ())?;
        manager.set_app_id("typewriter".to_owned());
        let tell: Tell = Arc::new(tell);
        let mut listener = Listener { tell: tell.clone() };
        // Ends with the compositor.
        thread::spawn(move || while events.blocking_dispatch(&mut listener).is_ok() {});
        Ok(Arc::new(Self {
            connection,
            queue,
            manager,
            tell,
            current: Mutex::default(),
        }))
    }

    /// Without a shortcut, it is turned off.
    pub fn set(&self, shortcut: Option<Shortcut>) {
        let mut current = self.current();
        if current.shortcut != shortcut {
            current.shortcut = shortcut;
            self.update(&mut current);
        }
    }

    pub fn pause(self: &Arc<Self>) -> Pause {
        let mut current = self.current();
        current.pauses += 1;
        self.update(&mut current);
        Pause(self.clone())
    }

    fn current(&self) -> MutexGuard<'_, Current> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, current: &mut Current) {
        if let Some(bound) = current.bound.take() {
            bound.destroy();
        }
        if let Some(shortcut) = current.shortcut.as_ref().filter(|_| current.pauses == 0) {
            current.bound = self.bind(shortcut);
        }
        // The thread notices if the connection is broken.
        let _ = self.connection.flush();
    }

    fn bind(&self, shortcut: &Shortcut) -> Option<XxHotkeyV1> {
        let Some(trigger) = keys::trigger_of(shortcut.key) else {
            complain(&self.tell, shortcut, "this key is not supported on Linux");
            return None;
        };
        let modifiers = [
            (shortcut.alt, Modifiers::Alt),
            (shortcut.ctrl, Modifiers::Ctrl),
            (shortcut.shift, Modifiers::Shift),
            (shortcut.win, Modifiers::Super),
        ]
        .into_iter()
        .filter(|(used, _)| *used)
        .fold(Modifiers::empty(), |all, (_, one)| all | one);
        let hotkey = self.manager.create_hotkey(&self.queue, shortcut.clone());
        hotkey.set_description("Grab text from the screen".to_owned());
        match trigger {
            Trigger::Key(keysym) => hotkey.set_key_trigger(keysym.raw(), modifiers),
            Trigger::Button(button) => hotkey.set_button_trigger(button, modifiers),
        }
        hotkey.commit();
        Some(hotkey)
    }
}

impl Drop for Pause {
    fn drop(&mut self) {
        let mut current = self.0.current();
        current.pauses -= 1;
        self.0.update(&mut current);
    }
}

fn complain(tell: &Tell, shortcut: &Shortcut, reason: &str) {
    let text = anyhow!("{shortcut}: {reason}. You can choose another one in the settings.");
    tell(Event::Problem((PROBLEM, text)));
}

impl Dispatch<XxHotkeyV1, Shortcut> for Listener {
    fn event(
        listener: &mut Self,
        _: &XxHotkeyV1,
        event: xx_hotkey_v1::Event,
        shortcut: &Shortcut,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xx_hotkey_v1::Event::Triggered { .. } => (listener.tell)(Event::Shortcut),
            xx_hotkey_v1::Event::Denied { message, .. }
            | xx_hotkey_v1::Event::Revoked { message } => {
                let reason = if message.is_empty() {
                    "the desktop does not allow it"
                } else {
                    &message
                };
                complain(&listener.tell, shortcut, reason);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Listener {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Listener: ignore XxHotkeyManagerV1);
