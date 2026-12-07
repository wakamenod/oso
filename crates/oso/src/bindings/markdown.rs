//! Markdown's own key bindings (ADR 0115), in a keymap above the global one in a Markdown buffer:
//! `M-RET` starts a new list item, and `C-c C-x C-i` shows the pictures images name (ADR 0246).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in a Markdown buffer only.
pub const MARKDOWN: &[(&str, &str)] = &[
    ("M-RET", "markdown-insert-list-item"),
    ("C-c C-x C-i", "markdown-toggle-inline-images"),
];
