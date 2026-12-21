//! Diff mode's keys (ADR 0334), above the global ones in a diff: letters while it is read-only,
//! as Emacs's diff-mode has them there, and only the `M-` keys, `C-c C-c` and `C-x C-q` once
//! `C-x C-q` lets it take typing.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

/// The keys every diff has, read-only or not.
const BOTH: &[(&str, &str)] = &[
    ("M-n", "diff-hunk-next"),
    ("M-p", "diff-hunk-prev"),
    ("M-N", "diff-file-next"),
    ("M-P", "diff-file-prev"),
    ("C-c C-c", "diff-goto-source"),
    ("C-x C-q", "diff-toggle-read-only"),
];

/// The keys of a read-only diff, beside [`BOTH`]. oso's keys name no `S-SPC`, so only `DEL`
/// scrolls back.
const READ_ONLY: &[(&str, &str)] = &[
    ("n", "diff-hunk-next"),
    ("p", "diff-hunk-prev"),
    ("N", "diff-file-next"),
    ("}", "diff-file-next"),
    ("P", "diff-file-prev"),
    ("{", "diff-file-prev"),
    ("RET", "diff-goto-source"),
    ("o", "diff-goto-source"),
    ("q", "quit-window"),
    ("SPC", "scroll-up-command"),
    ("DEL", "scroll-down-command"),
    ("<", "beginning-of-buffer"),
    (">", "end-of-buffer"),
    ("?", "describe-mode"),
];

/// Diff mode's tables: a read-only diff's keys, and those of one that takes typing.
pub const TABLES: [&[&[(&str, &str)]]; 2] = [&[BOTH, READ_ONLY], &[BOTH]];

/// A read-only diff's keymap, and that of one that takes typing. Empty for a registry without
/// their commands.
pub fn diff_keymaps(registry: &Registry) -> [Keymap; 2] {
    TABLES.map(|tables| Keymap::from_table(registry, &tables.concat()).unwrap_or_default())
}
