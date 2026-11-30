//! `*usage*`'s own keys, above the float's and the global ones while its float shows (ADR
//! 0208): `g` asks again, `b` turns the breakdown of what spends the limits on or off. `q`,
//! `C-g` and the scrolling keys are the float's.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in `*usage*`.
pub const KEYS: &[(&str, &str)] = &[("g", "usage-refresh"), ("b", "usage-toggle-breakdown")];
