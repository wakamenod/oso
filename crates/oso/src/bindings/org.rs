//! Org mode's own key bindings (ADR 0228), in a keymap above the global one in an Org buffer:
//! `C-c C-v t` and `C-c C-v C-t` tangle, and `TAB`, `S-TAB` and `C-c C-TAB` fold, as in Emacs.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in an Org buffer only.
pub const ORG: &[(&str, &str)] = &[
    ("C-c C-v t", "org-babel-tangle"),
    ("C-c C-v C-t", "org-babel-tangle"),
    ("TAB", "org-cycle"),
    ("S-TAB", "org-shifttab"),
    ("C-c C-TAB", "org-cycle-force-archived"),
];
