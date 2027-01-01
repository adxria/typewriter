//! Makes pictures small enough to keep.

use anyhow::Result;
use image::{ExtendedColorType, RgbImage, codecs::jpeg::JpegEncoder, imageops};

const JPEG_QUALITY: u8 = 80;

/// Makes a picture at most `height` high.
pub fn shrink(picture: RgbImage, height: u32) -> RgbImage {
    if picture.height() <= height {
        return picture;
    }
    let width = (picture.width() * height / picture.height()).max(1);
    imageops::thumbnail(&picture, width, height)
}

pub fn to_jpeg(picture: &RgbImage) -> Result<Vec<u8>> {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY).encode(
        picture,
        picture.width(),
        picture.height(),
        ExtendedColorType::Rgb8,
    )?;
    Ok(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_only_large_pictures() {
        let size = |width, height| shrink(RgbImage::new(width, height), 720).dimensions();
        assert_eq!(size(1920, 1080), (1280, 720));
        assert_eq!(size(3440, 1440), (1720, 720));
        assert_eq!(size(800, 600), (800, 600));
    }

    #[test]
    fn makes_jpeg_files() {
        let jpeg = to_jpeg(&RgbImage::new(16, 9)).unwrap();
        assert!(jpeg.starts_with(&[0xff, 0xd8]));
    }
}
