//! Default key bindings of the case commands, Emacs's own (ADR 0214). `capitalize-region` has
//! no key, as in Emacs.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run.
pub const BINDINGS: &[(&str, &str)] = &[
    ("M-u", "upcase-word"),
    ("M-l", "downcase-word"),
    ("M-c", "capitalize-word"),
    ("C-x C-u", "upcase-region"),
    ("C-x C-l", "downcase-region"),
];
