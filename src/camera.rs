//! Pictures of a single window, even if other windows are in front of it.
//!
//! Windows puts the windows together on the graphics card and can hand over the
//! latest frame of one of them. The program that owns the window does not notice.

use std::{
    slice,
    sync::mpsc::{Receiver, channel},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use image::{ExtendedColorType, RgbImage, codecs::jpeg::JpegEncoder, imageops};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
            GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HMODULE, HWND, LPARAM},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
                D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice,
                ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dxgi::{DXGI_ERROR_WAS_STILL_DRAWING, IDXGIDevice},
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GW_OWNER, GetClientRect, GetWindow, GetWindowThreadProcessId,
            IsWindowVisible,
        },
    },
    core::{BOOL, Interface, factory},
};

/// Games go first on the graphics card. This is the lowest priority there is.
const LOWEST_PRIORITY: i32 = -7;

/// One frame that is in use, one that is waiting and one to draw on.
const FRAMES: i32 = 3;

/// A busy game can keep the graphics card from copying for a while.
const COPY_TIMEOUT: Duration = Duration::from_secs(3);

const JPEG_QUALITY: u8 = 80;

/// The connection to the graphics card. It belongs to one thread.
pub struct Camera {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    shared: IDirect3DDevice,
}

/// Receives the frames of a window until it is dropped.
pub struct Recording {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    arrived: Receiver<()>,
}

impl Camera {
    pub fn new() -> Result<Self> {
        let mut device = None;
        let mut context = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .context("could not use the graphics card")?;
        let device = device.context("there is no graphics card")?;
        let context = context.context("there is no graphics card")?;
        let dxgi: IDXGIDevice = device.cast()?;
        // Pictures also work without this.
        let _ = unsafe { dxgi.SetGPUThreadPriority(LOWEST_PRIORITY) };
        let shared = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }?.cast()?;
        Ok(Self {
            device,
            context,
            shared,
        })
    }

    pub fn record(&self, window: HWND) -> Result<Recording> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem =
            unsafe { interop.CreateForWindow(window) }.context("could not capture the window")?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &self.shared,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            FRAMES,
            item.Size()?,
        )?;
        let (sender, arrived) = channel();
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            let _ = sender.send(());
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        // Older versions of Windows always draw a yellow border.
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        Ok(Recording {
            pool,
            session,
            arrived,
        })
    }

    /// Copies a frame from the graphics card.
    pub fn develop(&self, frame: &Direct3D11CaptureFrame) -> Result<RgbImage> {
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let texture: ID3D11Texture2D = unsafe { access.GetInterface() }?;
        let mut description = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut description) };
        // The window can be smaller than the frame if its size has changed.
        let content = frame.ContentSize()?;
        let width = description.Width.min(content.Width.max(0) as u32);
        let height = description.Height.min(content.Height.max(0) as u32);
        ensure!(width > 0 && height > 0, "the window has no size");

        description.Usage = D3D11_USAGE_STAGING;
        description.BindFlags = 0;
        description.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        description.MiscFlags = 0;
        let mut copy = None;
        unsafe {
            self.device
                .CreateTexture2D(&description, None, Some(&mut copy))
        }?;
        let copy = copy.context("there is no memory for a picture")?;

        let mut pixels = Vec::with_capacity(width as usize * height as usize * 3);
        unsafe {
            self.context.CopyResource(&copy, &texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            // Without this, the copy may not even start.
            self.context.Flush();
            let end = Instant::now() + COPY_TIMEOUT;
            // Letting the driver wait would keep a processor core busy.
            while let Err(error) = self.context.Map(
                &copy,
                0,
                D3D11_MAP_READ,
                D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                Some(&mut mapped),
            ) {
                if error.code() != DXGI_ERROR_WAS_STILL_DRAWING || Instant::now() > end {
                    return Err(error).context("could not copy the picture");
                }
                thread::sleep(Duration::from_millis(2));
            }
            for row in 0..height as usize {
                let start = mapped
                    .pData
                    .cast::<u8>()
                    .add(row * mapped.RowPitch as usize);
                let row = slice::from_raw_parts(start, width as usize * 4);
                for &[blue, green, red, _] in row.as_chunks().0 {
                    pixels.extend([red, green, blue]);
                }
            }
            self.context.Unmap(&copy, 0);
        }
        Ok(RgbImage::from_raw(width, height, pixels)
            .expect("the buffer has the size of the picture"))
    }
}

impl Recording {
    /// Waits for the next frame. Windows only sends one when the window has
    /// changed, and always one at the start.
    pub fn next(&self, timeout: Duration) -> Result<Option<Direct3D11CaptureFrame>> {
        let end = Instant::now() + timeout;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if self.arrived.recv_timeout(left).is_err() {
                return Ok(None);
            }
            // The frame may already have been taken.
            if let Ok(frame) = self.pool.TryGetNextFrame() {
                return Ok(Some(frame));
            }
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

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

/// The largest visible window of a program.
pub fn window_of(process: u32) -> Option<HWND> {
    struct Search {
        process: u32,
        best: Option<(HWND, i64)>,
    }

    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        unsafe {
            let search = &mut *(search.0 as *mut Search);
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            let has_owner = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
            if process == search.process && !has_owner && IsWindowVisible(window).as_bool() {
                let mut area = Default::default();
                let _ = GetClientRect(window, &mut area);
                let size = i64::from(area.right) * i64::from(area.bottom);
                if size > search.best.map_or(0, |(_, size)| size) {
                    search.best = Some((window, size));
                }
            }
        }
        true.into()
    }

    let mut search = Search {
        process,
        best: None,
    };
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&raw mut search as isize)) };
    search.best.map(|(window, _)| window)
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
