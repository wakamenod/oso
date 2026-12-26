//! Keys of the runs of a project's builds and tests (ADR 0361): Emacs's `C-x p c` and `` C-x ` ``
//! everywhere, beside the menu on `C-c c`, and a run's buffer's own, above the global ones, as in
//! Emacs's compilation buffer.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, everywhere.
pub const BINDINGS: &[(&str, &str)] = &[("C-x p c", "compile"), ("C-x `", "next-error")];

/// Key sequences and the commands they run, in `*run: NAME*`.
pub const RUN: &[(&str, &str)] = &[
    ("n", "compilation-next-error"),
    ("p", "compilation-previous-error"),
    ("RET", "compile-goto-error"),
    ("g", "recompile"),
    ("C-c C-k", "kill-compilation"),
    ("q", "quit-window"),
];
