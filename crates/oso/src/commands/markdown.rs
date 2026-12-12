//! Markdown mode's editing commands (ADR 0286): motion by headings, aligning a table, and
//! editing a fenced code block in a buffer of its own.
//! `M-RET` and the inline images are `indent`'s and `inline_images`' (ADR 0115, ADR 0246).
//!
//! Must not depend on: `bindings`, threads or files.

pub(crate) mod code_block;
pub(crate) mod heading;
pub(crate) mod table;
