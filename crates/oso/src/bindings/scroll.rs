//! Default key bindings of the scrolling commands (ADR 0033, ADR 0034).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run.
pub const BINDINGS: &[(&str, &str)] = &[
    ("C-v", "scroll-up-command"),
    ("<next>", "scroll-up-command"),
    ("M-v", "scroll-down-command"),
    ("<prior>", "scroll-down-command"),
    ("C-l", "recenter-top-bottom"),
    ("C-M-v", "scroll-other-window"),
    ("M-<next>", "scroll-other-window"),
    ("C-M-V", "scroll-other-window-down"),
    ("M-<prior>", "scroll-other-window-down"),
    ("M-<home>", "beginning-of-buffer-other-window"),
    ("M-<end>", "end-of-buffer-other-window"),
    ("C-M-L", "recenter-other-window"),
    ("C-x <", "scroll-left"),
    ("C-x >", "scroll-right"),
];
