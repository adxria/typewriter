//! Covers all monitors, above everything else, and gets all keys and mouse buttons.

use std::iter;

use anyhow::{Context, Result};
use wayland_backend::client::WeakBackend;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_callback::{self, WlCallback},
        wl_compositor::WlCompositor,
        wl_keyboard::{self, KeyState, WlKeyboard},
        wl_output::WlOutput,
        wl_pointer::{self, ButtonState, WlPointer},
        wl_region::WlRegion,
        wl_registry::{self, WlRegistry},
        wl_seat::{self, Capability, WlSeat},
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_subcompositor::WlSubcompositor,
        wl_subsurface::WlSubsurface,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::{
    cursor_shape::v1::client::{
        wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    keyboard_shortcuts_inhibit::zv1::client::{
        zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
        zwp_keyboard_shortcuts_inhibitor_v1::ZwpKeyboardShortcutsInhibitorV1,
    },
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

use super::{
    canvas::{Area, Canvas, Point},
    keyboard::{Keyboard, Modifiers},
    keys::Trigger,
    screen, wayland,
};

const WHITE: [u8; 4] = [255; 4];
const INVISIBLE: [u8; 4] = [0; 4];

/// What the user does while the monitors are covered.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Pressed {
        /// The same number comes with the release.
        code: u32,
        /// What the key or button means. Each layout of the keyboard can have another
        /// meaning for a key.
        meanings: Vec<Trigger>,
        held: Modifiers,
    },
    Released {
        code: u32,
    },
    /// The position is in pixels of the picture of a monitor.
    Moved {
        monitor: usize,
        to: Point,
        held: Modifiers,
    },
}

pub enum Reaction {
    Nothing,
    /// Shows this part of a monitor bright, with a frame around it.
    Highlight(Option<(usize, Area)>),
    /// Uncovers the monitors.
    Finish,
}

type React = Box<dyn FnMut(Input) -> Reaction>;

pub struct Cover {
    connection: Connection,
    globals: GlobalList,
    events: EventQueue<State>,
    monitors: Vec<WlOutput>,
}

/// Uncovers the monitors from any thread.
pub struct Stopper {
    /// Does not keep the connection alive when the cover is gone.
    connection: WeakBackend,
    queue: QueueHandle<State>,
}

/// Marks an answer of the compositor that stops everything.
struct Stop;

struct State {
    react: React,
    panes: Vec<Pane>,
    highlight: Option<(usize, Area)>,
    /// The monitor below the pointer.
    monitor: usize,
    keyboard: Keyboard,
    cursor: Option<WpCursorShapeDeviceV1>,
    cursors: Option<WpCursorShapeManagerV1>,
    is_finished: bool,
}

/// What covers one monitor.
struct Pane {
    layer: ZwlrLayerSurfaceV1,
    surface: WlSurface,
    view: WpViewport,
    buffer: WlBuffer,
    /// In the units of the compositor, which depend on the scale of the monitor. Zero
    /// until the compositor has chosen it.
    size: (i32, i32),
    /// The size of the picture in pixels.
    pixels: (i32, i32),
    frame: Part,
    bright: Part,
}

/// Something that is shown above a part of a pane. The compositor cuts it out of a
/// picture that it has already, so that moving it is fast on any monitor.
struct Part {
    surface: WlSurface,
    place: WlSubsurface,
    view: WpViewport,
    buffer: WlBuffer,
    is_visible: bool,
}

impl Cover {
    pub fn open() -> Result<Self> {
        let connection = wayland::connect()?;
        let (globals, events) = registry_queue_init::<State>(&connection)?;
        let queue = events.handle();
        let outputs = globals.contents().clone_list();
        let monitors = outputs
            .iter()
            .filter(|global| global.interface == WlOutput::interface().name)
            .map(|global| globals.registry().bind(global.name, 1, &queue, ()))
            .collect();
        Ok(Self {
            connection,
            globals,
            events,
            monitors,
        })
    }

    pub fn stopper(&self) -> Stopper {
        Stopper {
            connection: self.connection.backend().downgrade(),
            queue: self.events.handle(),
        }
    }

    /// Returns what is on each monitor.
    pub fn capture(&self) -> Result<Vec<Canvas>> {
        screen::capture(&self.connection, &self.monitors)
    }

