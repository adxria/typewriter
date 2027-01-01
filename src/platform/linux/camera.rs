//! Pictures of a single window, even if other windows are in front of it.
//!
//! This uses X11, which games with Proton also use on a Wayland desktop. It needs no
//! permission and works the same on every desktop.

use anyhow::{Context, Result, ensure};
use image::RgbImage;
use x11rb::{
    connection::Connection,
    protocol::{
        composite::{ConnectionExt as _, Redirect},
        xproto::{Atom, AtomEnum, ConnectionExt as _, ImageFormat, ImageOrder, MapState, Window},
    },
    rust_connection::RustConnection,
};

/// The first version that can give a name to the content of a window.
const COMPOSITE_VERSION: (u32, u32) = (0, 2);

/// Some desktops put a frame around the windows of programs, and KDE puts two.
const DEPTH: usize = 3;

/// The connection to the X server.
pub struct Camera {
    connection: RustConnection,
    root: Window,
    /// The property with the number of the program that owns a window.
    process: Atom,
}

struct Found {
    window: Window,
    width: u16,
    height: u16,
}

impl Camera {
    pub fn new() -> Result<Self> {
        let (connection, screen) = x11rb::connect(None)
            .context("could not connect to X11, which is needed for pictures of games")?;
        let (major, minor) = COMPOSITE_VERSION;
        let version = connection
            .composite_query_version(major, minor)?
            .reply()
            .context("this X server cannot copy windows")?;
        ensure!(
            (version.major_version, version.minor_version) >= COMPOSITE_VERSION,
            "this X server is too old to copy windows"
        );
        let process = connection.intern_atom(false, b"_NET_WM_PID")?.reply()?.atom;
        let root = connection.setup().roots[screen].root;
        Ok(Self {
            connection,
            root,
            process,
        })
    }

    /// Takes a picture of the largest window of the program with this number.
    pub fn photograph(&self, process: u32) -> Result<RgbImage> {
        let mut best = None;
        self.search(self.root, process, DEPTH, &mut best)?;
        let found = best.context(
            "the game has no X11 window. Games that use Wayland directly do not work yet",
        )?;
        // The content of a window is only complete while this is on.
        self.connection
            .composite_redirect_window(found.window, Redirect::AUTOMATIC)?
            .check()?;
        let picture = self.copy(&found);
        let _ = self
            .connection
            .composite_unredirect_window(found.window, Redirect::AUTOMATIC)?
            .check();
        picture
    }

    fn search(
        &self,
        parent: Window,
        process: u32,
        depth: usize,
        best: &mut Option<Found>,
    ) -> Result<()> {
        for window in self.connection.query_tree(parent)?.reply()?.children {
            // Any window can disappear at any time.
            if let Ok(Some(found)) = self.look_at(window, process)
                && best.as_ref().is_none_or(|best| found.area() > best.area())
            {
                *best = Some(found);
            }
            if depth > 1 {
                let _ = self.search(window, process, depth - 1, best);
            }
        }
        Ok(())
    }

    /// Returns nothing if the window belongs to another program or is not visible.
    fn look_at(&self, window: Window, process: u32) -> Result<Option<Found>> {
        let owner = self
            .connection
            .get_property(false, window, self.process, AtomEnum::CARDINAL, 0, 1)?
            .reply()?;
        if owner.value32().and_then(|mut value| value.next()) != Some(process) {
            return Ok(None);
        }
        let state = self.connection.get_window_attributes(window)?.reply()?;
        let size = self.connection.get_geometry(window)?.reply()?;
        Ok((state.map_state == MapState::VIEWABLE).then_some(Found {
            window,
            width: size.width,
            height: size.height,
        }))
    }

    fn copy(&self, found: &Found) -> Result<RgbImage> {
        let &Found {
            window,
            width,
            height,
        } = found;
        let content = self.connection.generate_id()?;
        self.connection
            .composite_name_window_pixmap(window, content)?
            .check()?;
        let image = self
            .connection
            .get_image(ImageFormat::Z_PIXMAP, content, 0, 0, width, height, !0)?
            .reply();
        self.connection.free_pixmap(content)?;
        let image = image.context("could not copy the picture")?;

        let setup = self.connection.setup();
        let format = setup
            .pixmap_formats
            .iter()
            .find(|format| format.depth == image.depth);
        ensure!(
            matches!(image.depth, 24 | 32)
                && format.is_some_and(|format| format.bits_per_pixel == 32)
                && setup.image_byte_order == ImageOrder::LSB_FIRST,
            "the window has colors that are not supported"
        );
        to_picture(width.into(), height.into(), &image.data)
    }
}

impl Found {
    fn area(&self) -> u32 {
        u32::from(self.width) * u32::from(self.height)
    }
}

fn to_picture(width: u32, height: u32, pixels: &[u8]) -> Result<RgbImage> {
    let pixels = pixels.as_chunks().0;
    let colors = pixels
        .iter()
        .flat_map(|&[blue, green, red, _]| [red, green, blue])
        .collect();
    RgbImage::from_raw(width, height, colors).context("the picture is not complete")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_colors_in_order() {
        let picture = to_picture(2, 1, &[1, 2, 3, 0, 4, 5, 6, 0]).unwrap();
        assert_eq!(picture.into_raw(), [3, 2, 1, 6, 5, 4]);
        assert!(to_picture(2, 2, &[0; 8]).is_err());
    }
}
