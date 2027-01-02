//! The files the command line names as oso starts (ADR 0394): the first shows, the others open
//! behind it, and each goes to its place once its text came.
//!
//! Must not depend on: how a command line is written, or the loader's threads.

use std::collections::HashSet;
use std::path::PathBuf;

use oso_core::buffer::BufferId;

use super::App;
use crate::arguments::Place;
use crate::loader;

impl App {
    /// Visits `files`, each at its place if it has one, and shows the first in the selected
    /// window. Each has a buffer named after it at once, read-only, which fills in as a
    /// background thread loads it. Nothing in a file is run (security.md, T1).
    pub fn open_files(&mut self, files: Vec<(PathBuf, Option<Place>)>) {
        self.open_named(files, true);
    }

    /// [`App::open_files`], or with no `show` in buffers alone, which the person goes to.
    pub(in crate::app) fn open_named(&mut self, files: Vec<(PathBuf, Option<Place>)>, show: bool) {
        let mut opened = Vec::new();
        let mut named = HashSet::new();
        for (path, place) in files {
            // A file named twice opens once, at the first place: also one that is not there yet,
            // whose two buffers nothing could tell for one file.
            if !named.insert(std::path::absolute(&path).unwrap_or_else(|_| path.clone())) {
                continue;
            }
            let path = std::path::absolute(&path).unwrap_or(path);
            // One that is open already is shown as it is, and goes to the place.
            let open = (self.editor.buffers())
                .find(|(_, buffer)| buffer.path() == Some(&path) && !buffer.agent_pending())
                .map(|(buffer, _)| buffer);
            let Some(buffer) = open.or_else(|| self.visit(path, loader::UNASKED)) else {
                continue;
            };
            let place = place.map(|Place { line, column }| (line, column.saturating_sub(1)));
            self.editor.go_once_shown(buffer, place);
            opened.push(buffer);
        }
        let behind = opened.iter().skip(usize::from(show));
        for load in &mut self.loads {
            load.behind |= behind.clone().any(|buffer| *buffer == load.handle.buffer());
        }
        // The first last, so that it shows and `C-x b` gives the others in their order.
        for buffer in opened.into_iter().rev() {
            if show {
                self.editor.show(buffer);
            }
            if self
                .editor
                .buffer(buffer)
                .is_some_and(|buffer| buffer.loading().is_some())
            {
                self.await_recent(buffer, false);
            }
        }
        self.request_redraw();
    }

    /// Whether `buffer` loads as one of the files behind the first: a directory among them is
    /// not listed, as that would take the first one's window.
    pub(super) fn opened_behind(&self, buffer: BufferId) -> bool {
        (self.loads.iter()).any(|load| load.behind && load.handle.buffer() == buffer)
    }
}
