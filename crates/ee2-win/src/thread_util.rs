//! Helpers shared by the two message-loop threads (game tracker, input).

use crate::{Error, Result};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_QUIT,
};

/// Wake-up message posted to a worker thread after something was queued for it.
pub(crate) const WM_EE2_WAKE: u32 = WM_APP + 1;

/// Force creation of the calling thread's message queue and return its thread id.
/// Must run before anyone posts to the thread with `PostThreadMessageW`.
pub(crate) fn init_message_queue() -> u32 {
    let mut msg = MSG::default();
    // SAFETY: `msg` is a valid MSG; PM_NOREMOVE with an empty range only creates the queue.
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        GetCurrentThreadId()
    }
}

pub(crate) fn post_thread_message(thread_id: u32, msg: u32) -> Result<()> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    // SAFETY: posting a message with no pointer payload to a thread id is always memory safe;
    // a dead thread id simply yields an error.
    unsafe { PostThreadMessageW(thread_id, msg, WPARAM(0), LPARAM(0))? };
    Ok(())
}

pub(crate) fn post_quit(thread_id: u32) {
    if let Err(e) = post_thread_message(thread_id, WM_QUIT) {
        tracing::debug!("post WM_QUIT failed (thread already gone?): {e}");
    }
}

pub(crate) fn start_error(e: impl std::fmt::Display) -> Error {
    Error::ThreadStart(e.to_string())
}
