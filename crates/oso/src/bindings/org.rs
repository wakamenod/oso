//! Org mode's own key bindings (ADR 0228), in a keymap above the global one in an Org buffer:
//! `C-c C-v t` and `C-c C-v C-t` tangle, `TAB`, `S-TAB` and `C-c C-TAB` fold, and `C-c C-n`,
//! `C-c C-p`, `C-c C-f`, `C-c C-b` and `C-c C-u` go by headings, and `C-c C-x C-v` shows the
//! pictures links name (ADR 0246), as in Emacs.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in an Org buffer only.
pub const ORG: &[(&str, &str)] = &[
    ("C-c C-v t", "org-babel-tangle"),
    ("C-c C-v C-t", "org-babel-tangle"),
    ("TAB", "org-cycle"),
    ("S-TAB", "org-shifttab"),
    ("C-c C-TAB", "org-cycle-force-archived"),
    ("C-c C-n", "org-next-visible-heading"),
    ("C-c C-p", "org-previous-visible-heading"),
    ("C-c C-f", "org-forward-heading-same-level"),
    ("C-c C-b", "org-backward-heading-same-level"),
    ("C-c C-u", "org-up-heading"),
    ("C-c C-x C-v", "org-toggle-inline-images"),
];
