//! The frozen screen on which the user drags a box.

use std::cell::Cell;

use anyhow::Result;
use image::RgbaImage;
use typewriter::shortcut::UNASSIGNED_KEY;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, ClientToScreen, EndPaint, FrameRect, GetStockObject, HBRUSH, IntersectRect,
            InvalidateRect, PAINTSTRUCT, UnionRect, UpdateWindow, WHITE_BRUSH,
        },
        System::{LibraryLoader::GetModuleHandleW, SystemServices::MK_CONTROL},
        UI::{
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
                ReleaseCapture, SendInput, SetCapture, VIRTUAL_KEY, VK_ESCAPE,
            },
            WindowsAndMessaging::{
                ClipCursor, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                FindWindowW, GWLP_USERDATA, GetClientRect, GetForegroundWindow, GetMessageW,
                GetWindowLongPtrW, IDC_CROSS, LoadCursorW, MSG, PostMessageW, PostQuitMessage,
                RegisterClassW, SW_SHOW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
                TranslateMessage, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN,
                WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP,
                WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::{PCWSTR, w},
};

use crate::canvas::{Canvas, Desktop};

const CLASS_NAME: PCWSTR = w!("typewriter-overlay");

/// Smaller boxes are treated as an accidental click.
const MIN_SIZE: i32 = 5;

struct State {
    bright: Canvas,
    dimmed: Canvas,
    /// Frames are put together here first so that they never flicker.
    frame: Canvas,
    /// The corner where the drag began, while the button is down.
    start: Cell<Option<POINT>>,
    pointer: Cell<POINT>,
    right_button: Cell<bool>,
    selection: Cell<RECT>,
    outcome: Cell<Option<Outcome>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    Selected,
    Cancelled,
    /// The user switched to another window, which should stay in front.
    LostFocus,
}

pub fn register() {
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        RegisterClassW(&class);
    }
}

/// What the user has selected.
pub struct Grab {
    pub picture: RgbaImage,
    /// The whole game around it.
    pub scene: Option<RgbaImage>,
}

/// Freezes the screen and waits until the user has dragged a box or cancelled.
/// The window that was in front gets the focus back.
pub fn select(with_scene: bool) -> Result<Option<Grab>> {
    let desktop = Desktop::current();
    let bright = Canvas::capture(desktop)?;
    let state = Box::new(State {
        dimmed: bright.dimmed()?,
        frame: Canvas::new(desktop.width, desktop.height)?,
        bright,
        start: Cell::new(None),
        pointer: Cell::new(POINT::default()),
        right_button: Cell::new(false),
        selection: Cell::new(RECT::default()),
        outcome: Cell::new(None),
    });

    unsafe {
        let previous = GetForegroundWindow();
        let game = area_of(previous, desktop);
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS_NAME,
            w!("typewriter"),
            WS_POPUP,
            desktop.x,
            desktop.y,
            desktop.width,
            desktop.height,
            None,
            None,
            None,
            None,
        )?;
        SetWindowLongPtrW(window, GWLP_USERDATA, &raw const *state as isize);
        let _ = ShowWindow(window, SW_SHOW);
        take_focus(window);
        let _ = UpdateWindow(window);
        // Games often lock the pointer to their own window.
        let _ = ClipCursor(None);

        let mut message = MSG::default();
        while state.outcome.get().is_none() {
            if !GetMessageW(&mut message, None, 0, 0).as_bool() {
                // Quitting: pass it on to the main message loop.
                PostQuitMessage(message.wParam.0 as i32);
                state.outcome.set(Some(Outcome::LostFocus));
                break;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }

        let outcome = state.outcome.get();
        if outcome != Some(Outcome::LostFocus) {
            let _ = SetForegroundWindow(previous);
        }
        SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        let _ = DestroyWindow(window);
        Ok((outcome == Some(Outcome::Selected)).then(|| {
            let selection = state.selection.get();
            let scene = if contains(game, selection) {
                game
            } else {
                selection
            };
            Grab {
                picture: state.bright.crop(selection),
                scene: with_scene.then(|| state.bright.crop(scene)),
            }
        }))
    }
}

/// Where the content of a window is on the frozen screen.
unsafe fn area_of(window: HWND, desktop: Desktop) -> RECT {
    unsafe {
        let mut area = RECT::default();
        let mut corner = POINT::default();
        // Without a window, the area stays empty.
        let _ = GetClientRect(window, &mut area);
        let _ = ClientToScreen(window, &mut corner);
        let (x, y) = (corner.x - desktop.x, corner.y - desktop.y);
        RECT {
            left: area.left + x,
            top: area.top + y,
            right: area.right + x,
            bottom: area.bottom + y,
        }
    }
}

