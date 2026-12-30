//! The keys of the list of a file's previews, above the global ones (ADR 0360).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in `*previews*`.
pub const KEYS: &[(&str, &str)] = &[
    ("n", "preview-next"),
    ("p", "preview-previous"),
    ("RET", "preview-visit"),
    ("g", "preview-refresh"),
    ("d", "preview-dark"),
    ("z", "preview-whole-screen"),
    ("i", "preview-iphone"),
    ("m", "preview-model"),
    ("t", "preview-text-size"),
    ("l", "preview-landscape"),
    ("s", "preview-save-picture"),
    ("q", "quit-window"),
];
