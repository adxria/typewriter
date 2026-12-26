//! The frozen screen on which the user drags a box.

use std::cell::Cell;

use anyhow::Result;
use image::RgbaImage;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, EndPaint, FrameRect, GetStockObject, HBRUSH, IntersectRect, InvalidateRect,
            PAINTSTRUCT, UnionRect, UpdateWindow, WHITE_BRUSH,
        },
        System::{LibraryLoader::GetModuleHandleW, SystemServices::MK_CONTROL},
        UI::{
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
                ReleaseCapture, SendInput, SetCapture, VIRTUAL_KEY, VK_ESCAPE,
            },
            WindowsAndMessaging::{
                ClipCursor, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                FindWindowW, GA_ROOT, GWLP_USERDATA, GetAncestor, GetForegroundWindow, GetMessageW,
                GetWindowLongPtrW, GetWindowTextW, IDC_CROSS, LoadCursorW, MSG, PostMessageW,
                PostQuitMessage, RegisterClassW, SW_SHOW, SetForegroundWindow, SetWindowLongPtrW,
                ShowWindow, TranslateMessage, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_ERASEBKGND,
                WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN,
                WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
                WindowFromPoint,
            },
        },
    },
    core::{PCWSTR, w},
};

use crate::canvas::{Canvas, Desktop};

const CLASS_NAME: PCWSTR = w!("typewriter-overlay");

/// No keyboard has this key, so pressing it has no effect in any program.
const UNASSIGNED_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xe8);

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

pub struct Selection {
    pub picture: RgbaImage,
    /// The title of the window under the box, if it has one.
    pub game: Option<String>,
}

/// Freezes the screen and waits until the user has dragged a box or cancelled.
/// The window that was in front gets the focus back.
pub fn select() -> Result<Option<Selection>> {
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
            let area = state.selection.get();
            Selection {
                picture: state.bright.crop(area),
                game: title_at(POINT {
                    x: desktop.x + (area.left + area.right) / 2,
                    y: desktop.y + (area.top + area.bottom) / 2,
                }),
            }
        }))
    }
}

/// The title of the window at this place on the screen.
unsafe fn title_at(place: POINT) -> Option<String> {
    unsafe {
        let window = GetAncestor(WindowFromPoint(place), GA_ROOT);
        let mut title = [0; 256];
        let length = GetWindowTextW(window, &mut title) as usize;
        (length > 0).then(|| String::from_utf16_lossy(&title[..length]))
    }
}

/// Windows only lets a program come to the front right after it has received
/// input. A shortcut that arrives as raw input does not count, but input that the
/// program sends itself does.
unsafe fn take_focus(window: HWND) {
    unsafe {
        let _ = SetForegroundWindow(window);
        if GetForegroundWindow() == window {
            return;
        }
        let key = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: UNASSIGNED_KEY,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        SendInput(
            &[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)],
            size_of::<INPUT>() as i32,
        );
        let _ = SetForegroundWindow(window);
    }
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
