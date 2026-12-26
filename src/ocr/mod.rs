//! Text recognition. Engines sit behind [`Engine`] so they can be swapped.

mod screen_ai;

use anyhow::{Result, ensure};

pub use screen_ai::ScreenAi;

/// A borrowed, tightly packed RGBA image.
#[derive(Clone, Copy)]
pub struct Image<'a> {
    pixels: &'a [u8],
    width: u32,
    height: u32,
}

impl<'a> Image<'a> {
    pub fn from_rgba(pixels: &'a [u8], width: u32, height: u32) -> Result<Self> {
        ensure!(width > 0 && height > 0, "the image is empty");
        ensure!(
            pixels.len() as u64 == u64::from(width) * u64::from(height) * 4,
            "the pixel buffer does not match a {width}x{height} RGBA image"
        );
        Ok(Self {
            pixels,
            width,
            height,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    /// Lines that belong together share a block and a paragraph.
    pub block: i32,
    pub paragraph: i32,
    pub vertical: bool,
    /// From 0 to 1.
    pub confidence: f32,
}

pub trait Engine {
    fn recognize(&mut self, image: Image<'_>) -> Result<Vec<Line>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_images_that_would_read_out_of_bounds() {
        let pixels = [0; 16];
        assert!(Image::from_rgba(&pixels, 2, 2).is_ok());
        assert!(Image::from_rgba(&pixels, 2, 3).is_err());
        assert!(Image::from_rgba(&[], 0, 0).is_err());
        assert!(Image::from_rgba(&pixels, u32::MAX, u32::MAX).is_err());
    }
}
