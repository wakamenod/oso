//! A Flutter run's log's own keys, above the global ones (ADR 0343): `r` reloads the app
//! and `R` restarts it, `n` and `p` go by the places that lines name and `RET` opens one, and `q`
//! quits its window, and the app runs on.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in `*flutter: PACKAGE*`.
pub const LOG: &[(&str, &str)] = &[
    ("r", "flutter-hot-reload"),
    ("R", "flutter-hot-restart"),
    ("n", "flutter-next-place"),
    ("p", "flutter-previous-place"),
    ("RET", "flutter-visit-place"),
    ("q", "quit-window"),
];
