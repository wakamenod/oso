//! What a save's reindent and its whitespace cleanup did before its job is queued (ADR 0113, ADR
//! 0216), and whether the cleanup still waits for a scan.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.

use std::ops::Range;

use crate::buffer::ContentId;

/// Where a buffer's undo history stands, as [`Buffer::undo_mark`] gives it.
pub(in crate::editor) type UndoMark = (ContentId, u64);

/// What a save changed before its cleanup.
#[derive(Clone, Copy, Debug)]
pub(in crate::editor) struct Reindented {
    /// The undo state before it, whose step the cleanup joins.
    pub(in crate::editor) before: UndoMark,
    /// How many lines have another indentation now.
    pub(in crate::editor) lines: usize,
}

/// What a save's job takes from the cleanup before it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::editor) struct Cleaned {
    /// The whitespace cursors kept, which stays edited once a save takes the text.
    pub(in crate::editor) kept: Vec<Range<usize>>,
    /// How many lines the save reindented, for what it says once it has written.
    pub(in crate::editor) reindented: usize,
}

/// Whether a cleanup is done, or waits for a scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::editor) enum Trimmed {
    /// Done: whether it changed the text, and what the save's job takes.
    Done {
        changed: bool,
        cleaned: Cleaned,
    },
    Waiting,
}

impl Trimmed {
    pub(in crate::editor) const NOTHING: Self = Self::Done {
        changed: false,
        cleaned: Cleaned {
            kept: Vec::new(),
            reindented: 0,
        },
    };
}
