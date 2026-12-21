//! smerge-mode's keys (ADR 0335), under `C-c ^` as Emacs's smerge-mode has them: `C-c` and a
//! punctuation character are a minor mode's, by Emacs's conventions. Its keymap is a minor mode's,
//! above the major mode's and the `lsp` layer's, in a buffer whose conflicts it shows.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

/// Key sequences and the commands they run, in a buffer in smerge-mode only.
pub const SMERGE: &[(&str, &str)] = &[
    ("C-c ^ n", "smerge-next"),
    ("C-c ^ p", "smerge-prev"),
    ("C-c ^ u", "smerge-keep-upper"),
    ("C-c ^ l", "smerge-keep-lower"),
    ("C-c ^ b", "smerge-keep-base"),
    ("C-c ^ a", "smerge-keep-all"),
    ("C-c ^ RET", "smerge-keep-current"),
    ("C-c ^ C", "smerge-combine-with-next"),
];

/// smerge-mode's keymap, alone and over the `lsp` layer's, for a buffer with conflicts that a
/// language server follows too (ADR 0335). Empty for a registry without their commands.
pub fn smerge_keymaps(registry: &Registry) -> [Keymap; 2] {
    [&[SMERGE][..], &[SMERGE, super::lsp::LSP]]
        .map(|tables| Keymap::from_table(registry, &tables.concat()).unwrap_or_default())
}
