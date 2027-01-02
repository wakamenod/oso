//! Which internal buffers a person lists and kills as their own.
//!
//! Must not depend on: `command` or `keymap`, threads or files; this reads a buffer alone.

use super::super::{git, listings};
use crate::buffer::{Buffer, Mode};

/// Whether `buffer`, though internal, is listed and killed as a person's buffer is: a directory's
/// listing (ADR 0134), a git status, log, graph or pull request (ADR 0127) or an annotation (ADR
/// 0209), as Emacs's dired, magit and `vc-annotate` buffers are, a rename's preview (ADR 0138),
/// what a session's move waits for, whose kill cancels it (ADR 0151), a native session's (ADR
/// 0165), a web page's text (ADR 0206, B4c), `*Tangle*` (ADR 0228), or a PDF's outline (ADR 0231,
/// step 5d) or its occur list (step 6c), as pdf-tools' are, or a Flutter run's log (ADR 0343), a
/// device's picture (ADR 0357), a file's previews (ADR 0360), a run's output or its failed tests (ADR 0361) or a list
/// of search results (ADR 0368).
pub(in crate::editor) fn kept_as_users(buffer: &Buffer) -> bool {
    let kept = [
        Mode::GitDiscarded,
        Mode::RenamePreview,
        Mode::SessionMove,
        Mode::PageText,
        Mode::Tangle,
        Mode::PdfOutline,
        Mode::PdfOccur,
        Mode::SearchResults,
        Mode::ShellOutput,
        Mode::Run,
        Mode::Tests,
        Mode::FlutterLog,
        Mode::DebugOutput,
        Mode::Debug,
        Mode::Device,
        Mode::Previews,
    ];
    buffer.is_table_list()
        || listings::is_listing(buffer)
        || git::is_git_status(buffer)
        || git::is_git_log(buffer)
        || git::is_git_graph(buffer)
        || git::is_git_blame(buffer)
        || git::is_git_pr(buffer)
        || git::is_git_issue(buffer)
        || (buffer.is_internal() && kept.contains(&buffer.mode()))
        || buffer.is_native_session()
}
