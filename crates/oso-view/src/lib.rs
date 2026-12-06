//! The view helper's protocol (ADR 0231): what oso asks the helper that decodes pictures out of
//! its process, what the helper answers, the limits both check, and the channel they speak over.
//!
//! Must not depend on: `oso`, `oso-render`, `oso-syntax`, `oso-term`, `oso-lsp`, `oso-browser`, or
//! any decoder; the helper holds the decoders, and oso links none.
//!
//! - `limits`: the bounds on sizes, frames, memory and time.
//! - `message`: the requests and replies, and their bytes.
//! - `channel`: the messages over a control stream's pair, with their descriptors. Unix only
//!   for now, as the stream is; elsewhere nothing is decoded (ADR 0231, step 9).
//! - `client`: oso's side, a thread that starts the helper, sends it requests, and kills it past
//!   its time or memory. Unix only, as the channel is.

#[cfg(unix)]
pub mod channel;
#[cfg(unix)]
pub mod client;
pub mod limits;
pub mod message;
