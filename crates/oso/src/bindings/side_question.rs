//! `*btw: NAME*`'s own keys, above the float's and the global ones while its float shows (ADR
//! 0239): `a` asks another side question, `k` cancels the one being answered, `w` copies the
//! last answer and `x` forgets them all. `q`, `C-g` and the scrolling keys are the float's.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in `*btw: NAME*`.
pub const KEYS: &[(&str, &str)] = &[
    ("a", "side-question-ask"),
    ("k", "side-question-cancel"),
    ("w", "side-question-copy"),
    ("x", "side-question-clear"),
];
