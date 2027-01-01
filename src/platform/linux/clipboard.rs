//! Copies text. On Wayland, other programs get it from the app itself whenever the user
//! pastes, so the app keeps it until something else is copied.

use std::{fs::File, io::Write, thread};

use anyhow::{Context, Result};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{EVT_DATA_OFFER_OPCODE, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1,
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

use super::wayland;

/// What different programs call plain text.
const KINDS: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "STRING",
    "TEXT",
];

struct Clipboard {
    text: String,
    /// Something else was copied since then.
    is_over: bool,
}

pub fn set_text(text: &str) -> Result<()> {
    let connection = wayland::connect()?;
    let (globals, mut events) = registry_queue_init::<Clipboard>(&connection)?;
    let queue = events.handle();
    let manager: ExtDataControlManagerV1 = globals.bind(&queue, 1..=1, ())?;
    let seat: WlSeat = globals.bind(&queue, 1..=1, ())?;
    let source = manager.create_data_source(&queue, ());
    for kind in KINDS {
        source.offer(kind.to_owned());
    }
    let device = manager.get_data_device(&seat, &queue, ());
    device.set_selection(Some(&source));

    let mut clipboard = Clipboard {
        text: text.to_owned(),
        is_over: false,
    };
    events
        .roundtrip(&mut clipboard)
        .context("the desktop has refused the text")?;
    thread::spawn(
        move || {
            while !clipboard.is_over && events.blocking_dispatch(&mut clipboard).is_ok() {}
        },
    );
    Ok(())
}

impl Dispatch<ExtDataControlSourceV1, ()> for Clipboard {
    fn event(
        clipboard: &mut Self,
        _: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { fd, .. } => {
                // This only fails if the other program does not want the text anymore.
                let _ = File::from(fd).write_all(clipboard.text.as_bytes());
            }
            ext_data_control_source_v1::Event::Cancelled => clipboard.is_over = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for Clipboard {
    fn event(
        _: &mut Self,
        _: &ExtDataControlDeviceV1,
        _: <ExtDataControlDeviceV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    // The compositor also describes what others have copied.
    event_created_child!(Clipboard, ExtDataControlDeviceV1, [
        EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}

impl Dispatch<WlRegistry, GlobalListContents> for Clipboard {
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

delegate_noop!(Clipboard: ignore WlSeat);
delegate_noop!(Clipboard: ignore ExtDataControlManagerV1);
delegate_noop!(Clipboard: ignore ExtDataControlOfferV1);
