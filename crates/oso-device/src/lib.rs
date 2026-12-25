//! The device helper's protocol (ADR 0357, step 2): what oso and `oso-device-helper` say to each
//! other so that a simulator's live picture reaches oso, the limits both check, the channel they
//! speak over, and oso's side of it.
//!
//! Must not depend on: `oso`, `oso-render`, `oso-syntax`, `oso-term`, `oso-lsp`, `oso-browser`,
//! `oso-view`, or any framework of Apple's; the helper alone loads those.
//!
//! - `limits`: the bounds on a frame's size, the frames in the memory, and the times.
//! - `message`: what each side says, and its bytes.
//! - `channel`: the messages over a control stream's pair, with the memory's descriptor.
//! - `client`: oso's side: one live picture a device, which starts the helper, checks what it
//!   says and keeps the newest frame.

#[cfg(unix)]
pub mod channel;
#[cfg(unix)]
pub mod client;
pub mod limits;
pub mod message;