fn contains(outer: RECT, inner: RECT) -> bool {
    outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

/// Windows only lets a program come to the front right after it has received
/// input. A shortcut that a hook has caught does not count, but input that the
/// program sends itself does.
unsafe fn take_focus(window: HWND) {
    unsafe {
        let _ = SetForegroundWindow(window);
        if GetForegroundWindow() == window {
            return;
        }
        send_unassigned_key();
        let _ = SetForegroundWindow(window);
    }
}

/// Counts as input, but does nothing in any program.
pub fn send_unassigned_key() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(UNASSIGNED_KEY),
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let keys = [key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)];
    unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
}

/// Cancels the selection if one is going on.
pub fn cancel() -> bool {
    unsafe {
        FindWindowW(CLASS_NAME, None)
            .is_ok_and(|window| PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok())
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const State;
        // Some calls below send another message to this window before they
        // return, so `state` must stay shared.
        let Some(state) = state.as_ref() else {
            return DefWindowProcW(window, message, wparam, lparam);
        };
        match message {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(window, &mut paint);
                state.draw(paint.rcPaint);
                state.frame.copy_to(dc, paint.rcPaint);
                let _ = EndPaint(window, &paint);
            }
            WM_LBUTTONDOWN => {
                state.start.set(Some(point(lparam)));
                state.pointer.set(point(lparam));
                SetCapture(window);
            }
            WM_MOUSEMOVE => {
                if let Some(mut start) = state.start.get() {
                    let pointer = point(lparam);
                    let before = state.pointer.replace(pointer);
                    // With Ctrl, the first corner follows and the box moves.
                    if wparam.0 as u32 & MK_CONTROL.0 != 0 {
                        start.x += pointer.x - before.x;
                        start.y += pointer.y - before.y;
                        state.start.set(Some(start));
                    }
                    let new = between(start, pointer);
                    let old = state.selection.replace(new);
                    let mut changed = RECT::default();
                    let _ = UnionRect(&mut changed, &old, &new);
                    let _ = InvalidateRect(Some(window), Some(&changed), false);
                }
            }
            WM_LBUTTONUP => {
                if let Some(start) = state.start.take() {
                    let area = between(start, point(lparam));
                    if area.right - area.left >= MIN_SIZE && area.bottom - area.top >= MIN_SIZE {
                        state.selection.set(area);
                        state.finish(Outcome::Selected);
                    } else {
                        state.selection.set(RECT::default());
                        let _ = InvalidateRect(Some(window), None, false);
                    }
                    let _ = ReleaseCapture();
                }
            }
            WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => {
                state.finish(Outcome::Cancelled);
            }
            WM_CLOSE => state.finish(Outcome::Cancelled),
            // Closing on the press would send the release to the window below.
            // A release alone means that the button was already down in the game.
            WM_RBUTTONDOWN => state.right_button.set(true),
            WM_RBUTTONUP => {
                if state.right_button.get() {
                    state.finish(Outcome::Cancelled);
                }
            }
            WM_ACTIVATE if wparam.0 as u32 & 0xffff == WA_INACTIVE => {
                state.finish(Outcome::LostFocus);
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

impl State {
    /// The first outcome counts: closing the window also takes its focus away.
    fn finish(&self, outcome: Outcome) {
        if self.outcome.get().is_none() {
            self.outcome.set(Some(outcome));
        }
    }

    fn draw(&self, area: RECT) {
        self.dimmed.copy_to(self.frame.dc(), area);
        let selection = self.selection.get();
        unsafe {
            let mut visible = RECT::default();
            if IntersectRect(&mut visible, &area, &selection).as_bool() {
                self.bright.copy_to(self.frame.dc(), visible);
                FrameRect(
                    self.frame.dc(),
                    &selection,
                    HBRUSH(GetStockObject(WHITE_BRUSH).0),
                );
            }
        }
    }
}

fn point(lparam: LPARAM) -> POINT {
    // Each half is a signed 16-bit number.
    POINT {
        x: i32::from(lparam.0 as i16),
        y: i32::from((lparam.0 >> 16) as i16),
    }
}

fn between(a: POINT, b: POINT) -> RECT {
    RECT {
        left: a.x.min(b.x),
        top: a.y.min(b.y),
        right: a.x.max(b.x),
        bottom: a.y.max(b.y),
    }
}
