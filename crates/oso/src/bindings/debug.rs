//! The keys of what a program under the debugger printed, above the global ones (ADR 0371): `q` quits its
//! window, and the program goes on.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in `*debug output: NAME*`.
pub const OUTPUT: &[(&str, &str)] = &[("q", "quit-window")];
