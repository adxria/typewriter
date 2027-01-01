//! Chrome's on-device "Screen AI" library, loaded at runtime.
//!
//! The interface mirrors Chromium's `services/screen_ai`. The library is not
//! part of this project and is not covered by its licence.

use std::{
    ffi::{CStr, c_char, c_void},
    fs,
    path::{Path, PathBuf},
    ptr, slice,
    sync::OnceLock,
};

use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use libloading::Library;
use prost::Message;

use super::{Bounds, Engine, Line};

const LIBRARY_NAME: &str = if cfg!(windows) {
    "chrome_screen_ai.dll"
} else {
    "libchromescreenai.so"
};

/// The library asks for its model files through plain C callbacks, which
/// cannot carry state, so the folder has to be global.
static MODEL_DIR: OnceLock<PathBuf> = OnceLock::new();

type PerformOcr = unsafe extern "C" fn(*const SkBitmap, *mut u32) -> *mut c_char;
type FreeCharArray = unsafe extern "C" fn(*mut c_char);

pub struct ScreenAi {
    perform_ocr: PerformOcr,
    free_char_array: FreeCharArray,
    version: (u32, u32),
    max_dimension: u32,
}

impl ScreenAi {
    /// Loads the library and its models from `dir`. This is slow, so keep the
    /// engine around. Only one folder can be used per process.
    pub fn load(dir: &Path) -> Result<Self> {
        let dir = std::path::absolute(dir)?;
        ensure!(
            *MODEL_DIR.get_or_init(|| dir.clone()) == dir,
            "Screen AI was already loaded from another folder"
        );

        let path = dir.join(LIBRARY_NAME);
        // The library starts threads of its own, so it must never be unloaded.
        let library: &'static Library = Box::leak(Box::new(
            unsafe { Library::new(&path) }
                .with_context(|| format!("could not load {}", path.display()))?,
        ));

        unsafe {
            let get_version: unsafe extern "C" fn(*mut u32, *mut u32) =
                symbol(library, "GetLibraryVersion")?;
            let set_file_functions: unsafe extern "C" fn(
                extern "C" fn(*const c_char) -> u32,
                extern "C" fn(*const c_char, u32, *mut u8),
            ) = symbol(library, "SetFileContentFunctions")?;
            let init: unsafe extern "C" fn() -> bool = symbol(library, "InitOCRUsingCallback")?;
            let set_light_mode: unsafe extern "C" fn(bool) = symbol(library, "SetOCRLightMode")?;
            let get_max_dimension: unsafe extern "C" fn() -> u32 =
                symbol(library, "GetMaxImageDimension")?;

            let mut version = (0, 0);
            get_version(&mut version.0, &mut version.1);
            set_file_functions(file_size, read_file);
            ensure!(init(), "Screen AI failed to start");
            set_light_mode(false);

            Ok(Self {
                perform_ocr: symbol(library, "PerformOCR")?,
                free_char_array: symbol(library, "FreeLibraryAllocatedCharArray")?,
                version,
                max_dimension: get_max_dimension(),
            })
        }
    }

    pub fn version(&self) -> (u32, u32) {
        self.version
    }
}

impl Engine for ScreenAi {
    fn max_dimension(&self) -> u32 {
        self.max_dimension
    }

    fn recognize(&mut self, image: &RgbaImage) -> Result<Vec<Line>> {
        let bitmap = SkBitmap::borrowing(image)?;
        let mut length = 0;
        let bytes = unsafe {
            let data = (self.perform_ocr)(&bitmap, &mut length);
            ensure!(!data.is_null(), "Screen AI could not read the image");
            let bytes = slice::from_raw_parts(data.cast::<u8>(), length as usize).to_vec();
            (self.free_char_array)(data);
            bytes
        };
        let annotation = VisualAnnotation::decode(bytes.as_slice())
            .context("Screen AI returned an unknown format")?;
        Ok(annotation.lines.into_iter().map(Line::from).collect())
    }
}

