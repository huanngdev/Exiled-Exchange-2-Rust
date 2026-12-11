//! All `unsafe` Win32 code of the app lives here: game window tracking, global input
//! hooks and hotkeys, `SendInput`, clipboard, overlay window styles and focus handling.
//!
//! Everything is expressed in **physical pixels**. The process must be Per-Monitor-V2
//! DPI aware (see [`dpi`]); this removes the `dipToScreen` conversions of the Electron app.
//!
//! The public API is deliberately small so it can later back a `Platform` trait
//! (game window, input, clipboard, overlay) with other OS implementations.
//!
//! This crate is empty on non-Windows targets.
#![cfg(windows)]

pub mod clipboard;
pub mod dpi;
pub mod game_window;
pub mod input;
pub mod overlay;
pub mod send_input;

mod error;
mod thread_util;

pub use ee2_ipc::{PhysPoint, PhysRect};
pub use error::{Error, Result};

/// Raw `HWND` value. Kept as `isize` so it is `Send`/`Sync` and matches what
/// `raw-window-handle` hands out (`Win32WindowHandle::hwnd: NonZeroIsize`).
pub type RawHwnd = isize;

/// Magic value stored in `dwExtraInfo` of every input event we inject with `SendInput`.
/// The low-level hooks ignore events carrying it, so we never react to our own keys.
pub const EE2_MAGIC: usize = 0x4545_3252; // "EE2R"

/// Callback used by worker threads to wake the UI (e.g. `egui::Context::request_repaint`).
pub type WakeFn = Box<dyn Fn() + Send + 'static>;

/// Current mouse cursor position in physical screen pixels.
pub fn cursor_pos() -> Result<PhysPoint> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let mut p = POINT::default();
    // SAFETY: `p` is a valid, writable POINT for the duration of the call.
    unsafe { GetCursorPos(&mut p)? };
    Ok(PhysPoint { x: p.x, y: p.y })
}