    /// Shows the pictures, one for each monitor, until the user has finished.
    pub fn freeze(
        self,
        pictures: &[Canvas],
        react: impl FnMut(Input) -> Reaction + 'static,
    ) -> Result<()> {
        let queue = self.events.handle();
        let shm: WlShm = self.globals.bind(&queue, 1..=1, ())?;
        let share = |canvas: &Canvas| -> Result<WlBuffer> {
            let file = wayland::memory(&canvas.pixels)?;
            let size = (canvas.width, canvas.height);
            Ok(wayland::share(&file, size, Format::Xrgb8888, &shm, &queue))
        };
        let looks = pictures
            .iter()
            .map(|picture| {
                Ok(Look {
                    size: (picture.width, picture.height),
                    resting: share(&picture.dimmed())?,
                    bright: share(picture)?,
                })
            })
            .collect::<Result<_>>()?;
        self.run(&shm, looks, false, react)
    }

    /// Only listens. Even shortcuts of the desktop arrive here.
    pub fn listen(self, react: impl FnMut(Input) -> Reaction + 'static) -> Result<()> {
        let queue = self.events.handle();
        let shm: WlShm = self.globals.bind(&queue, 1..=1, ())?;
        let file = wayland::memory(&INVISIBLE)?;
        let pixel = wayland::share(&file, (1, 1), Format::Argb8888, &shm, &queue);
        let looks = iter::repeat_with(|| Look {
            size: (1, 1),
            resting: pixel.clone(),
            bright: pixel.clone(),
        });
        let looks = looks.take(self.monitors.len()).collect();
        self.run(&shm, looks, true, react)
    }

    fn run(
        mut self,
        shm: &WlShm,
        looks: Vec<Look>,
        takes_shortcuts: bool,
        react: impl FnMut(Input) -> Reaction + 'static,
    ) -> Result<()> {
        let queue = self.events.handle();
        let builder = Builder {
            compositor: self.globals.bind(&queue, 4..=6, ())?,
            subcompositor: self.globals.bind(&queue, 1..=1, ())?,
            viewporter: self.globals.bind(&queue, 1..=1, ())?,
            layers: self.globals.bind(&queue, 1..=4, ())?,
            white: {
                let file = wayland::memory(&WHITE)?;
                wayland::share(&file, (1, 1), Format::Xrgb8888, shm, &queue)
            },
            queue: queue.clone(),
        };
        let seat: WlSeat = self.globals.bind(&queue, 1..=7, ())?;
        let mut state = State {
            react: Box::new(react),
            panes: self
                .monitors
                .iter()
                .zip(looks)
                .enumerate()
                .map(|(index, (monitor, look))| builder.pane(index, monitor, look))
                .collect(),
            highlight: None,
            monitor: 0,
            keyboard: Keyboard::default(),
            cursor: None,
            cursors: self.globals.bind(&queue, 1..=1, ()).ok(),
            is_finished: false,
        };
        let inhibitor: Option<ZwpKeyboardShortcutsInhibitManagerV1> =
            self.globals.bind(&queue, 1..=1, ()).ok();
        if let Some(inhibitor) = inhibitor.filter(|_| takes_shortcuts) {
            for pane in &state.panes {
                inhibitor.inhibit_shortcuts(&pane.surface, &seat, &queue, ());
            }
        }

        let mut shown = None;
        while !state.is_finished {
            self.events
                .blocking_dispatch(&mut state)
                .context("the desktop has closed the frozen screen")?;
            if shown != state.highlight {
                shown = state.highlight;
                state.show_highlight();
            }
        }
        for pane in &state.panes {
            pane.layer.destroy();
            pane.surface.destroy();
        }
        // The next picture of the screen must not show this.
        self.events.roundtrip(&mut state)?;
        Ok(())
    }
}

impl Stopper {
    pub fn stop(&self) {
        let Some(connection) = self.connection.upgrade().map(Connection::from_backend) else {
            return;
        };
        connection.display().sync(&self.queue, Stop);
        // This only fails if the cover is about to end.
        let _ = connection.flush();
    }
}

/// What a pane shows.
struct Look {
    size: (i32, i32),
    resting: WlBuffer,
    bright: WlBuffer,
}

struct Builder {
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    viewporter: WpViewporter,
    layers: ZwlrLayerShellV1,
    white: WlBuffer,
    queue: QueueHandle<State>,
}

