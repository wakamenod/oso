//! oso's browser in a pane, through CEF (ADR 0206): CEF's C API for the one API version oso
//! pins, and loading CEF's framework after checking it. Only the tip crate uses it, with its
//! `browser` feature, and on macOS only: elsewhere loading says it is unsupported.
//!
//! Must not depend on: `oso`, `oso-render`, `oso-syntax`, `oso-term` or `oso-lsp`.
//!
//! Nothing here touches CEF until [`Framework::load`] is called, off the UI thread.

#[cfg(target_os = "macos")]
mod capi;
mod loader;

pub use loader::{API_VERSION, Framework, LoadError};
