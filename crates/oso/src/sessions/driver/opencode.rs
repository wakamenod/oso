//! What is opencode's own on top of ACP (ADR 0341): `lines` reads and writes its extensions,
//! `reader` gives the common events of a session's lines, `begin` says how one starts, `config`
//! is what oso tells the process as it starts, `plugin` oso's plugin for it, `orders` what a space's
//! orchestrator is told, `kept` how the files of the two are written, and `seam` says
//! where a conversation sent again meets a host's log.
//!
//! Must not depend on: `app`, `dispatch`, threads or the UI; plain functions over lines,
//! but for `plugin`, `orders` and `kept`, which write those files.

pub mod begin;
pub mod config;
pub(crate) mod kept;
pub mod lines;
pub mod orders;
pub mod plugin;
pub mod reader;
#[cfg(unix)]
pub mod seam;
pub mod turns;
