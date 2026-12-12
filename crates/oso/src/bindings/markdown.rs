//! Markdown's own key bindings (ADR 0115), in a keymap above the global one in a Markdown buffer:
//! `M-RET` starts a new list item, `C-c C-x C-i` shows the pictures images name (ADR 0246), and
//! `C-c C-n`, `C-c C-p`, `C-c C-f`, `C-c C-b` and `C-c C-u` go by headings, and `C-c C-c` aligns
//! the table at point (ADR 0286).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in a Markdown buffer only.
pub const MARKDOWN: &[(&str, &str)] = &[
    ("M-RET", "markdown-insert-list-item"),
    ("C-c C-x C-i", "markdown-toggle-inline-images"),
    ("C-c C-n", "markdown-outline-next"),
    ("C-c C-p", "markdown-outline-previous"),
    ("C-c C-f", "markdown-outline-next-same-level"),
    ("C-c C-b", "markdown-outline-previous-same-level"),
    ("C-c C-u", "markdown-outline-up"),
    ("C-c C-c", "markdown-table-align"),
];
