//! enghi's keys (ADR 0191): `C-c n p` opens the task list, bound only while enghi is set up,
//! and the list's own keys in `*enghi*`, its float's buffer, as enghi.el's task list reads them.
//! `q` and `C-g` are the float's own, which close it (ADR 0193).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// The global keys.
pub const BINDINGS: &[(&str, &str)] = &[("C-c n p", "enghi-task-list")];

/// `*enghi*`'s own keys, above the float's.
pub const TASK_LIST: &[(&str, &str)] = &[
    ("j", "enghi-list-down"),
    ("C-n", "enghi-list-down"),
    ("<down>", "enghi-list-down"),
    ("k", "enghi-list-up"),
    ("C-p", "enghi-list-up"),
    ("<up>", "enghi-list-up"),
    ("TAB", "enghi-list-next"),
    ("S-TAB", "enghi-list-previous"),
    ("g", "enghi-list-reload"),
    ("m", "enghi-list-someday"),
    ("d", "enghi-list-done"),
    ("S", "enghi-list-skip"),
    ("o", "enghi-list-open-url"),
    ("RET", "enghi-list-open-page"),
];
