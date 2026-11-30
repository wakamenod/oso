//! oso's browser in a pane, through CEF (ADR 0206): CEF's C API for the one API version oso
//! pins, loading CEF's framework after checking it, and the helper processes' life. Only the
//! tip crate and the helpers' executable use it, each with its `browser` feature, which turns
//! on this crate's own; without that, and off macOS, loading says it is unsupported. Building
//! every crate, as a release build does, so builds none of CEF's code into oso.
//!
//! Must not depend on: `oso`, `oso-browser-helper`, `oso-render`, `oso-syntax`, `oso-term` or
//! `oso-lsp`.
//!
//! Nothing here touches CEF until [`Framework::load`] is called, off the UI thread, or a
//! helper calls [`run_helper`]. `update` fetches and verifies new CEF builds, on a worker
//! thread the tip crate runs.

#[cfg(all(target_os = "macos", feature = "browser"))]
mod capi;
mod helper;
mod loader;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub mod update;

pub use helper::run_helper;
pub use loader::{API_VERSION, Framework, LoadError};
