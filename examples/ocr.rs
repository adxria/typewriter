//! Reads images with Screen AI and prints the text and timings.
//!
//! cargo run --release --example ocr -- <screen-ai-folder> <image>...

use std::{env, path::Path, time::Instant};

use anyhow::{Context, Result};
use typewriter::ocr::{Engine, Image, ScreenAi};

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let folder = args.next().context("pass the Screen AI folder first")?;

    let start = Instant::now();
    let mut engine = ScreenAi::load(Path::new(&folder))?;
    let (major, minor) = engine.version();
    println!(
        "Screen AI {major}.{minor}, max side {} px, loaded in {:.0?}",
        engine.max_dimension(),
        start.elapsed()
    );

    for path in args {
        let picture = image::open(&path)
            .with_context(|| format!("could not open {path}"))?
            .into_rgba8();
        let (width, height) = picture.dimensions();
        let view = Image::from_rgba(&picture, width, height)?;

        let start = Instant::now();
        let lines = engine.recognize(view)?;
        println!("\n{path} ({width}x{height}) in {:.0?}", start.elapsed());
        for line in lines {
            let direction = if line.vertical { "v" } else { "h" };
            println!(
                "  [{}.{} {direction} {:.2}] {}",
                line.block, line.paragraph, line.confidence, line.text
            );
        }
    }
    Ok(())
}
