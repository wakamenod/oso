//! The web browser's keymaps (ADR 0206): no global key, as the web menu on `C-c w` holds them
//! (ADR 0253), a page buffer's own keys (B3a), link hints' while they are up
//! (B4b), a page's find's prompt's ("Find in a page"), a page's text's (B4c), and the list of the open pages'. Each is in a build with the
//! browser only, or empty without it.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

/// The global keys: none, as the web menu on `C-c w` holds `browser-open` and
/// `browser-list-pages` (ADR 0253), and `C-c b` is free again.
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub const BINDINGS: &[(&str, &str)] = &[];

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

/// The keymap of a page's find's prompt (ADR 0206, "Find in a page"): the minibuffer's keys,
/// with `C-s` and `C-r` for the next match and the one before, and of one line. Empty in a
/// build without the browser, and for a registry without its commands.
pub fn page_find_keymap(registry: &Registry) -> Keymap {
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    {
        let table = [
            super::minibuffer::MINIBUFFER,
            crate::commands::browser::find::FIND_KEYS,
        ]
        .concat();
        super::one_line_keymap(registry, &table)
    }
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    {
        let _ = registry;
        Keymap::default()
    }
}

/// The keymap of the prompt that narrows the list of the open pages (ADR 0253, as amended on
/// 2026-12-28): the minibuffer's keys, with the list's over them, and of one line. Empty in a
/// build without the browser, and for a registry without its commands.
pub fn page_narrow_keymap(registry: &Registry) -> Keymap {
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    {
        let own = crate::commands::browser::page_list::NARROW_KEYS;
        let table: Vec<(&str, &str)> = (super::minibuffer::MINIBUFFER.iter())
            .filter(|(keys, _)| own.iter().all(|(taken, _)| taken != keys))
            .chain(own)
            .copied()
            .collect();
        super::one_line_keymap(registry, &table)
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

/// A page's float's own keys, as the calendar's (ADR 0253), below the page buffer's: `C-g`
/// hides it, and `C-c w` is the web menu, whose `c` hides it too; any other of oso's keys hides
/// it and acts beneath. `C-g` alone in a build without the browser, which has no page.
pub fn page_float_keymap(registry: &Registry) -> Keymap {
    let mut keymap =
        Keymap::from_table(registry, &[("C-g", "buffer-float-close")]).unwrap_or_default();
    super::bind_menus(&mut keymap, registry, super::menus::BROWSER_MENU_KEYS);
    keymap
}

/// The list of the open pages' own keymap, above the float's (ADR 0206). Empty in a build
/// without the browser, and for a registry without its commands.
pub fn page_list_keymap(registry: &Registry) -> Keymap {
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    return Keymap::from_table(registry, crate::commands::browser::page_list::KEYS)
        .unwrap_or_default();
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    {
        let _ = registry;
        Keymap::default()
    }
}

/// A web page buffer's own keymap, above the global one (ADR 0206, B3a), with `?` for the key
/// card (ADR 0313). Empty in a build without the browser, and for a registry without its
/// commands.
pub fn page_keymap(registry: &Registry) -> Keymap {
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    {
        let Ok(mut keymap) = Keymap::from_table(registry, crate::commands::browser::page::KEYS)
        else {
            return Keymap::default();
        };
        super::bind_menus(&mut keymap, registry, super::menus::PAGE_MENU_KEYS);
        keymap
    }
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    {
        let _ = registry;
        Keymap::default()
    }
}
