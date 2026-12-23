//! The driver of Claude Code's `claude -p` (ADR 0165, ADR 0341).
//!
//! Must not depend on: `app`, `dispatch`, threads or the clock.
//!
//! - `wire`: one line of the stream read into an [`Event`](super::event::Event), and the lines that send a
//!   message and a control request. The only place that touches JSON.

pub mod wire;
