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
//! thread the tip crate runs, and `extensions` the extensions CEF loads (step B5), both over
//! `fetching`. `runtime` starts CEF on the main thread over a loaded framework
//! ([`Framework::initialize`]), gives it time and opens its pages, with `handlers`, the objects
//! CEF calls back, `strings`, CEF's strings, and `table`, the framework's functions.
//! `devtools` writes what oso asks a page over the DevTools protocol and reads the answers, and
//! `scripts` holds the fixed scripts oso runs in a page's isolated world.

#[cfg(all(target_os = "macos", feature = "browser"))]
mod capi;
pub mod devtools;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub mod extensions;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
mod fetching;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
mod handlers;
mod helper;
mod loader;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
mod runtime;
pub mod scripts;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
mod strings;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
mod table;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub mod update;

#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub use handlers::agent::{AgentRefusal, agent_host, agent_site};
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub use handlers::brave::brave_site;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub use handlers::dialogs::Dialog;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub use handlers::downloads::DownloadState;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub use handlers::favicons::Favicon;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub use handlers::popups::PopupRefused;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub use handlers::{Event, PageId, Refusal};
pub use helper::run_helper;
pub use loader::{API_VERSION, Framework, LoadError};
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub use runtime::edit::Edit;
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub use runtime::{Cef, InitError, Keychain, Settings};
