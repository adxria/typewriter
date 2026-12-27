//! Measures what taking pictures of a game costs the game.
//!
//! cargo run --release --example pictures -- <window-title> <file-with-frame-times> <folder>
//!
//! A mod inside the game writes the time of every frame to the file, as 64-bit
//! numbers from `QueryPerformanceCounter`. After F8 is pressed in the game, this
//! takes turns between no pictures, a picture every two seconds and pictures
//! without a break. One high tone means that it has started, two that it is done,
//! and a low one that something is wrong. With `trial` as the last argument, it
//! starts at once, takes less time and does not care about what is in front.

use std::{
    env, fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use typewriter::camera::{Camera, shrink, to_jpeg, window_of};
use windows::{
    Win32::{
        Foundation::{FILETIME, HWND},
        System::Threading::{
            GetCurrentProcess, GetCurrentThread, GetProcessTimes, SetThreadPriority,
            THREAD_PRIORITY_BELOW_NORMAL,
        },
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F8},
            WindowsAndMessaging::{FindWindowW, GetForegroundWindow, GetWindowThreadProcessId},
        },
    },
    core::HSTRING,
};

unsafe extern "system" {
    fn QueryPerformanceCounter(count: *mut i64) -> i32;
    fn QueryPerformanceFrequency(frequency: *mut i64) -> i32;
    fn Beep(frequency: u32, milliseconds: u32) -> i32;
}

const HEIGHT: u32 = 720;
const BLOCK: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_secs(2);
/// A stutter later than this has another cause.
const EFFECT_MS: f64 = 1000.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    None,
    Normal,
    Nonstop,
}

/// Each kind comes equally early and late, in case the game gets slower.
const ORDER: [Kind; 12] = {
    use Kind::*;
    [
        None, Normal, Nonstop, Nonstop, Normal, None, Normal, None, Nonstop, Nonstop, None, Normal,
    ]
};

struct Block {
    kind: Kind,
    start: i64,
    end: i64,
    /// When a picture was taken, or could have been.
    moments: Vec<i64>,
}

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let title = args.next().context("pass the title of the window first")?;
    let times = PathBuf::from(args.next().context("pass the file second")?);
    let folder = PathBuf::from(args.next().context("pass a folder third")?);
    let is_trial = args.next().is_some_and(|word| word == "trial");
    fs::create_dir_all(&folder)?;
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) }?;

    if is_trial {
        return measure(&title, &times, &folder, BLOCK / 8, |_| true);
    }
    println!("waiting for F8 in {title:?}");
    loop {
        while unsafe { GetAsyncKeyState(VK_F8.0.into()) } >= 0 {
            thread::sleep(Duration::from_millis(20));
        }
        match measure(&title, &times, &folder, BLOCK, |window| {
            (unsafe { GetForegroundWindow() }) == window
        }) {
            Ok(()) => break,
            Err(error) => {
                println!("{error:#}");
                beep(300, 700);
            }
        }
    }
    beep(900, 150);
    beep(900, 150);
    Ok(())
}

fn measure(
    title: &str,
    times: &Path,
    folder: &Path,
    length: Duration,
    is_in_front: impl Fn(HWND) -> bool,
) -> Result<()> {
    let window = find(title).context("the game is not open")?;
    ensure!(is_in_front(window), "the game is not in front");
    let size = || fs::metadata(times).map_or(0, |file| file.len());
    let before = size();
    thread::sleep(Duration::from_millis(1500));
    ensure!(size() > before, "the mod does not write any frame times");
    beep(900, 150);
    println!("started");
    // The tone may have an effect of its own.
    thread::sleep(Duration::from_secs(1));

    let camera = Camera::new()?;
    let mut blocks = Vec::new();
    let mut pictures = 0;
    let mut cost = 0.0;
    for kind in ORDER {
        let begin = Instant::now();
        let mut block = Block {
            kind,
            start: now(),
            end: 0,
            moments: Vec::new(),
        };
        while begin.elapsed() < length {
            ensure!(
                is_in_front(window),
                "the game was not in front all the time"
            );
            block.moments.push(now());
            let pause = Instant::now();
            if kind != Kind::None {
                let start = processor_time()?;
                take(&camera, window, &folder.join(format!("{kind:?}.jpg")))?;
                cost += processor_time()? - start;
                pictures += 1;
            }
            if kind != Kind::Nonstop {
                thread::sleep(PAUSE.saturating_sub(pause.elapsed()));
            }
        }
        block.end = now();
        blocks.push(block);
    }
    // The mod writes twice a second.
    thread::sleep(Duration::from_secs(1));
    let frames: Vec<i64> = fs::read(times)?
        .as_chunks()
        .0
        .iter()
        .map(|time| i64::from_le_bytes(*time))
        .collect();
    report(&blocks, &frames);
    println!(
        "one picture: {:.0} ms of one processor core",
        cost / f64::from(pictures)
    );
    Ok(())
}

