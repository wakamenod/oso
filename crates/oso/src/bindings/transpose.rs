//! Default key bindings of the transposes, Emacs's own (ADR 0190, step 9).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run.
pub const BINDINGS: &[(&str, &str)] = &[
    ("C-t", "transpose-chars"),
    ("M-t", "transpose-words"),
    ("C-x C-t", "transpose-lines"),
];
