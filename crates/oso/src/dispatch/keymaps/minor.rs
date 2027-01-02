//! Which minor mode's keys are on in a buffer: a language server's, smerge-mode's, a read-only
//! version's, or those of a file that a program waits for.
//!
//! Must not depend on: the keymaps themselves.

use oso_core::buffer::{Buffer, ServerMark};

/// Whether a minor mode's keys are on in `buffer`, which hosts no session.
pub(super) fn minor_mode_on(buffer: &Buffer) -> bool {
    lsp_on(buffer) || buffer.smerge() || is_version(buffer) || is_waited(buffer)
}

/// Whether a program waits for the file (ADR 0394). Its keys take the place of any other minor
/// mode's: `C-c C-c` must not mean something else there.
pub(super) fn is_waited(buffer: &Buffer) -> bool {
    buffer.waited_by().is_some()
}

/// Whether `buffer` is a version of a file shown read-only, as a review's side is: a buffer of
/// oso's own highlighted as its language's mode says, which no server follows (ADR 0321). A
/// library's class whose server runs has that server's keys instead (ADR 0356).
pub(super) fn is_version(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.can_highlight() && !buffer.is_table_list() && !lsp_on(buffer)
}

/// Whether the `lsp` layer is on in `buffer`: a server follows it, open with it, as the
/// modeline's `lsp` says, and has not stopped for the session; one that waits to start again
/// after a crash keeps it (ADR 0138).
pub(super) fn lsp_on(buffer: &Buffer) -> bool {
    buffer
        .server()
        .is_some_and(|mark| mark != ServerMark::Stopped)
}
