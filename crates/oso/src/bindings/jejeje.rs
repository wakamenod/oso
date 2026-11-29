//! `*jejeje*`'s own keys, above the float's and the global ones while its float shows (ADR
//! 0191, ADR 0193): `t` runs the test again. `q`, `C-g` and the scrolling keys are the float's.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in `*jejeje*`.
pub const KEYS: &[(&str, &str)] = &[("t", "jejeje-test-again")];
