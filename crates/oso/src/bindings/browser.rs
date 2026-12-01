//! The web browser's keymaps (ADR 0206): a page buffer's own keys (B3a), link hints' while they
//! are up (B4b), and a page's text's (B4c). Each is empty in a build without the browser.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

/// The keymap of a page's link hints while they are up, in place of the others, with its text
/// command (ADR 0206, B4b). Empty in a build without the browser, and for a registry without
/// its commands.
pub fn hints_keymap(registry: &Registry) -> Keymap {
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    {
        use crate::commands::browser::page::{HINT_KEYS, HINT_TEXT};
        let mut keymap = Keymap::from_table(registry, HINT_KEYS).unwrap_or_default();
        if let Some(typing) = registry.lookup(HINT_TEXT) {
            keymap.set_text_command(typing);
        }
        keymap
    }
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    {
        let _ = registry;
        Keymap::default()
    }
}

/// A web page's text's own keymap, above the global one (ADR 0206, B4c). Empty in a build
/// without the browser, and for a registry without its commands.
pub fn page_text_keymap(registry: &Registry) -> Keymap {
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    return Keymap::from_table(registry, crate::commands::browser::page::TEXT_KEYS)
        .unwrap_or_default();
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    {
        let _ = registry;
        Keymap::default()
    }
}

/// A web page buffer's own keymap, above the global one (ADR 0206, B3a). Empty in a build
/// without the browser, and for a registry without its commands.
pub fn page_keymap(registry: &Registry) -> Keymap {
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    return Keymap::from_table(registry, crate::commands::browser::page::KEYS).unwrap_or_default();
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    {
        let _ = registry;
        Keymap::default()
    }
}
