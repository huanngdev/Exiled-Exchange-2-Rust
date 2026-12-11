// Port of the window-style / focus half of electron-overlay-window (OverlayController)
// as used by main/src/windowing/OverlayWindow.ts
//! Controls the styles, position and focus of the overlay window (the eframe root viewport).
//!
//! Two modes (plan 5.1):
//!
//! * **Passive**: `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`. Mouse clicks fall
//!   through to the window below (the game) and showing the window does not steal focus.
//! * **Interactive**: `WS_EX_TRANSPARENT` and `WS_EX_NOACTIVATE` removed; the overlay
//!   receives mouse and keyboard.
//!
//! In both modes the window is `WS_EX_TOOLWINDOW` (no taskbar / Alt-Tab entry) and
//! `HWND_TOPMOST`. `WS_EX_LAYERED` stays set in both modes with
//! `SetLayeredWindowAttributes(alpha = 255)`: winit does the same for mouse passthrough, and
//! a layered window without attributes is not drawn.
//!
//! **Interaction with winit.** winit caches its own window flags and rewrites the extended
//! style when it changes one of them (e.g. `set_visible`). To avoid being clobbered, the app
//! should show/hide through [`OverlayController::show`]/[`hide`](OverlayController::hide) and
//! call [`OverlayController::reapply_mode`] after any winit-driven window change.
//!
//! # Taking focus: which technique and why
//!
//! `SetForegroundWindow` only works if the calling process "owns" the foreground (it received
//! the last input event, or the foreground window belongs to it, ...). Our hotkey arrives
//! through a hook/`RegisterHotKey`, which usually satisfies this, but not reliably. So
//! [`force_foreground`] escalates:
//!
//! 1. plain `SetForegroundWindow`;
//! 2. `AttachThreadInput` to the thread of the current foreground window, so that both threads
//!    share input state, then `BringWindowToTop` + `SetForegroundWindow`, then detach;
//! 3. inject a synthetic Alt key tap (tagged with [`crate::EE2_MAGIC`]). A recent input event
//!    from our process lifts the foreground lock. This is the well-known trick used by
//!    overlay libraries.
//!
//! The result is verified with `GetForegroundWindow` after each step. (Electron's
//! `electron-overlay-window` does the equivalent natively; its C source was not available
//! while writing this, so step order is from memory of the technique, not a literal port.)

use std::ffi::c_void;

use ee2_ipc::keys::VK_MENU;
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW,
    GetWindowThreadProcessId, HWND_TOPMOST, IsIconic, IsWindowVisible, LWA_ALPHA, SW_HIDE,
    SW_RESTORE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT,
};

use crate::{Error, PhysRect, RawHwnd, Result, send_input};

fn to_hwnd(raw: RawHwnd) -> HWND {
    HWND(raw as *mut c_void)
}

/// Controller for the overlay window. Holds only the raw handle and the current mode.
#[derive(Debug, Clone)]
pub struct OverlayController {
    hwnd: RawHwnd,
    interactive: bool,
}

impl OverlayController {
    /// Take over `hwnd` (the eframe root window): make it a topmost tool window and put it in
    /// passive mode. Does not show it.
    pub fn new(hwnd: RawHwnd) -> Result<Self> {
        let this = Self {
            hwnd,
            interactive: false,
        };
        this.reapply_mode()?;
        this.set_topmost()?;
        Ok(this)
    }

    pub fn hwnd(&self) -> RawHwnd {
        self.hwnd
    }

    pub fn is_interactive(&self) -> bool {
        self.interactive
    }

    /// Switch between passive (click-through, no activation) and interactive mode.
    /// Only changes styles; use [`activate_overlay`](Self::activate_overlay) to also take focus.
    pub fn set_interactive(&mut self, interactive: bool) -> Result<()> {
        self.interactive = interactive;
        self.reapply_mode()
    }

