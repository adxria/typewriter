//! Reads images with Screen AI and prints the text and timings.
//!
//! cargo run --release --example ocr -- <screen-ai-folder> <image>...

use std::{env, path::Path, time::Instant};

use anyhow::{Context, Result};
use typewriter::ocr::{self, Language, ScreenAi};

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let folder = args.next().context("pass the Screen AI folder first")?;

    let start = Instant::now();
    let mut engine = ScreenAi::load(Path::new(&folder))?;
    let (major, minor) = engine.version();
    println!(
        "Screen AI {major}.{minor}, loaded in {:.0?}",
        start.elapsed()
    );

    for path in args {
        let picture = image::open(&path)
            .with_context(|| format!("could not open {path}"))?
            .into_rgba8();
        let (width, height) = picture.dimensions();

        let start = Instant::now();
        let text = ocr::read(&mut engine, &picture, Language::Japanese)?;
        println!(
            "\n{path} ({width}x{height}) in {:.0?}\n{text}",
            start.elapsed()
        );
    }
    Ok(())
}
