//! Default key bindings of the commands of projects (ADR 0033, ADR 0114), with projectile's
//! `C-c p p` and `C-c p f` (ADR 0197).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run.
pub const BINDINGS: &[(&str, &str)] = &[
    ("C-x p f", "project-find-file"),
    ("C-x p g", "project-search"),
    ("M-s r", "project-search"),
    ("C-c p p", "project-switch-project"),
    ("C-c p f", "project-find-file"),
];
