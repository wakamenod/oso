//! Default key bindings of the session commands (ADR 0033, ADR 0034).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run. `C-c C-j` goes to what an agent asks the person, which
/// `C-g` puts off (ADR 0315); a native session's transcript and composer, and a terminal, bind it
/// their own way.
pub const BINDINGS: &[(&str, &str)] = &[
    ("C-g", "keyboard-quit"),
    ("C-x C-c", "save-buffers-kill-terminal"),
    ("C-c C-j", "request-go"),
];
