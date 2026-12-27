//! A project's lines for `project-search` (ADR 0114): the search its prompt asked for, started on
//! the searching thread, and the rows the search sends, handed to the editor; and the read of
//! the selected row's file for the preview, and what it found.
//!
//! Must not depend on: key presses or how a frame is drawn. The project is searched on the
//! searching threads, never here, and nothing here logs what they found.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use super::{App, Loop, UserEvent, Waker};
use crate::grep::{Found, FoundLines, Grep, LineSearcher, Previewed, Previewer, ResultsFound};

/// Where a root leads, as the loader resolves a path: a root nobody can resolve is none.
pub(in crate::app) fn leads(root: &Path) -> Option<Vec<PathBuf>> {
    match crate::loader::resolve(root) {
        crate::loader::Resolved::Paths(paths) => Some(paths),
        crate::loader::Resolved::Unknown(_) => None,
    }
}

/// The searcher for the app, waking the event loop with [`UserEvent::Grepped`], and with
/// [`UserEvent::LinesFound`] for a buffer's lines and [`UserEvent::ResultsFound`] for a list's.
pub(super) fn grep(waker: &Waker) -> Grep {
    let lines = line_searcher(waker);
    let results = Mutex::new(waker.clone());
    let waker = Mutex::new(waker.clone());
    Grep::new(super::home(), leads, move |found| {
        waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(UserEvent::Grepped(found))
    })
    .with_lines(lines)
    .with_results(crate::loader::stamp_of, move |found: ResultsFound| {
        results
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(UserEvent::ResultsFound(Box::new(found)))
    })
}

/// The searcher of a buffer's lines for the app, waking the event loop with
/// [`UserEvent::LinesFound`] (ADR 0154).
fn line_searcher(waker: &Waker) -> LineSearcher {
    let waker = Mutex::new(waker.clone());
    LineSearcher::new(move |found| {
        waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(UserEvent::LinesFound(found))
    })
}

/// The preview's reader for the app, waking the event loop with [`UserEvent::Previewed`].
pub(super) fn previewer(waker: &Waker) -> Previewer {
    let waker = Mutex::new(waker.clone());
    Previewer::new(super::home(), leads, move |read| {
        waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(UserEvent::Previewed(read))
    })
}

impl App {
    /// Starts the search a project's search prompt asked for, if any. The one before it, if one
    /// runs, has been stopped.
    pub(super) fn start_project_search(&mut self) {
        if let Some(request) = self.editor.take_search_request() {
            self.grep.search(request);
        }
        // A search of a buffer's lines, in the same prompt (ADR 0154).
        if let Some(request) = self.editor.take_line_search_request() {
            self.grep.search_lines(request);
        }
        // A search of conversations, in the same prompt (ADR 0145).
        self.start_conversation_search();
    }

    /// A search of a buffer's lines sent rows: the prompt takes them in, if the search is still
    /// its newest.
    pub(super) fn lines_found(&mut self, event_loop: &Loop<'_>, found: FoundLines) {
        self.editor
            .lines_found(found.generation, found.rows, found.end);
        self.start_completions(event_loop);
        self.request_redraw();
    }

    /// A search sent rows: the prompt takes them in, if the search is still its newest, and
    /// many rows of an older one are left to the worker to free.
    pub(super) fn grepped(&mut self, event_loop: &Loop<'_>, found: Found) {
        self.editor
            .rows_found(found.generation, found.rows, found.end);
        self.start_completions(event_loop);
        self.request_redraw();
    }

    /// Starts the read the preview of a search's selected row asks for, if any. The one before
    /// it, if one runs, has been stopped.
    pub(super) fn start_preview_read(&mut self) {
        if let Some(request) = self.editor.take_preview_request() {
            self.previewer.read(request);
        }
        self.start_conversation_search();
    }

    /// The preview's read came: the editor shows it, if it is still the newest.
    pub(super) fn previewed(&mut self, read: Previewed) {
        self.editor.preview_read(read.generation, read.read);
        self.request_redraw();
    }
}
