//! oso's debug adapter client (ADR 0371): the messages of the Debug Adapter Protocol that oso sends
//! and reads, the bounds on what an adapter sends, and a session's threads. Only the tip crate is to
//! use it.
//!
//! Must not depend on: `oso`.
//!
//! Of the workspace it uses `oso-core`, `oso-platform`, and of `oso-lsp` the framing and the JSON reading
//! alone.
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
pub mod session;
