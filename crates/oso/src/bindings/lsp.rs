//! The `lsp` minor mode's key bindings (ADR 0138, Keys in buffers a server follows), in a keymap
//! above the major mode's in each buffer a language server follows, as Eglot's minor mode map:
//! `M-g d` lists the project's diagnostics, as `consult-flymake` (step 6b); `M-g n` and `M-g p` go
//! by them everywhere, or by a failed run's errors (`bindings::runs`, ADR 0361); `M-.` goes to a
//! definition, `M-?` lists the references (step 8b), and `M-,` and `C-M-,` go back and forward,
//! as the author's xref keys there, and in every other buffer while the window keeps a place
//! that way ([`BACK`], [`FORWARD`]), so `M-,` is `previous-buffer` only where neither is (step 8); `C-M-i` completes at point (step 9), which every buffer has (ADR 0383); `C-c C-d` and `C-h .` describe what is
//! at point in a float, which `C-v` and `M-v` scroll (step 10); and `C-c C-r` lists the code
//! actions of the region or point, as the author's `eglot-code-actions` (step 13). A rename has
//! no key, as `C-c` and a letter are the person's (step 14, Q2); `*lsp-rename*`'s are `rename`'s.
//! Nor has `lsp-format-buffer`, for the same reason (ADR 0192, step 5, Q13).
//! A version of a file shown read-only, as a review's side, which no server follows, keeps `M-.`
//! and `M-?` alone, so that they say why nothing is found there rather than that they are
//! undefined (ADR 0321, "A tied worktree's file").
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in a buffer a server follows only.
pub const LSP: &[(&str, &str)] = &[
    ("M-g d", "lsp-diagnostics"),
    ("M-.", "lsp-find-definition"),
    ("M-?", "lsp-find-references"),
    ("M-,", "lsp-go-back"),
    ("C-M-,", "lsp-go-forward"),
    ("C-M-i", "completion-at-point"),
    ("C-c C-d", "lsp-describe-at-point"),
    ("C-h .", "lsp-describe-at-point"),
    ("C-c C-r", "lsp-code-actions"),
];

/// The key back while the selected window keeps a place that a jump left, in any buffer but a terminal, over the
/// global `M-,` and below the user's own (ADR 0088).
pub const BACK: &[(&str, &str)] = &[("M-,", "lsp-go-back")];
/// The one forward again, while it keeps a place that `M-,` left.
pub const FORWARD: &[(&str, &str)] = &[("C-M-,", "lsp-go-forward")];

/// The keys of a version of a file shown read-only, which no server follows: the server says why
/// it finds nothing there.
pub const VERSION: &[(&str, &str)] = &[
    ("M-.", "lsp-find-definition"),
    ("M-?", "lsp-find-references"),
];

/// The keys of a server's description at point while it shows, in place of the layer of
/// `C-x TAB`: any other key closes it and does what it always does (step 10).
pub const HOVER: &[(&str, &str)] = &[
    ("C-v", "lsp-describe-scroll-up"),
    ("M-v", "lsp-describe-scroll-down"),
    ("C-g", "lsp-describe-close"),
];
