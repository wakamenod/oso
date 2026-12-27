//! The lists of a search's results (ADR 0368): the searches they asked for, their pages, and
//! showing a line's place in another window.
//!
//! Must not depend on: key presses or how a frame is drawn. The project is searched on the
//! searching threads, never here, and nothing here logs what they found.

use oso_core::editor::ResultVisit;

mod applying;

pub(super) use applying::{ApplyStep, Applying};

use super::App;
use crate::grep::ResultsFound;

impl App {
    /// After an event: starts the searches the lists asked for, and shows the places `C-o` did.
    pub(super) fn sync_results(&mut self) {
        for search in self.editor.take_results_searches() {
            self.grep.list(search);
        }
        for place in self.editor.take_result_shows() {
            self.show_result(place);
        }
        self.sync_applying();
    }

    /// A list's search ended: the list shows its page, if it is still its newest.
    pub(super) fn results_found(&mut self, found: ResultsFound) {
        (self.editor).results_found(found.buffer, found.generation, found.page);
        self.request_redraw();
    }

    /// Shows `place` in another window, splitting the frame if it has one, the list's window
    /// staying selected.
    fn show_result(&mut self, place: ResultVisit) {
        let here = self.editor.tiled().0.id();
        if let Err(error) =
            (self.editor).other_or_split_below(|_, window| window.docked().is_none(), true)
        {
            return self.editor.error(error.to_string());
        }
        (self.editor).request_visit_at(
            place.path,
            oso_core::load::UNASKED,
            place.line,
            place.column,
        );
        self.serve_files();
        self.editor.select_window(here);
        self.request_redraw();
    }
}
