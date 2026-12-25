//! How the app looks around what oso draws, which only the macOS layer changes.
//!
//! Must not depend on: winit's events or the pointer.

use super::Window;

impl Window {
    /// Whether the window shows what is behind its translucent background (ADR 0257). Nothing
    /// here: no Linux or Windows build has been checked, so the background stays opaque.
    pub(in crate::app) fn set_translucent(&self, _translucent: bool) {}

    /// Makes the app look dark or light (ADR 0329). Nothing here: these builds show no web page,
    /// and oso draws everything else itself.
    pub(in crate::app) fn set_dark(&self, _dark: bool) {}

    /// Whether the person asked the system for less motion: not read here, only `[ui] motion`
    /// turns it off (ADR 0299).
    pub(in crate::app) fn reduces_motion(&self) -> bool {
        false
    }
}
