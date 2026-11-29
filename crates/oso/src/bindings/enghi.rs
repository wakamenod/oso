//! enghi's keys (ADR 0191), bound only while enghi is set up, as the dispatcher leaves out a
//! hidden command's keys: `C-c n c` captures a line to its Inbox and `C-c n p` opens the task
//! list; then the list's own keys in `*enghi*`, its float's buffer, as enghi.el's task list
//! reads them. `q` and `C-g` are the float's own, which close it (ADR 0193). enghi has no menu.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// The global keys.
pub const BINDINGS: &[(&str, &str)] =
    &[("C-c n c", "enghi-capture"), ("C-c n p", "enghi-task-list")];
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
    ("n", "enghi-list-to-next"),
    ("p", "enghi-list-to-project"),
    ("l", "enghi-list-later"),
    ("w", "enghi-list-waiting"),
    ("s", "enghi-list-schedule"),
    ("m", "enghi-list-someday"),
    ("d", "enghi-list-done"),
    ("S", "enghi-list-skip"),
    ("x", "enghi-list-drop"),
    (".", "enghi-list-start"),
    ("t", "enghi-list-rename"),
    ("f", "enghi-list-file"),
    ("a", "enghi-list-add-next"),
    ("o", "enghi-list-open-url"),
    ("RET", "enghi-list-open-page"),
];
