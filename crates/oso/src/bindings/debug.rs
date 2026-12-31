//! The keys of the debugger's two buffers, above the global ones (ADR 0371): of what a program printed, and
//! of its calls, where it is stepped without a prefix. `q` quits the window, and the program goes on.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in `*debug output: NAME*`.
pub const OUTPUT: &[(&str, &str)] = &[("o", "debug-toggle-output"), ("q", "quit-window")];

/// Those in `*debug: NAME*`.
pub const CALLS: &[(&str, &str)] = &[
    ("n", "debug-next"),
    ("s", "debug-step"),
    ("f", "debug-finish"),
    ("c", "debug-continue"),
    ("z", "debug-pause"),
    ("k", "debug-quit"),
    ("RET", "debug-visit"),
    ("TAB", "debug-visit"),
    ("u", "debug-up"),
    ("j", "debug-down"),
    ("t", "debug-toggle-threads"),
    ("e", "debug-look"),
    ("x", "debug-work-out"),
    ("g", "debug-ask-again"),
    ("d", "debug-forget-value"),
    ("o", "debug-toggle-output"),
    ("q", "quit-window"),
];
