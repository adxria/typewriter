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
//!
//! This only works on Windows.

#[cfg(windows)]
mod windows;

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    windows::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This only works on Windows.");
}
