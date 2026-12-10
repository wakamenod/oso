//! Shell commands' keys (ADR 0261): `M-!` and `M-&` everywhere, as Emacs binds them, and an
//! output buffer's own, above the global ones: `q` quits its window and `C-c C-c` interrupts
//! the command that runs there.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, everywhere.
pub const BINDINGS: &[(&str, &str)] = &[("M-!", "shell-command"), ("M-&", "async-shell-command")];

/// Key sequences and the commands they run, in `*Shell Command Output*` and
/// `*Async Shell Command*`.
pub const OUTPUT: &[(&str, &str)] = &[("q", "quit-window"), ("C-c C-c", "shell-command-interrupt")];
