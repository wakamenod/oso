//! The keys of a float that shows a buffer, below its buffer's mode keys (ADR 0193): `q` and
//! `C-g` close it, `C-v`, `SPC`, `M-v` and `DEL` scroll it, and `M-w` copies the region a drag
//! selected in it (ADR 0269). Any other key closes it and does what it does in the window
//! beneath.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, while a buffer float shows.
pub const BUFFER_FLOAT: &[(&str, &str)] = &[
    ("q", "buffer-float-close"),
    ("C-g", "buffer-float-close"),
    ("C-v", "scroll-up-command"),
    ("SPC", "scroll-up-command"),
    ("M-v", "scroll-down-command"),
    ("DEL", "scroll-down-command"),
    ("M-w", "kill-ring-save"),
];
