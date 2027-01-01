//! Copies what is on the monitors right now, without the mouse pointer.
//!
//! This asks the compositor directly, which KDE and GNOME do not allow. They would need
//! another way here, such as the screenshots of the desktop portal. Everything else only
//! needs one [`Canvas`] for each monitor.

use std::{fs::File, os::unix::fs::FileExt};

use anyhow::{Context, Result, bail, ensure};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::WlOutput,
        wl_registry::{self, WlRegistry},
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
    },
};
use wayland_protocols::ext::{
    image_capture_source::v1::client::{
        ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
        ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
        ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
    },
};

use super::{canvas::Canvas, wayland};

/// The ones that are understood here, all with four bytes per pixel.
const FORMATS: [Format; 6] = [
    Format::Xrgb8888,
    Format::Argb8888,
    Format::Xbgr8888,
    Format::Abgr8888,
    Format::Xrgb2101010,
    Format::Xbgr2101010,
];

struct Capture {
    shm: WlShm,
    shots: Vec<Shot>,
    problem: Option<&'static str>,
}

/// The picture of one monitor.
#[derive(Default)]
struct Shot {
    size: (i32, i32),
    /// The best one that the compositor offers, as an index.
    format: Option<usize>,
    /// There after the compositor has described the picture.
    file: Option<File>,
    is_ready: bool,
}

/// Returns the pictures in the order of the monitors.
pub fn capture(connection: &Connection, monitors: &[WlOutput]) -> Result<Vec<Canvas>> {
    let (globals, mut events) = registry_queue_init::<Capture>(connection)?;
    let queue = events.handle();
    let sources: ExtOutputImageCaptureSourceManagerV1 = globals.bind(&queue, 1..=1, ())?;
    let manager: ExtImageCopyCaptureManagerV1 = globals.bind(&queue, 1..=1, ())?;
    let mut capture = Capture {
        shm: globals.bind(&queue, 1..=1, ())?,
        shots: monitors.iter().map(|_| Shot::default()).collect(),
        problem: None,
    };
    let sessions: Vec<_> = monitors
        .iter()
        .enumerate()
        .map(|(index, monitor)| {
            let source = sources.create_source(monitor, &queue, ());
            manager.create_session(&source, Options::empty(), &queue, index)
        })
        .collect();

    while !capture.shots.iter().all(|shot| shot.is_ready) {
        events.blocking_dispatch(&mut capture)?;
        if let Some(problem) = capture.problem {
            bail!("the desktop has not sent a picture: {problem}");
        }
    }
    for session in sessions {
        session.destroy();
    }
    capture.shots.iter().map(Shot::read).collect()
}

impl Capture {
    /// Asks for the picture once its size and format are known.
    fn start(
        &mut self,
        index: usize,
        session: &ExtImageCopyCaptureSessionV1,
        queue: &QueueHandle<Self>,
    ) -> Result<()> {
        let shot = &mut self.shots[index];
        if shot.file.is_some() {
            return Ok(());
        }
        let format = FORMATS[shot.format.context("its format is not known")?];
        let (width, height) = shot.size;
        ensure!(width > 0 && height > 0, "it is empty");
        let file = wayland::memory(&[])?;
        file.set_len(width as u64 * height as u64 * 4)?;
        let buffer = wayland::share(&file, shot.size, format, &self.shm, queue);
        let frame = session.create_frame(queue, index);
        frame.attach_buffer(&buffer);
        frame.damage_buffer(0, 0, width, height);
        frame.capture();
        shot.file = Some(file);
        Ok(())
    }
}

impl Shot {
    fn read(&self) -> Result<Canvas> {
        let (width, height) = self.size;
        let mut pixels = vec![0; width as usize * height as usize * 4];
        let file = self.file.as_ref().context("there is no picture")?;
        file.read_exact_at(&mut pixels, 0)?;
        if let Some(format) = self.format {
            simplify(&mut pixels, FORMATS[format]);
        }
        Ok(Canvas {
            width,
            height,
            pixels,
        })
    }
}

/// Changes the pixels to blue, green and red with one byte each.
fn simplify(pixels: &mut [u8], format: Format) {
    let change: fn(u32) -> [u32; 3] = match format {
        Format::Xbgr8888 | Format::Abgr8888 => |pixel| [pixel >> 16, pixel >> 8, pixel],
        // Monitors with more colors have 10 bits for each.
        Format::Xrgb2101010 => |pixel| [pixel >> 2, pixel >> 12, pixel >> 22],
        Format::Xbgr2101010 => |pixel| [pixel >> 22, pixel >> 12, pixel >> 2],
        _ => return,
    };
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [blue, green, red] = change(u32::from_le_bytes(*pixel)).map(|value| value as u8);
        *pixel = [blue, green, red, 255];
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, usize> for Capture {
    fn event(
        capture: &mut Self,
        session: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        &index: &usize,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_session_v1::Event;
        let shot = &mut capture.shots[index];
        match event {
            Event::BufferSize { width, height } if shot.file.is_none() => {
                shot.size = (width as i32, height as i32);
            }
            Event::ShmFormat {
                format: WEnum::Value(format),
            } if shot.file.is_none() => {
                let known = FORMATS.iter().position(|it| *it == format);
                shot.format = [shot.format, known].into_iter().flatten().min();
            }
            Event::Done => {
                if capture.start(index, session, queue).is_err() {
                    capture.problem = Some("its format is not supported");
                }
            }
            Event::Stopped => capture.problem = Some("the monitor is gone"),
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, usize> for Capture {
    fn event(
        capture: &mut Self,
        frame: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        &index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_frame_v1::Event;
        match event {
            Event::Ready => {
                capture.shots[index].is_ready = true;
                frame.destroy();
            }
            Event::Failed { .. } => capture.problem = Some("it was refused"),
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Capture {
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

delegate_noop!(Capture: ignore WlShm);
delegate_noop!(Capture: ignore WlShmPool);
delegate_noop!(Capture: ignore WlBuffer);
delegate_noop!(Capture: ignore ExtImageCaptureSourceV1);
delegate_noop!(Capture: ignore ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(Capture: ignore ExtImageCopyCaptureManagerV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_the_formats() {
        // Red 255, green 128 and blue 1, with 8 or 10 bits for each.
        let small = |first: u32, last: u32| (first << 16) | (128 << 8) | last;
        let large = |first: u32, last: u32| (first << 22) | (128 << 12) | (last << 2);
        for (format, pixel) in [
            (Format::Xrgb8888, small(255, 1)),
            (Format::Xbgr8888, small(1, 255)),
            (Format::Xrgb2101010, large(255, 1)),
            (Format::Xbgr2101010, large(1, 255)),
        ] {
            let mut pixels = pixel.to_le_bytes();
            simplify(&mut pixels, format);
            assert_eq!(pixels[..3], [1, 128, 255], "{format:?}");
        }
    }
}
