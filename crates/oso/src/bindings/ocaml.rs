//! OCaml's own key (ADR 0378), in a keymap above the global one in an OCaml buffer. In a session's
//! buffers `C-c C-a` is another command, and none of those is in OCaml mode.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in an OCaml buffer only.
pub const KEYS: &[(&str, &str)] = &[("C-c C-a", "ocaml-find-alternate-file")];
