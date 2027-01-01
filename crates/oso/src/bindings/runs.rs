//! Keys of the runs of a project's builds and tests (ADR 0361): Emacs's `C-x p c` and `` C-x ` ``
//! everywhere, with `M-g n` and `M-g p`, which go by a failed run's errors, else by the
//! diagnostics (ADR 0190), beside the menu on `C-c c`, and a run's buffer's own, above the global ones, as in
//! Emacs's compilation buffer.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, everywhere.
pub const BINDINGS: &[(&str, &str)] = &[
    ("C-x p c", "compile"),
    ("C-x `", "next-error"),
    ("M-g n", "next-error-or-diagnostic"),
    ("M-g M-n", "next-error-or-diagnostic"),
    ("M-g p", "previous-error-or-diagnostic"),
    ("M-g M-p", "previous-error-or-diagnostic"),
];

/// Key sequences and the commands they run, in `*run: NAME*` and `*tests: NAME*`.
pub const RUN: &[(&str, &str)] = &[
    ("n", "compilation-next-error"),
    ("p", "compilation-previous-error"),
    ("RET", "compile-goto-error"),
    ("o", "run-toggle-output"),
    ("m", "run-send"),
    ("g", "recompile"),
    ("C-c C-k", "kill-compilation"),
    ("q", "quit-window"),
];
