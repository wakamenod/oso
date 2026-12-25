//! A device's own keys, above the global ones (ADR 0357, step 1): `g` takes a new still, `s` saves
//! one, `k` shuts the device down after a question, and `q` quits its window, and the device
//! stays on. `h`, `l`, `o`, `f`, `i` and `RET` are kept free for its later steps.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in `*device: NAME*`.
pub const KEYS: &[(&str, &str)] = &[
    ("g", "device-refresh"),
    ("s", "device-save-picture"),
    ("k", "device-shutdown"),
    ("q", "quit-window"),
];
