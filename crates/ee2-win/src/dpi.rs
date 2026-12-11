//! DPI awareness. All coordinates in this crate are physical pixels, so the process
//! must be Per-Monitor-V2 aware before any window is created.

use crate::Result;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

/// Set Per-Monitor-V2 DPI awareness for the process. Call first thing in `main`.
///
/// Fails with "access denied" if awareness was already fixed (by a manifest or an
/// earlier call); callers may treat that as success. The real fix for release builds is
/// the application manifest (planned for Phase 5).
pub fn set_per_monitor_v2() -> Result<()> {
    // SAFETY: plain FFI call with a constant context value; no pointers involved.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? };
    Ok(())
}
