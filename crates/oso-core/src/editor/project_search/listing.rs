//! Taking a search of a project's files, or of a file's lines, out of its prompt, to list what it
//! finds in a buffer (ADR 0368).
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
use crate::editor::results::{ListOf, ListedFile, ListedPlaces, PlacesKind};
use crate::project::LineQuery;

/// A search taken out of its prompt.
pub(in crate::editor) struct Listed {
    pub(in crate::editor) root: PathBuf,
    pub(in crate::editor) name: String,
    /// What was typed, by which diagnostics listed again are narrowed too: `None` if it came from a
    /// buffer that may hold secrets.
    pub(in crate::editor) input: Option<String>,
    pub(in crate::editor) query: Arc<LineQuery>,
    /// The open file searched, in a list of one file's lines.
    pub(in crate::editor) file: Option<ListedFile>,
    /// Places, which are read and not searched for.
    pub(in crate::editor) places: Option<ListedPlaces>,
}

impl Listed {
    /// `places` at `root`, narrowed by `input`, which were found with no search.
    pub(in crate::editor) fn of_places(
        root: PathBuf,
        input: Option<String>,
        places: ListedPlaces,
    ) -> Self {
        let name = root.file_name().unwrap_or(root.as_os_str());
        Self {
            name: name.to_string_lossy().into_owned(),
            root,
            input,
            query: Arc::new(LineQuery::parse("")),
            file: None,
            places: Some(places),
        }
    }
}

impl Editor {
    /// Whether the innermost prompt searches a project's files, rather than conversations or a
    /// buffer's lines.
    pub fn searches_files(&self) -> bool {
        self.searches_project() && matches!(self.project_search.source, Source::Files)
    }

    /// What a list of the innermost prompt's search is of: a project's root, or a file's directory
    /// and name, or a language server's root and what its places are.
    pub(in crate::editor) fn searched(&self) -> Option<(&Path, ListOf<'_>)> {
        if let Some((root, kind)) = self.places_shown() {
            return Some((root, ListOf::Places(kind)));
        }
        if self.searches_files() {
            return Some((self.project_search.root.as_path(), ListOf::Project));
        }
        let lines = (self.project_search.source.lines()).filter(|_| self.searches_lines())?;
        let path = self.buffer(lines.buffer)?.path()?;
        Some((path.parent()?, ListOf::File(path.file_name()?.to_str()?)))
    }

    /// Closes the innermost prompt, which searches a project's files or a file's lines, and gives
    /// its search. What was typed is recorded, unless the selected row is of a file that may hold
    /// secrets.
    ///
    /// # Errors
    ///
    /// Why there is none to give: the prompt stays.
    pub(in crate::editor) fn take_listed_search(&mut self) -> Result<Listed, &'static str> {
        if self.may_list_places() {
            return self.take_listed_places();
        }
        let lines = (self.project_search.source.lines()).map(|lines| lines.buffer);
        let of_file = match lines.filter(|_| self.searches_lines()) {
            Some(id) => Some(self.file_to_list(id)?),
            None if self.searches_files() => None,
            None => return Err("No search of files or of a buffer's lines to list"),
        };
        // What was typed last is searched for.
        self.search_input_changed();
        let search = &self.project_search;
        let query = search.query.clone();
        // With nothing typed, a file's lines are all listed, as the prompt shows them.
        let query = if of_file.is_some() {
            (query.filter(|query| !query.is_too_long()))
                .ok_or("Too much was typed to search for")?
        } else {
            (query.filter(|query| query.starts())).ok_or("Type two characters to search for")?
        };
        let (root, name, file) = match of_file {
            Some((root, name, file)) => (root, name, Some(file)),
            None => (search.root.clone(), search.name.clone(), None),
        };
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
            file,
            places: None,
        })
    }

    /// The same for the innermost prompt's places. Nothing is recorded.
    fn take_listed_places(&mut self) -> Result<Listed, &'static str> {
        // What was typed last is matched.
        self.match_completion();
        let (root, kind) = self.places_shown().ok_or("No places to list")?;
        let places = self.places_to_list(root, kind)?;
        let root = root.to_path_buf();
        let typed = (self.prompts.last())
            .and_then(|prompt| self.buffer(prompt.buffer))
            .filter(|typed| kind == PlacesKind::Diagnostics && !typed.is_secret());
        let typed = typed.map(|typed| typed.text().to_string());
        self.close_innermost();
        Ok(Listed::of_places(root, typed, places))
    }
}