impl Builder {
    fn pane(&self, index: usize, monitor: &WlOutput, look: Look) -> Pane {
        let surface = self.compositor.create_surface(&self.queue, ());
        let layer = self.layers.get_layer_surface(
            &surface,
            Some(monitor),
            Layer::Overlay,
            "typewriter".to_owned(),
            &self.queue,
            index,
        );
        layer.set_anchor(Anchor::all());
        // Covers panels too.
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        // The compositor answers this with the size.
        surface.commit();
        Pane {
            layer,
            view: self.viewporter.get_viewport(&surface, &self.queue, ()),
            size: (0, 0),
            pixels: look.size,
            buffer: look.resting,
            // The later one is above the other.
            frame: self.part(&surface, self.white.clone()),
            bright: self.part(&surface, look.bright),
            surface,
        }
    }

    fn part(&self, parent: &WlSurface, buffer: WlBuffer) -> Part {
        let surface = self.compositor.create_surface(&self.queue, ());
        // The mouse belongs to the surface below.
        let nothing = self.compositor.create_region(&self.queue, ());
        surface.set_input_region(Some(&nothing));
        nothing.destroy();
        Part {
            place: self
                .subcompositor
                .get_subsurface(&surface, parent, &self.queue, ()),
            view: self.viewporter.get_viewport(&surface, &self.queue, ()),
            surface,
            buffer,
            is_visible: false,
        }
    }
}

impl State {
    fn input(&mut self, input: Input) {
        // Uncovering the monitors also releases the mouse buttons.
        if self.is_finished {
            return;
        }
        match (self.react)(input) {
            Reaction::Nothing => {}
            Reaction::Highlight(area) => self.highlight = area,
            Reaction::Finish => self.is_finished = true,
        }
    }

    fn moved(&mut self, x: f64, y: f64) {
        let monitor = self.monitor;
        if let Some(to) = self.panes.get(monitor).and_then(|it| it.pixel_at(x, y)) {
            let held = self.keyboard.modifiers();
            self.input(Input::Moved { monitor, to, held });
        }
    }

    fn pressed(&mut self, code: u32, meanings: Vec<Trigger>, is_down: bool) {
        let held = self.keyboard.modifiers();
        self.input(if is_down {
            Input::Pressed {
                code,
                meanings,
                held,
            }
        } else {
            Input::Released { code }
        });
    }

    fn show_highlight(&mut self) {
        for (index, pane) in self.panes.iter_mut().enumerate() {
            let area = self
                .highlight
                .filter(|(monitor, _)| *monitor == index)
                .map(|(_, area)| area);
            pane.highlight(area);
        }
    }
}

impl Pane {
    /// How many pixels of the picture one unit of the compositor has.
    fn scale(&self) -> (f64, f64) {
        (
            f64::from(self.pixels.0) / f64::from(self.size.0),
            f64::from(self.pixels.1) / f64::from(self.size.1),
        )
    }

    /// While a button is down, the pointer can also be outside of the monitor.
    fn pixel_at(&self, x: f64, y: f64) -> Option<Point> {
        if self.size.0 == 0 || self.size.1 == 0 {
            return None;
        }
        let (across, down) = self.scale();
        Some(Point {
            x: ((x * across).round() as i32).clamp(0, self.pixels.0),
            y: ((y * down).round() as i32).clamp(0, self.pixels.1),
        })
    }

    fn resize(&mut self, width: i32, height: i32) {
        if width <= 0 || height <= 0 {
            return;
        }
        self.size = (width, height);
        self.view.set_destination(width, height);
        self.surface.attach(Some(&self.buffer), 0, 0);
        self.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        self.surface.commit();
    }

    fn highlight(&mut self, area: Option<Area>) {
        let scale = self.scale();
        let units = |pixel: i32, scale: f64| (f64::from(pixel) / scale).round() as i32;
        let area = area.map(|area| Area {
            left: units(area.left, scale.0),
            top: units(area.top, scale.1),
            right: units(area.right, scale.0),
            bottom: units(area.bottom, scale.1),
        });
        let inside = area.map(|area| Area {
            left: area.left + 1,
            top: area.top + 1,
            right: area.right - 1,
            bottom: area.bottom - 1,
        });
        self.frame.show(area, None);
        self.bright.show(inside, Some(scale));
        // The parts only change together with the surface below.
        self.surface.commit();
    }
}

