//! Text recognition. Engines sit behind [`Engine`] so they can be swapped.

mod cleanup;
mod screen_ai;

use anyhow::{Result, ensure};
use image::{
    RgbaImage,
    imageops::{self, FilterType},
};

pub use cleanup::Language;
pub use screen_ai::ScreenAi;

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    pub bounds: Bounds,
    pub vertical: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub trait Engine {
    /// Images with a longer side than this lose detail.
    fn max_dimension(&self) -> u32;

    /// Returns the lines in reading order.
    fn recognize(&mut self, image: &RgbaImage) -> Result<Vec<Line>>;
}

/// Reads the text in a picture, one line of text per line on screen.
pub fn read(engine: &mut dyn Engine, picture: &RgbaImage, language: Language) -> Result<String> {
    let (width, height) = picture.dimensions();
    ensure!(width > 0 && height > 0, "the picture is empty");

    // Similar characters such as プ and ブ are easier to tell apart when the
    // text is larger.
    let lines = if width.max(height) * 2 <= engine.max_dimension() {
        let enlarged = imageops::resize(picture, width * 2, height * 2, FilterType::CatmullRom);
        engine.recognize(&enlarged)?
    } else {
        engine.recognize(picture)?
    };
    Ok(cleanup::to_text(lines, language))
}
