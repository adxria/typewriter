//! What everything that talks to the compositor shares.

use std::{
    ffi::CStr,
    fs::File,
    io::Write,
    os::fd::{AsFd, FromRawFd},
};

use anyhow::{Context, Result};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_registry::{self, WlRegistry},
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
    },
};

/// What the compositor has to offer for a frozen screen.
const NEEDED: [&str; 8] = [
    "wl_seat",
    "wl_shm",
    "wl_subcompositor",
    "wp_viewporter",
    "zwlr_layer_shell_v1",
    "ext_image_copy_capture_manager_v1",
    "ext_output_image_capture_source_manager_v1",
    "ext_data_control_manager_v1",
];

pub fn connect() -> Result<Connection> {
    Connection::connect_to_env().context("this desktop does not use Wayland")
}

pub fn can_freeze() -> bool {
    let offered = || -> Result<Vec<String>> {
        let (globals, _queue) = registry_queue_init::<Nobody>(&connect()?)?;
        let globals = globals.contents().clone_list();
        Ok(globals.into_iter().map(|global| global.interface).collect())
    };
    offered().is_ok_and(|offered| {
        NEEDED
            .iter()
            .all(|name| offered.iter().any(|it| it == name))
    })
}

/// Does not care about any events.
struct Nobody;

impl Dispatch<WlRegistry, GlobalListContents> for Nobody {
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

delegate_noop!(Nobody: ignore WlShm);

/// A file that only exists in memory, which the compositor can read and write too.
pub fn memory(content: &[u8]) -> Result<File> {
    const NAME: &CStr = c"typewriter";
    let file = unsafe { libc::memfd_create(NAME.as_ptr(), libc::MFD_CLOEXEC) };
    if file < 0 {
        return Err(std::io::Error::last_os_error()).context("there is no memory for a picture");
    }
    let mut file = unsafe { File::from_raw_fd(file) };
    file.write_all(content)?;
    Ok(file)
}

/// Lets the compositor use a file from [`memory`] as a picture with four bytes per pixel.
pub fn share<State>(
    file: &File,
    (width, height): (i32, i32),
    format: Format,
    shm: &WlShm,
    queue: &QueueHandle<State>,
) -> WlBuffer
where
    State: Dispatch<WlShmPool, ()> + Dispatch<WlBuffer, ()> + 'static,
{
    let pool = shm.create_pool(file.as_fd(), width * height * 4, queue, ());
    let buffer = pool.create_buffer(0, width, height, width * 4, format, queue, ());
    pool.destroy();
    buffer
}
