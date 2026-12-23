//! A Flutter run's log's own keys, above the global ones (ADR 0343): `q` quits its window, and
//! the app runs on.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in `*flutter: PACKAGE*`.
pub const LOG: &[(&str, &str)] = &[("q", "quit-window")];