/// Everything that typewriter would do for a picture.
fn take(camera: &Camera, window: HWND, path: &Path) -> Result<()> {
    let recording = camera.record(window)?;
    let frame = recording
        .next(Duration::from_secs(1))?
        .context("there was no frame")?;
    let picture = camera.develop(&frame)?;
    drop(recording);
    fs::write(path, to_jpeg(&shrink(picture, HEIGHT))?)?;
    Ok(())
}

fn report(blocks: &[Block], frames: &[i64]) {
    let mut frequency = 0;
    unsafe { QueryPerformanceFrequency(&mut frequency) };
    let ms = |ticks: i64| ticks as f64 * 1000.0 / frequency as f64;
    // The end of each frame, and how long it took.
    let gaps: Vec<(i64, f64)> = frames
        .windows(2)
        .map(|pair| (pair[1], ms(pair[1] - pair[0])))
        .collect();

    for kind in [Kind::None, Kind::Normal, Kind::Nonstop] {
        let mut all = Vec::new();
        let mut worst = Vec::new();
        let mut count = 0;
        let mut rates = Vec::new();
        for block in blocks.iter().filter(|block| block.kind == kind) {
            let inside: Vec<(i64, f64)> = gaps
                .iter()
                .copied()
                .filter(|(time, _)| (block.start..block.end).contains(time))
                .collect();
            rates.push(inside.len() as f64 * 1000.0 / ms(block.end - block.start));
            all.extend(inside.iter().map(|(_, gap)| *gap));
            count += block.moments.len();
            if kind != Kind::Nonstop {
                worst.extend(block.moments.iter().map(|moment| {
                    inside
                        .iter()
                        .filter(|(time, _)| (0.0..EFFECT_MS).contains(&ms(time - moment)))
                        .map(|(_, gap)| *gap)
                        .fold(0.0, f64::max)
                }));
            }
        }
        let average = all.len() as f64 * 1000.0 / all.iter().sum::<f64>();
        let usual = median(&mut all);
        let slow = all.iter().filter(|gap| **gap > usual * 1.5).count();
        println!(
            "{kind:?}: {count} moments, {} frames, {average:.1} fps, usual frame {usual:.2} ms, \
             slowest 1% from {:.2} ms, slowest {:.2} ms, {slow} frames over 1.5 times the usual",
            all.len(),
            all[all.len() * 99 / 100],
            all[all.len() - 1],
        );
        println!("  fps of each block: {rates:.1?}");
        if !worst.is_empty() {
            println!(
                "  slowest frame after a moment: usually {:.2} ms, at most {:.2} ms",
                median(&mut worst),
                worst[worst.len() - 1]
            );
        }
    }
}

fn find(title: &str) -> Option<HWND> {
    let window = unsafe { FindWindowW(None, &HSTRING::from(title)) }.ok()?;
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    window_of(process)
}

fn now() -> i64 {
    let mut count = 0;
    unsafe { QueryPerformanceCounter(&mut count) };
    count
}

/// How long this program has kept the processor busy, in milliseconds.
fn processor_time() -> Result<f64> {
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    }?;
    let ms = |time: FILETIME| {
        ((u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)) as f64 / 10_000.0
    };
    Ok(ms(kernel) + ms(user))
}

fn beep(frequency: u32, milliseconds: u32) {
    unsafe { Beep(frequency, milliseconds) };
    thread::sleep(Duration::from_millis(80));
}

/// Sorts the numbers.
fn median(numbers: &mut [f64]) -> f64 {
    numbers.sort_by(f64::total_cmp);
    numbers.get(numbers.len() / 2).copied().unwrap_or(0.0)
}