/// # Safety
/// `T` must be the function pointer type of the exported function.
unsafe fn symbol<T: Copy>(library: &'static Library, name: &str) -> Result<T> {
    let symbol = unsafe { library.get::<T>(name.as_bytes()) }
        .with_context(|| format!("Screen AI has no function named {name}"))?;
    Ok(*symbol)
}

fn model_path(relative: *const c_char) -> Option<PathBuf> {
    let relative = unsafe { CStr::from_ptr(relative) }.to_str().ok()?;
    Some(MODEL_DIR.get()?.join(relative))
}

extern "C" fn file_size(relative: *const c_char) -> u32 {
    model_path(relative)
        .and_then(|path| fs::metadata(path).ok())
        .and_then(|metadata| metadata.len().try_into().ok())
        .unwrap_or(0)
}

extern "C" fn read_file(relative: *const c_char, size: u32, buffer: *mut u8) {
    let Some(content) = model_path(relative).and_then(|path| fs::read(path).ok()) else {
        return;
    };
    let length = content.len().min(size as usize);
    unsafe { ptr::copy_nonoverlapping(content.as_ptr(), buffer, length) };
}

/// Skia's in-memory bitmap layout, which the library takes by reference.
#[repr(C)]
struct SkBitmap {
    pixel_ref: *const c_void,
    pixels: *const u8,
    row_bytes: usize,
    color_space: *const c_void,
    color_type: i32,
    alpha_type: i32,
    width: i32,
    height: i32,
    mips: *const c_void,
}

impl SkBitmap {
    const RGBA_8888: i32 = 4;
    const OPAQUE: i32 = 1;

    /// The result points into `image` and must not outlive it.
    fn borrowing(image: &RgbaImage) -> Result<Self> {
        Ok(Self {
            pixel_ref: ptr::null(),
            pixels: image.as_raw().as_ptr(),
            row_bytes: image.width() as usize * 4,
            color_space: ptr::null(),
            color_type: Self::RGBA_8888,
            alpha_type: Self::OPAQUE,
            width: image.width().try_into()?,
            height: image.height().try_into()?,
            mips: ptr::null(),
        })
    }
}

/// The parts of Chromium's `chrome_screen_ai.proto` that are used here.
#[derive(Message)]
struct VisualAnnotation {
    #[prost(message, repeated, tag = "2")]
    lines: Vec<LineBox>,
}

#[derive(Message)]
struct LineBox {
    #[prost(message, optional, tag = "2")]
    bounding_box: Option<Rect>,
    #[prost(string, tag = "3")]
    text: String,
    #[prost(int32, tag = "7")]
    direction: i32,
}

#[derive(Message)]
struct Rect {
    #[prost(int32, tag = "1")]
    x: i32,
    #[prost(int32, tag = "2")]
    y: i32,
    #[prost(int32, tag = "3")]
    width: i32,
    #[prost(int32, tag = "4")]
    height: i32,
}

const DIRECTION_TOP_TO_BOTTOM: i32 = 3;

impl From<LineBox> for Line {
    fn from(line: LineBox) -> Self {
        let bounds = line.bounding_box.unwrap_or_default();
        Self {
            text: line.text,
            bounds: Bounds {
                x: bounds.x,
                y: bounds.y,
                width: bounds.width,
                height: bounds.height,
            },
            vertical: line.direction == DIRECTION_TOP_TO_BOTTOM,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_lines_and_skips_unknown_fields() {
        // lines { bounding_box { x: 1 } utf8_string: "鍵" block_id: 2 direction: 3 paragraph_id: 1 }
        let bytes = [
            0x12, 0x0f, 0x12, 0x02, 0x08, 0x01, 0x1a, 0x03, 0xe9, 0x8d, 0xb5, 0x28, 0x02, 0x38,
            0x03, 0x58, 0x01,
        ];
        let annotation = VisualAnnotation::decode(bytes.as_slice()).unwrap();
        let lines: Vec<Line> = annotation.lines.into_iter().map(Line::from).collect();
        assert_eq!(
            lines,
            [Line {
                text: "鍵".into(),
                bounds: Bounds {
                    x: 1,
                    y: 0,
                    width: 0,
                    height: 0,
                },
                vertical: true,
            }]
        );
    }
}
