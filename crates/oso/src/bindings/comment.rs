//! Default key bindings of the comment commands, Emacs's own (ADR 0224). `comment-region`,
//! `uncomment-region` and `comment-kill` have no key of their own, as in Emacs; `C-u M-;` kills a
//! comment.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run.
pub const BINDINGS: &[(&str, &str)] = &[("M-;", "comment-dwim"), ("C-x C-;", "comment-line")];
