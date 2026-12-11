//! Types shared between the UI and the Windows host.
//!
//! Port of `ipc/types.ts` (the parts needed so far) and `ipc/KeyToCode.ts`.
#![forbid(unsafe_code)]

mod geometry;
pub mod keys;
mod types;

pub use geometry::{PhysPoint, PhysRect};
pub use types::*;
