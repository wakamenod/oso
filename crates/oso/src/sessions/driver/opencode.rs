//! What is opencode's own on top of ACP (ADR 0341): `lines` reads and writes its extensions,
//! `reader` gives the common events of a session's lines, `begin` says how one starts, `config`
//! is what oso tells the process as it starts, and `plugin` oso's plugin for it.
//!
//! Must not depend on: `app`, `dispatch`, threads or the UI; plain functions over lines,
//! but for `plugin`, which writes the plugin's file.

pub mod begin;
pub mod config;
pub mod lines;
pub mod plugin;
pub mod reader;
pub mod turns;
