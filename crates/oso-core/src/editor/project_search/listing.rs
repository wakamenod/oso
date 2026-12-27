//! Taking a project's search out of its prompt, to list what it finds in a buffer (ADR 0368).
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or I/O.
//!
//! The prompt closes with no answer, so its command does not run. Its input goes in its history
//! by the rules of an answer's.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::Source;
use crate::buffer::Buffer;
use crate::editor::Editor;
use crate::project::LineQuery;

/// A search taken out of its prompt.
pub(in crate::editor) struct Listed {
    pub(in crate::editor) root: PathBuf,
    pub(in crate::editor) name: String,
    /// What was typed: `None` if it came from a buffer that may hold secrets.
    pub(in crate::editor) input: Option<String>,
    pub(in crate::editor) query: Arc<LineQuery>,
}

impl Editor {
    /// Whether the innermost prompt searches a project's files, rather than conversations or a
    /// buffer's lines.
    pub fn searches_files(&self) -> bool {
        self.searches_project() && matches!(self.project_search.source, Source::Files)
    }

    /// The root of the project the innermost prompt searches the files of.
    pub(in crate::editor) fn searched_root(&self) -> Option<&Path> {
        (self.searches_files()).then_some(self.project_search.root.as_path())
    }

    /// Closes the innermost prompt, which searches a project's files, and gives its search. What
    /// was typed is recorded, unless the selected row is of a file that may hold secrets.
    ///
    /// # Errors
    ///
    /// Why there is none to give: the prompt stays.
    pub(in crate::editor) fn take_listed_search(&mut self) -> Result<Listed, &'static str> {
        if !self.searches_files() {
            return Err("No search of a project's files to list");
        }
        // What was typed last is searched for.
        self.search_input_changed();
        let search = &self.project_search;
        let query = (search.query.clone())
            .filter(|query| query.starts())
            .ok_or("Type two characters to search for")?;
        let (root, name) = (search.root.clone(), search.name.clone());
        let typed = search.input.clone().flatten().unwrap_or_default();
        let typed = typed.trim().to_owned();
        let prompt = self.prompts.last().ok_or("No prompt is open")?;
        let of_secret = prompt
            .candidates()
            .and_then(crate::complete::Candidates::selected_item)
            .and_then(|item| search.places.get(item))
            .is_some_and(super::Place::secret);
        let from_secret = self.buffer(prompt.buffer).is_some_and(Buffer::is_secret);
        let around = prompt.around_secret || self.shows_secret();
        let records = !of_secret && !from_secret && !around && !prompt.from_socket;
        let closed = self.close_innermost();
        if records && let Some(history) = closed.as_ref().and_then(|prompt| prompt.history_name()) {
            self.histories.record(history, &typed);
        }
        Ok(Listed {
            root,
            name,
            input: (!from_secret).then_some(typed),
            query,
        })
    }
}
