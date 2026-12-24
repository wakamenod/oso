//! What is opencode's own on top of ACP (ADR 0341): `lines` reads and writes its extensions,
//! `reader` gives the common events of a session's lines, and `config` what oso tells the
//! process as it starts.
//!
//! Must not depend on: `app`, `dispatch`, threads or the UI; plain functions over lines.

pub mod config;
pub mod lines;
pub mod reader;
