//! Pictures of a monitor.

use image::RgbaImage;

/// A rectangle in pixels. The right and bottom edges are not part of it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Area {
    pub fn between(a: Point, b: Point) -> Self {
        Self {
            left: a.x.min(b.x),
            top: a.y.min(b.y),
            right: a.x.max(b.x),
            bottom: a.y.max(b.y),
        }
    }

    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Each pixel has four bytes: blue, green, red and one without a meaning.
pub struct Canvas {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

impl Canvas {
    pub fn dimmed(&self) -> Self {
        Self {
            pixels: self.pixels.iter().map(|value| value / 2).collect(),
            ..*self
        }
    }

    pub fn whole(&self) -> Area {
        Area {
            left: 0,
            top: 0,
            right: self.width,
            bottom: self.height,
        }
    }

    pub fn crop(&self, area: Area) -> RgbaImage {
        let left = area.left.clamp(0, self.width);
        let top = area.top.clamp(0, self.height);
        let width = area.right.clamp(left, self.width) - left;
        let height = area.bottom.clamp(top, self.height) - top;
        RgbaImage::from_fn(width as u32, height as u32, |x, y| {
            let row = (top as usize + y as usize) * self.width as usize;
            let start = (row + left as usize + x as usize) * 4;
            let [blue, green, red] = [0, 1, 2].map(|index| self.pixels[start + index]);
            [red, green, blue, 255].into()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_to_the_monitor() {
        let canvas = Canvas {
            width: 3,
            height: 2,
            pixels: (0..24).collect(),
        };
        let area = Area::between(Point { x: 9, y: 9 }, Point { x: 1, y: 1 });
        let picture = canvas.crop(area);
        assert_eq!(picture.dimensions(), (2, 1));
        assert_eq!(picture.as_raw(), &[18, 17, 16, 255, 22, 21, 20, 255]);
        assert_eq!(canvas.crop(canvas.whole()).dimensions(), (3, 2));
        assert_eq!(canvas.dimmed().pixels[23], 11);
    }
}
