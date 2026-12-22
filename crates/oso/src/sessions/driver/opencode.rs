//! What is opencode's own on top of ACP (ADR 0341): `lines` reads and writes its extensions.
//!
//! Must not depend on: `app`, `dispatch`, threads or the UI; plain functions over lines.

pub mod lines;
