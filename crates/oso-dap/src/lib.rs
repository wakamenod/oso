//! oso's debug adapter client (ADR 0371): the messages of the Debug Adapter Protocol that oso sends
//! and reads, and the bounds on what an adapter sends. Only the tip crate is to use it.
//!
//! Must not depend on: `oso`.
//!
//! Of the workspace it uses `oso-core`, and the framing and the JSON reading of `oso-lsp`, alone.
//!
//! Everything an adapter sends is untrusted: nothing it sends makes oso panic, start a program or
//! keep more than a bound allows.

#![forbid(unsafe_code)]
// An adapter's output is untrusted: failures are values, not panics (ADR 0038).
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod answer;
pub mod ask;
pub mod limits;
pub mod message;
