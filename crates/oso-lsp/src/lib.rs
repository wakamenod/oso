//! oso's language server client (ADR 0138): the framing of messages, bounded reads of their
//! JSON, `file:` URIs, positions in the encoding agreed, the messages of a server's life, the
//! server's threads, and every bound in one place. The tip crate uses it, and `oso-dap` its
//! framing and JSON (ADR 0371).
//!
//! Must not depend on: `oso`, `oso-render`, `oso-syntax` or `oso-term`.
//!
//! Everything a server sends is untrusted: each reader keeps to a bound in [`limits`], and
//! nothing a server sends can make oso panic or index out of the text.

#![forbid(unsafe_code)]
// Server output is untrusted: failures are values, not panics (ADR 0038).
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod framing;
pub mod json;
pub mod limits;
pub mod position;
pub mod protocol;
pub mod server;
pub mod uri;
