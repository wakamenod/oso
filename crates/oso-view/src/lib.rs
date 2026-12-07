//! The view helper's protocol (ADR 0231): what oso asks the helper that decodes pictures out of
//! its process, what the helper answers, the limits both check, and the channel they speak over.
//!
//! Must not depend on: `oso`, `oso-render`, `oso-syntax`, `oso-term`, `oso-lsp`, `oso-browser`, or
//! any decoder; the helper holds the decoders, and oso links none.
//!
//! - `limits`: the bounds on sizes, frames, memory and time.
//! - `message`: the requests and replies, and their bytes.
//! - `channel`: the messages with the file or mapping each request brings: over a control
//!   stream's pair on Unix, and over two pipes, with handles duplicated into the helper, on
//!   Windows (ADR 0251).
//! - `client`: oso's side, a thread that starts the helper, sends it requests, and kills it past
//!   its time or memory. On Windows it starts the helper in its sandbox.

#[cfg(any(unix, windows))]
pub mod channel;
#[cfg(any(unix, windows))]
pub mod client;
pub mod limits;
pub mod message;
