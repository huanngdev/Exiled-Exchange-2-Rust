use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Win32 call failed: {0}")]
    Win32(#[from] windows::core::Error),
    #[error("clipboard could not be opened (held by another process)")]
    ClipboardBusy,
    #[error("reading the clipboard timed out without finding an item")]
    ClipboardTimeout,
    #[error("an item read is already in progress")]
    ClipboardAlreadyPolling,
    #[error("unknown key name {0:?}")]
    UnknownKey(String),
    #[error("could not bring the window to the foreground")]
    ForegroundDenied,
    #[error("worker thread failed to start: {0}")]
    ThreadStart(String),
}

pub type Result<T> = std::result::Result<T, Error>;
