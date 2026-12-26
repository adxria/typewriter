//! Off-screen pictures, including the frozen copy of the screen.

use std::{ptr, slice};

use anyhow::{Result, ensure};
use image::RgbaImage;
use windows::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
        SRCCOPY, SelectObject,
    },
    UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    },
};

/// The rectangle around all monitors, in physical pixels.
#[derive(Clone, Copy)]
pub struct Desktop {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Desktop {
    pub fn current() -> Self {
        unsafe {
            Self {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        }
    }
}

/// A 32-bit bitmap that GDI can draw on and whose pixels are readable.
pub struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u8,
    width: i32,
    height: i32,
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Result<Self> {
        ensure!(width > 0 && height > 0, "the screen has no size");
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative means that the first row is the top one.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            ensure!(!dc.is_invalid(), "could not create a drawing surface");
            let mut pixels = ptr::null_mut();
            let bitmap =
                match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut pixels, None, 0) {
                    Ok(bitmap) => bitmap,
                    Err(error) => {
                        let _ = DeleteDC(dc);
                        return Err(error.into());
                    }
                };
            Ok(Self {
                dc,
                bitmap,
                previous: SelectObject(dc, bitmap.into()),
                pixels: pixels.cast(),
                width,
                height,
            })
        }
    }

    /// Copies what is on screen right now, without the mouse pointer.
    pub fn capture(desktop: Desktop) -> Result<Self> {
        let canvas = Self::new(desktop.width, desktop.height)?;
        unsafe {
            let screen = GetDC(None);
            let copied = BitBlt(
                canvas.dc,
                0,
                0,
                desktop.width,
                desktop.height,
                Some(screen),
                desktop.x,
                desktop.y,
                SRCCOPY,
            );
            ReleaseDC(None, screen);
            copied?;
        }
        Ok(canvas)
    }

    pub fn dimmed(&self) -> Result<Self> {
        let mut canvas = Self::new(self.width, self.height)?;
        for (dim, bright) in canvas.pixels_mut().iter_mut().zip(self.pixels()) {
            *dim = bright / 2;
        }
        Ok(canvas)
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }

    /// Copies `area` to the same place on another surface.
    pub fn copy_to(&self, target: HDC, area: RECT) {
        unsafe {
            let _ = BitBlt(
                target,
                area.left,
                area.top,
                area.right - area.left,
                area.bottom - area.top,
                Some(self.dc),
                area.left,
                area.top,
                SRCCOPY,
            );
        }
    }

    pub fn crop(&self, area: RECT) -> RgbaImage {
        let left = area.left.clamp(0, self.width) as usize;
        let right = area.right.clamp(0, self.width) as usize;
        let top = area.top.clamp(0, self.height) as usize;
        let bottom = area.bottom.clamp(0, self.height) as usize;
        let row = self.width as usize * 4;

        let mut rgba = Vec::with_capacity((right - left) * (bottom - top) * 4);
        for line in self.pixels().chunks_exact(row).take(bottom).skip(top) {
            for &[blue, green, red, _] in line[left * 4..right * 4].as_chunks().0 {
                rgba.extend([red, green, blue, 255]);
            }
        }
        RgbaImage::from_raw((right - left) as u32, (bottom - top) as u32, rgba)
            .expect("the buffer has the size of the area")
    }

    fn byte_count(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }

    fn pixels(&self) -> &[u8] {
        unsafe {
            let _ = GdiFlush();
            slice::from_raw_parts(self.pixels, self.byte_count())
        }
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        unsafe {
            let _ = GdiFlush();
            slice::from_raw_parts_mut(self.pixels, self.byte_count())
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
