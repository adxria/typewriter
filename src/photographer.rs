//! Adds pictures to texts on a background thread, so that nothing waits for them.

use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Error, Result};
use image::{DynamicImage, RgbImage, RgbaImage};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

use crate::{
    camera::{Camera, shrink, to_jpeg, window_of},
    history::{History, Line},
    media::Kind,
};

/// Mods send a text just before the game draws it.
const DELAY: Duration = Duration::from_millis(200);

/// After this, the game may already show something else.
const TOO_LATE: Duration = Duration::from_secs(1);

const FRAME_TIMEOUT: Duration = Duration::from_secs(1);

/// The connection to the graphics card needs memory, so it is closed after a
/// while without pictures.
const IDLE_TIME: Duration = Duration::from_secs(60);

const HEIGHT: u32 = 720;

pub enum Subject {
    /// The window of the program with this number, which shows the text soon after
    /// this time.
    Program(u32, Instant),
    /// A part of the screen that was already copied.
    Scene(RgbaImage),
}

pub struct Photographer {
    jobs: Sender<(Line, Subject)>,
}

impl Photographer {
    /// `complain` is called from the background thread, but not again before
    /// another picture has worked.
    pub fn start(history: Arc<History>, complain: impl Fn(Error) + Send + 'static) -> Self {
        let (jobs, queue) = mpsc::channel();
        thread::spawn(move || {
            // Pictures also work with the normal priority.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
            work(&queue, &history, complain);
        });
        Self { jobs }
    }

    pub fn take(&self, line: Line, subject: Subject) {
        // This only fails if the thread has crashed.
        let _ = self.jobs.send((line, subject));
    }
}

fn work(queue: &Receiver<(Line, Subject)>, history: &History, complain: impl Fn(Error)) {
    let mut camera = None;
    let mut has_failed = false;
    loop {
        let (line, subject) = match queue.recv_timeout(IDLE_TIME) {
            Ok(job) => job,
            Err(RecvTimeoutError::Timeout) => {
                camera = None;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let picture = match subject {
            Subject::Scene(scene) => Ok(DynamicImage::ImageRgba8(scene).into_rgb8()),
            Subject::Program(process, time) => {
                let due = time + DELAY;
                thread::sleep(due.saturating_duration_since(Instant::now()));
                if due.elapsed() > TOO_LATE {
                    continue;
                }
                photograph(&mut camera, process)
            }
        };
        let result = picture
            .and_then(|picture| to_jpeg(&shrink(picture, HEIGHT)))
            .and_then(|jpeg| history.add_file(Kind::Picture, &line, &jpeg));
        if let Err(error) = result {
            // The graphics card may have been reset.
            camera = None;
            if !has_failed {
                complain(error);
            }
            has_failed = true;
        } else {
            has_failed = false;
        }
    }
}

fn photograph(camera: &mut Option<Camera>, process: u32) -> Result<RgbImage> {
    let window = window_of(process).context("the game has no window")?;
    let camera = match camera {
        Some(camera) => camera,
        None => camera.insert(Camera::new()?),
    };
    let recording = camera.record(window)?;
    let frame = recording
        .next(FRAME_TIMEOUT)?
        .context("the window of the game shows nothing")?;
    camera.develop(&frame)
}