    /// Re-write the extended style for the current mode. Call after anything (e.g. winit)
    /// may have rewritten the window style. Cheap when nothing changed (one
    /// `GetWindowLongPtrW`), so it is fine to call once per frame.
    pub fn reapply_mode(&self) -> Result<()> {
        let hwnd = to_hwnd(self.hwnd);
        // SAFETY: plain FFI on a window handle; invalid handles produce errors/zero.
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let mut ex = current | WS_EX_TOOLWINDOW.0 | WS_EX_LAYERED.0;
            ex &= !WS_EX_APPWINDOW.0;
            if self.interactive {
                ex &= !(WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0);
            } else {
                ex |= WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0;
            }
            if ex != current {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
                // Make the style change take effect without moving or activating.
                SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                )?;
                // Required for a WS_EX_LAYERED window to be drawn at all (same as winit).
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            }
        }
        Ok(())
    }

    fn set_topmost(&self) -> Result<()> {
        // SAFETY: plain FFI on a window handle.
        unsafe {
            SetWindowPos(
                to_hwnd(self.hwnd),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )?;
        }
        Ok(())
    }

    /// Move/resize to `bounds` (physical pixels) without activating.
    pub fn set_bounds(&self, bounds: PhysRect) -> Result<()> {
        // SAFETY: plain FFI on a window handle.
        unsafe {
            SetWindowPos(
                to_hwnd(self.hwnd),
                Some(HWND_TOPMOST),
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                SWP_NOACTIVATE,
            )?;
        }
        Ok(())
    }

    /// Show without activating (`SW_SHOWNOACTIVATE`) and keep topmost.
    pub fn show(&self) -> Result<()> {
        // SAFETY: plain FFI on a window handle.
        unsafe {
            let _ = ShowWindow(to_hwnd(self.hwnd), SW_SHOWNOACTIVATE);
        }
        self.set_topmost()
    }

    pub fn hide(&self) {
        // SAFETY: plain FFI on a window handle.
        unsafe {
            let _ = ShowWindow(to_hwnd(self.hwnd), SW_HIDE);
        }
    }

    /// Is the overlay window the current foreground window?
    pub fn is_foreground(&self) -> bool {
        is_foreground(to_hwnd(self.hwnd))
    }

    pub fn is_visible(&self) -> bool {
        // SAFETY: plain FFI on a window handle.
        unsafe { IsWindowVisible(to_hwnd(self.hwnd)) }.as_bool()
    }

    /// `OverlayController.activateOverlay()`: become interactive and take keyboard focus.
    pub fn activate_overlay(&mut self) -> Result<()> {
        self.set_interactive(true)?;
        force_foreground(self.hwnd)
    }

    /// `OverlayController.focusTarget()`: become passive and give focus back to the game.
    pub fn focus_game(&mut self, game_hwnd: RawHwnd) -> Result<()> {
        self.set_interactive(false)?;
        force_foreground(game_hwnd)
    }
}

fn is_foreground(hwnd: HWND) -> bool {
    // SAFETY: no arguments.
    let fg = unsafe { GetForegroundWindow() };
    fg == hwnd
}

/// Bring `raw` to the foreground, escalating through the techniques described in the
/// module docs. Restores the window first if it is minimised.
pub fn force_foreground(raw: RawHwnd) -> Result<()> {
    let hwnd = to_hwnd(raw);
    if is_foreground(hwnd) {
        return Ok(());
    }
    // SAFETY: all calls below are plain FFI on window handles / thread ids.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }

        // 1. Plain attempt.
        if SetForegroundWindow(hwnd).as_bool() && is_foreground(hwnd) {
            return Ok(());
        }

        // 2. Share input state with the current foreground thread.
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let this_thread = GetCurrentThreadId();
        let attached = fg_thread != 0
            && fg_thread != this_thread
            && AttachThreadInput(this_thread, fg_thread, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(this_thread, fg_thread, false);
        }
        if is_foreground(hwnd) {
            return Ok(());
        }
    }

    // 3. Synthetic Alt tap, then try again.
    tracing::debug!("SetForegroundWindow blocked, falling back to synthetic Alt");
    let _ = send_input::key_down(VK_MENU);
    let _ = send_input::key_up(VK_MENU);
    // SAFETY: plain FFI on a window handle.
    unsafe {
        let _ = SetForegroundWindow(hwnd);
    }
    if is_foreground(hwnd) {
        Ok(())
    } else {
        Err(Error::ForegroundDenied)
    }
}
