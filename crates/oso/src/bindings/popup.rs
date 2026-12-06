//! The completion popup's keys (ADR 0138, Completion in the buffer, step 9), a layer above the
//! buffer's while it is open, as `corfu-map`: `C-n` and `C-p` and the arrows move, `TAB` and
//! `RET` insert the selected item, the first from the start, as `corfu-preselect` `valid`
//! (ADR 0236), and `C-g` closes.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// The popup's keys.
pub const POPUP: &[(&str, &str)] = &[
    ("C-n", "completion-popup-next"),
    ("<down>", "completion-popup-next"),
    ("C-p", "completion-popup-previous"),
    ("<up>", "completion-popup-previous"),
    ("TAB", "completion-popup-insert"),
    ("RET", "completion-popup-insert"),
    ("C-g", "completion-popup-quit"),
];

/// The commands typed into the buffer that keep the popup open, as they edit the word it
/// narrows by.
pub const TYPING: &[&str] = &["self-insert-command", "delete-backward-char"];
