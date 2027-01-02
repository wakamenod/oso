//! The keys of a file that a program waits for (ADR 0394), above its mode's while it is waited for:
//! the two that oso's commit message has, and Emacs's `C-x #`.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

/// Key sequences and the commands they run, in a file that a program waits for.
pub const KEYS: &[(&str, &str)] = &[
    ("C-c C-c", "waited-file-done"),
    ("C-x #", "waited-file-done"),
    ("C-c C-k", "waited-file-give-up"),
];

/// The keymap of [`KEYS`]. Empty for a registry without their commands, as in tests that bring their
/// own.
pub fn keymap(registry: &Registry) -> Keymap {
    Keymap::from_table(registry, KEYS).unwrap_or_default()
}
