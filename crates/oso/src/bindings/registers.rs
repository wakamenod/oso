//! Default key bindings of registers (ADR 0033, ADR 0288), Emacs's under `C-x r`.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run. `C-x r x`, `C-x r g` and `C-x r C-SPC` are
/// Emacs's other keys for the same commands. Numbers, rectangles and bookmarks, also under
/// `C-x r` in Emacs, are not bound.
pub const BINDINGS: &[(&str, &str)] = &[
    ("C-x r s", "copy-to-register"),
    ("C-x r x", "copy-to-register"),
    ("C-x r i", "insert-register"),
    ("C-x r g", "insert-register"),
    ("C-x r SPC", "point-to-register"),
    ("C-x r C-SPC", "point-to-register"),
    ("C-x r j", "jump-to-register"),
    ("C-x r w", "window-configuration-to-register"),
    ("C-x r f", "frameset-to-register"),
];
