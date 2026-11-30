//! oso's browser in a pane, through CEF (ADR 0206): CEF's C API for the one API version oso
//! pins, and loading CEF's framework after checking it. Only the tip crate uses it, with its
//! `browser` feature, which turns on this crate's own; without that, and off macOS, loading
//! says it is unsupported. Building every crate, as a release build does, so builds none of
//! CEF's code into oso.
//!
//! Must not depend on: `oso`, `oso-render`, `oso-syntax`, `oso-term` or `oso-lsp`.
//!
//! Nothing here touches CEF until [`Framework::load`] is called, off the UI thread. `update`
//! fetches and verifies new CEF builds, on a worker thread the tip crate runs.

#[cfg(all(target_os = "macos", feature = "browser"))]
mod capi;
mod loader;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub mod update;

pub use loader::{API_VERSION, Framework, LoadError};