impl Part {
    /// With a scale, this shows what the picture has at the same place. Otherwise, it
    /// shows the whole picture.
    fn show(&mut self, area: Option<Area>, scale: Option<(f64, f64)>) {
        let Some(area) = area.filter(|area| area.width() > 0 && area.height() > 0) else {
            if self.is_visible {
                self.surface.attach(None, 0, 0);
                self.surface.commit();
                self.is_visible = false;
            }
            return;
        };
        self.place.set_position(area.left, area.top);
        self.view.set_destination(area.width(), area.height());
        if let Some((across, down)) = scale {
            let (left, width) = part_of(area.left, area.right, across);
            let (top, height) = part_of(area.top, area.bottom, down);
            self.view.set_source(left, top, width, height);
        }
        // Hyprland ignores a new size that comes without the picture. It does not read the
        // pixels again, because nothing says that they have changed.
        self.surface.attach(Some(&self.buffer), 0, 0);
        self.is_visible = true;
        self.surface.commit();
    }
}

/// Returns the start and the length in pixels. Wayland has 256 steps for each. Rounding
/// them separately could go beyond the edge of the picture, which is a fatal error.
fn part_of(start: i32, end: i32, scale: f64) -> (f64, f64) {
    let step = |unit: i32| (f64::from(unit) * scale * 256.0).floor() / 256.0;
    (step(start), step(end) - step(start))
}

impl Dispatch<ZwlrLayerSurfaceV1, usize> for State {
    fn event(
        state: &mut Self,
        layer: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        &index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                layer.ack_configure(serial);
                if let Some(pane) = state.panes.get_mut(index) {
                    pane.resize(width as i32, height as i32);
                }
            }
            // For example because the monitor is gone.
            zwlr_layer_surface_v1::Event::Closed => state.is_finished = true,
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(has),
        } = event
        {
            if has.contains(Capability::Keyboard) {
                seat.get_keyboard(queue, ());
            }
            if has.contains(Capability::Pointer) {
                let pointer = seat.get_pointer(queue, ());
                let cursors = state.cursors.as_ref();
                state.cursor = cursors.map(|it| it.get_pointer(&pointer, queue, ()));
            }
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap { fd, size, .. } => state.keyboard.set_layouts(fd, size),
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => (state.keyboard).set_modifiers(mods_depressed, mods_latched, mods_locked, group),
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(change @ (KeyState::Pressed | KeyState::Released)),
                ..
            } => {
                let meanings = state.keyboard.meanings(key);
                let meanings = meanings.into_iter().map(Trigger::Key).collect();
                state.pressed(key, meanings, change == KeyState::Pressed);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
            } => {
                if let Some(cursor) = &state.cursor {
                    cursor.set_shape(serial, Shape::Crosshair);
                }
                let monitor = state.panes.iter().position(|it| it.surface == surface);
                if let Some(monitor) = monitor {
                    state.monitor = monitor;
                    state.moved(surface_x, surface_y);
                }
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => state.moved(surface_x, surface_y),
            // The numbers of buttons and keys are different.
            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(change),
                ..
            } => {
                let meanings = vec![Trigger::Button(button)];
                state.pressed(button, meanings, change == ButtonState::Pressed);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlCallback, Stop> for State {
    fn event(
        state: &mut Self,
        _: &WlCallback,
        _: wl_callback::Event,
        _: &Stop,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.is_finished = true;
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore WlCompositor);
delegate_noop!(State: ignore WlOutput);
delegate_noop!(State: ignore WlRegion);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlShmPool);
delegate_noop!(State: ignore WlSubcompositor);
delegate_noop!(State: ignore WlSubsurface);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore WpCursorShapeDeviceV1);
delegate_noop!(State: ignore WpCursorShapeManagerV1);
delegate_noop!(State: ignore WpViewport);
delegate_noop!(State: ignore WpViewporter);
delegate_noop!(State: ignore ZwlrLayerShellV1);
delegate_noop!(State: ignore ZwpKeyboardShortcutsInhibitManagerV1);
delegate_noop!(State: ignore ZwpKeyboardShortcutsInhibitorV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_inside_the_picture() {
        // 1920 pixels with a scale of 1.5 and 1.3333.
        for units in [1280, 1440, 1097] {
            let scale = 1920.0 / f64::from(units);
            for start in 0..units {
                let (left, width) = part_of(start, units, scale);
                assert!(left >= 0.0 && width > 0.0 && left + width <= 1920.0);
            }
        }
    }
}
