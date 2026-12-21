//! The directory editor's key bindings (ADR 0134): `C-x d` and `C-x C-j` everywhere, and a
//! listing's own keymap above the global one there, from the keys its commands list. A listing
//! is read-only, so its letters run commands rather than type. Nothing is bound under `M-s`,
//! the global search prefix.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

/// Global key sequences and the commands they run.
pub const BINDINGS: &[(&str, &str)] = &[("C-x d", "dired"), ("C-x C-j", "dired-jump")];

/// Key sequences and the commands they run, in a listing only: moving, opening and showing, and
/// marks.
pub const LISTING: &[&[(&str, &str)]] = &[
    crate::commands::dired::KEYS,
    crate::commands::dired::MARK_KEYS,
    crate::commands::dired::OPERATION_KEYS,
    crate::commands::dired::NAME_KEYS,
];

/// A directory listing's own keymap, above the global one in it (ADR 0134), and the one while
/// its names are being edited. Empty for a registry without their commands, as in tests that
/// bring their own.
pub fn dired_keymaps(registry: &Registry) -> [Keymap; 2] {
    [
        Keymap::from_table(registry, &LISTING.concat()).unwrap_or_default(),
        Keymap::from_table(registry, crate::commands::dired::EDITING_KEYS).unwrap_or_default(),
    ]
}
