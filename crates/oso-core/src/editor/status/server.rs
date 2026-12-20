//! The language server's segment of a modeline (ADR 0138): how the server that follows the buffer
//! does, and the counts of what it reported.
//!
//! Must not depend on: the host's window, threads or I/O; it reads the buffer.

use std::fmt::Write;

use super::{GAP, ServerFace, Status};
use crate::buffer::{Buffer, ServerMark};

/// `lsp`, `lsp 34%` or `lsp!` for the server that follows the buffer into `status.lsp`, and
/// the counts that are not zero and the gap after them into `status.lsp_counts` (` E2 W5  `),
/// or nothing in both, with how the state is drawn and the counts (ADR 0138).
pub(super) fn push_server(status: &mut Status, buffer: &Buffer) {
    let (out, text) = (&mut status.lsp, &mut status.lsp_counts);
    out.clear();
    text.clear();
    let counts = buffer
        .diagnostics()
        .map(crate::diagnostic::Diagnostics::counts)
        .unwrap_or_default();
    status.counts = counts;
    let Some(mark) = buffer.server() else {
        (status.lsp_face, status.count_starts) = (ServerFace::Dim, [0, 0]);
        return;
    };
    match mark {
        ServerMark::Starting => out.push_str("lsp"),
        ServerMark::Ready | ServerMark::Working(None) => out.push_str("lsp"),
        ServerMark::Working(Some(percent)) => {
            let _ = write!(out, "lsp {percent}%");
        }
        ServerMark::Stopped => out.push_str("lsp!"),
    }
    let mut starts = [0; 2];
    for (index, (letter, count)) in [
        ('E', counts.errors),
        ('W', counts.warnings),
        ('I', counts.information),
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(start) = index.checked_sub(1).and_then(|at| starts.get_mut(at)) {
            *start = text.len();
        }
        if count > 0 {
            let _ = write!(text, " {letter}{count}");
        }
    }
    text.push_str(GAP);
    status.lsp_face = match mark {
        ServerMark::Starting => ServerFace::Dim,
        ServerMark::Ready | ServerMark::Working(_) => ServerFace::Plain,
        ServerMark::Stopped => ServerFace::Warning,
    };
    status.count_starts = starts;
}
