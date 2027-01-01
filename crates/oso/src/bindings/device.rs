//! A device's own keys, above the global ones (ADR 0357, step 1): `g` takes a new still, `s` saves
//! one, `k` shuts the device down after a question, and `q` quits its window, and the device
//! stays on. `h` presses its home button and `l` its lock button, and `o` turns it (step 3). `b` and `t`
//! press Back and Recents, which Android devices have (ADR 0380, step 4), and `z` folds one that can (step 10).
//! `i` and `RET` give it the person's keys, `M-v` pastes into it, and `C-q` sends it a key oso keeps
//! while it has them (step 4); `C-g` takes them back, before any keymap. `f` puts letters on what
//! can be pressed (step 5), and `a` lends it to an agent, or ends the loan (step 7), as on a page.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in `*device: NAME*`.
pub const KEYS: &[(&str, &str)] = &[
    ("g", "device-refresh"),
    ("h", "device-home"),
    ("b", "device-back"),
    ("t", "device-recents"),
    ("l", "device-lock"),
    ("o", "device-rotate"),
    ("z", "device-fold"),
    ("s", "device-save-picture"),
    ("k", "device-shutdown"),
    ("f", "device-hints"),
    ("a", "device-lend"),
    ("i", "device-hand-over"),
    ("RET", "device-hand-over"),
    ("M-v", "device-paste"),
    ("C-q", "device-send-next-key"),
    ("q", "quit-window"),
];
