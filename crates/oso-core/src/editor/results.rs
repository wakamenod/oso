//! The lists of a search's results (ADR 0368): the buffer each is in, the search the host runs
//! for it, and going from its lines to their places.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or I/O; the host searches,
//! builds the page (`results/page.rs`) and hands it over.
//!
//! - A project has one list, `*search: NAME*`, which a later search of it writes again, and so has a
//!   file whose open buffer's lines were searched (`results/file.rs`). A language server's root has
//!   one for each kind of its places, `*references: NAME*`, and so has a project's diagnostics and a
//!   run's errors (`results/places.rs`).
//! - A list is read-only and withheld from agents, as it holds the text of files the person
//!   searched.
//! - Its lines can be edited (`results/editing.rs`); it takes no page meanwhile.
//! - A search has a generation; the host stops one a newer one, or the list's end, took the place
//!   of, and a page that comes late is dropped.
//! - A file open with unsaved edits is searched as its buffer has it, so its text goes with the
//!   request, shared.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::Editor;
use super::project_search::Listed;
use crate::buffer::{BufferId, Mode};
use crate::display_map::TabWidth;
use crate::load::{Reloaded, decode_all};
use crate::motion::cluster_start;
use crate::project::LineQuery;
use crate::rope::Rope;
use crate::selection::{Selection, SelectionSet};
use crate::syntax::Highlights;
pub use applying::{
    PlacedFile, ResultOutcome, ResultsApplied, ResultsApply, ResultsChanged, ResultsFile,
    ResultsRequest, ResultsTarget,
};
pub use editing::GiveBack;
pub use file::{ListedFile, ListedText};
pub use page::{
    ListedMessage, MAX_RESULT_LINE, MAX_RESULTS_TEXT, ResultLine, ResultSource, ResultsHeading,
    ResultsPage,
};
use page::{ResultPlace, Rows, counted};
pub use place::{LineHash, LineHasher, Neighbours};
pub(super) use places::PlaceHit;
pub use places::{ListedPlaces, PlacesKind, PlacesOfFile, WithheldFile};
use taking_back::Applied;
pub use taking_back::ResultsTakeBack;

mod applying;
mod editing;
mod file;
mod page;
mod place;
mod places;
mod taking_back;

/// A file open with edits not saved, as a search reads it: its real place, links followed, or its
/// path if that is not known; its buffer and the revision of its text; its text; and whether it may
/// hold secrets.
#[derive(Clone)]
pub struct UnsavedText {
    pub place: PathBuf,
    pub buffer: BufferId,
    pub revision: u64,
    pub text: Rope,
    pub secret: bool,
}

/// A search the host should run for a list, whose page [`Editor::results_found`] takes. `Debug`
/// gives its generation only.
pub struct ResultsSearch {
    pub buffer: BufferId,
    pub generation: u64,
    /// The list's newest search's generation: the host stops once it is another.
    pub live: Arc<AtomicU64>,
    pub root: PathBuf,
    /// The project's name, or the file's.
    pub name: String,
    /// What was typed, if it may show.
    pub input: Option<String>,
    pub query: Arc<LineQuery>,
    /// The one text to search, in place of the files under `root`: an open file's, for a list of its
    /// lines.
    pub file: Option<ListedText>,
    /// The lines to read, in place of a search: those at a language server's places, or a run's.
    pub places: Option<ListedPlaces>,
    pub unsaved: Vec<UnsavedText>,
    /// Hashes the lines around each one found.
    pub hasher: LineHasher,
}

impl std::fmt::Debug for ResultsSearch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultsSearch")
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

/// Where a line of a list leads: the file, the line from 1 and the column in characters.
#[derive(Clone, PartialEq, Eq)]
pub struct ResultVisit {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
}

impl std::fmt::Debug for ResultVisit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultVisit").finish_non_exhaustive()
    }
}

/// The lists, and what they ask of the host.
#[derive(Default)]
pub(super) struct Results {
    lists: Vec<List>,
    searches: Vec<ResultsSearch>,
    /// The places `C-o` asked to show in another window.
    shows: Vec<ResultVisit>,
    /// What the commands of an apply asked.
    requests: Vec<ResultsRequest>,
    hasher: LineHasher,
    /// The list that waits for its diagnostics again, and the request they answer.
    again: Option<(BufferId, u64)>,
}

struct List {
    buffer: BufferId,
    /// The project's, or the directory of `file`.
    root: PathBuf,
    /// The project's name, or the file's in `root`.
    name: String,
    /// The one file it lists the lines of, if it is not a project's.
    file: Option<ListedFile>,
    /// What it lists, if that is places.
    places: Option<PlacesKind>,
    input: Option<String>,
    query: Arc<LineQuery>,
    live: Arc<AtomicU64>,
    rows: Arc<Rows>,
    /// Whether a page came yet.
    filled: bool,
    /// The text and highlights of the page that came last, shared with the buffer until it is
    /// edited, to put back.
    found: Option<(Reloaded, Highlights)>,
    /// What its last apply changed, until the list is made anew.
    applied: Applied,
}

/// What a list under a root is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ListOf<'a> {
    Project,
    /// The lines of the file of this name.
    File(&'a str),
    Places(PlacesKind),
}

impl List {
    /// Whether it is the list of `of` at `root`.
    fn is_of(&self, root: &std::path::Path, of: ListOf<'_>) -> bool {
        let ours = match (self.places, &self.file) {
            (Some(kind), _) => ListOf::Places(kind),
            (None, Some(_)) => ListOf::File(&self.name),
            (None, None) => ListOf::Project,
        };
        self.root == root && ours == of
    }
}

impl Drop for List {
    /// Its search stops.
    fn drop(&mut self) {
        self.live.fetch_add(1, Ordering::Relaxed);
    }
}

impl Editor {
    /// Closes the innermost prompt, which searches a project's files or an open file's lines, or
    /// shows a language server's places, and lists what it finds in the project's, the file's or the
    /// places' list, shown in the selected window. The host is asked to read again, for whole lines.
    ///
    /// # Errors
    ///
    /// Why nothing is listed, to say; the prompt stays.
    pub fn list_search_results(&mut self) -> Result<(), &'static str> {
        // Changes typed in its list stay, and the prompt too.
        let edited = (self.searched()).and_then(|(root, of)| self.results_of(root, of));
        if edited.is_some_and(|buffer| self.results_differ(buffer)) {
            return Err(editing::EDITED);
        }
        let listed = self.take_listed_search()?;
        if let Some(buffer) = edited {
            self.stop_results_editing(buffer);
        }
        self.open_results(listed);
        Ok(())
    }

    /// Shows a list of `places` at `root` in a buffer, in place of the same list's rows before.
    ///
    /// # Errors
    ///
    /// The list has changes typed in it.
    pub(super) fn list_places(
        &mut self,
        root: PathBuf,
        places: ListedPlaces,
    ) -> Result<(), &'static str> {
        if let Some(buffer) = self.results_of(&root, ListOf::Places(places.kind)) {
            if self.results_differ(buffer) {
                return Err(editing::EDITED);
            }
            self.stop_results_editing(buffer);
        }
        self.open_results(Listed::of_places(root, None, places));
        Ok(())
    }

    /// Shows the list of `listed` in the selected window, and asks the host to fill it.
    fn open_results(&mut self, listed: Listed) {
        self.forget_killed_results();
        let kind = listed.places.as_ref().map(|places| places.kind);
        let of = match (kind, &listed.file) {
            (Some(kind), _) => ListOf::Places(kind),
            (None, Some(_)) => ListOf::File(&listed.name),
            (None, None) => ListOf::Project,
        };
        let old = (self.results.lists.iter_mut()).find(|list| list.is_of(&listed.root, of));
        let buffer = if let Some(list) = old {
            // Its generations go on, so that a page of the search before is not taken for this
            // one's.
            list.name = listed.name;
            list.input = listed.input;
            list.query = listed.query;
            list.file = listed.file;
            list.filled = false;
            let old = (std::mem::take(&mut list.rows), list.found.take());
            let buffer = list.buffer;
            self.free_on_the_worker(Box::new(old));
            buffer
        } else {
            let buffer =
                self.add_results_buffer(kind.map_or("search", PlacesKind::listed_as), &listed.name);
            self.results.lists.push(List {
                buffer,
                root: listed.root,
                name: listed.name,
                input: listed.input,
                query: listed.query,
                file: listed.file,
                places: kind,
                live: Arc::default(),
                rows: Arc::default(),
                filled: false,
                found: None,
                applied: Applied::default(),
            });
            buffer
        };
        let searching = "Searching…";
        let faces = Highlights::new(searching.len());
        let text = decode_all(searching.as_bytes(), TabWidth::default());
        let text = text.compared_with(&Rope::default());
        self.put_results_text(buffer, text, faces);
        for window in &mut self.windows {
            if window.buffer() == buffer {
                window.selections = SelectionSet::new(0);
            }
        }
        self.show(buffer);
        self.search_for_list(buffer, listed.places);
    }

    /// Adds the list of `what` of the project or file named `name`: internal, read-only, not wrapped
    /// and withheld from agents.
    fn add_results_buffer(&mut self, what: &str, name: &str) -> BufferId {
        let id = self.add_internal_buffer(format!("*{what}: {name}*"), Mode::SearchResults);
        self.set_wraps(id, false);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        id
    }

    /// Lets go of the lists whose buffer was killed, whose searches stop.
    fn forget_killed_results(&mut self) {
        let (lists, killed): (Vec<List>, Vec<List>) = std::mem::take(&mut self.results.lists)
            .into_iter()
            .partition(|list| self.buffer(list.buffer).is_some());
        self.results.lists = lists;
        if !killed.is_empty() {
            // Now, rather than when the worker frees them.
            for list in &killed {
                list.live.fetch_add(1, Ordering::Relaxed);
            }
            self.free_on_the_worker(Box::new(killed));
        }
    }

    /// Asks the host to search for the list in `buffer`, or to read its `places`, in place of any
    /// search of it that runs.
    fn search_for_list(&mut self, buffer: BufferId, places: Option<ListedPlaces>) {
        let Some(list) = self.results_list(buffer) else {
            return;
        };
        let file = list.file.as_ref().and_then(|file| {
            let open = self.buffer(file.buffer)?;
            Some(ListedText::of(&list.name, file.buffer, open))
        });
        if list.file.is_some() != file.is_some() {
            return;
        }
        // One file's text goes alone, and places have their files' texts.
        let unsaved = (file.is_none() && places.is_none()).then(|| self.unsaved_texts());
        let search = ResultsSearch {
            buffer,
            generation: list.live.fetch_add(1, Ordering::Relaxed) + 1,
            live: Arc::clone(&list.live),
            root: list.root.clone(),
            name: list.name.clone(),
            input: list.input.clone(),
            query: Arc::clone(&list.query),
            file,
            places,
            unsaved: unsaved.unwrap_or_default(),
            hasher: self.results.hasher.clone(),
        };
        if let Some(list) = (self.results.lists.iter_mut()).find(|list| list.buffer == buffer) {
            list.applied = Applied::default();
        }
        self.results.again.take_if(|(waits, _)| *waits == buffer);
        let searches = &mut self.results.searches;
        searches.retain(|other| other.buffer != buffer);
        searches.push(search);
    }

    /// The files open with edits not saved, in the project or not: its root may be spelled another
    /// way than their places, which only the host can tell.
    fn unsaved_texts(&self) -> Vec<UnsavedText> {
        self.buffers()
            .filter(|(_, buffer)| buffer.is_modified() && buffer.loading().is_none())
            .filter_map(|(id, buffer)| {
                let place = buffer
                    .baseline()
                    .map(|baseline| baseline.location.as_path());
                Some(UnsavedText {
                    place: place.or(buffer.path())?.to_path_buf(),
                    buffer: id,
                    revision: buffer.revision(),
                    text: buffer.text().clone(),
                    secret: buffer.verdict().is_withheld(),
                })
            })
            .collect()
    }

    /// The searches the host should run for lists, once.
    pub fn take_results_searches(&mut self) -> Vec<ResultsSearch> {
        self.forget_killed_results();
        std::mem::take(&mut self.results.searches)
    }

    fn results_list(&self, buffer: BufferId) -> Option<&List> {
        (self.results.lists.iter()).find(|list| list.buffer == buffer)
    }

    /// Takes in the page the search `generation` of the list in `buffer` found, unless a newer
    /// search took its place or the list was killed. The cursor of each window that shows the
    /// list goes to the first line found, or once it listed some, stays on the line it was on,
    /// or the one nearest to it in its file.
    pub fn results_found(&mut self, buffer: BufferId, generation: u64, page: ResultsPage) {
        let at = (self.results.lists.iter()).position(|list| {
            list.buffer == buffer && list.live.load(Ordering::Relaxed) == generation
        });
        let old = self.buffer(buffer).map(|buffer| buffer.text().clone());
        let (Some(at), Some(old)) = (at, old) else {
            return self.free_on_the_worker(Box::new(page));
        };
        let ResultsPage {
            text,
            highlights,
            rows,
        } = page;
        let list = &mut self.results.lists[at];
        let before = std::mem::replace(&mut list.rows, Arc::new(rows));
        let again = std::mem::replace(&mut list.filled, true);
        let text_now = text.snapshot.text.clone();
        let put_back = list.found.replace((text.clone(), highlights.clone()));
        let cursors: Vec<(usize, usize)> = (self.windows.iter().enumerate())
            .filter(|(_, window)| window.buffer() == buffer)
            .map(|(index, window)| {
                let cursor = window.selections.primary().cursor;
                let place = before.place(old.offset_to_point(cursor).row);
                let rows = &self.results.lists[at].rows;
                let target = (place.and_then(|place| rows.nearest(&text_now, &place)))
                    .or_else(|| rows.first(&text_now))
                    .unwrap_or(0);
                (index, target)
            })
            .collect();
        let (lines, files) = self.results.lists[at].rows.counts();
        self.put_results_text(buffer, text, highlights);
        for (window, target) in cursors {
            self.windows[window].selections = SelectionSet::new(target);
        }
        self.follow_buffer_windows(buffer);
        self.free_on_the_worker(Box::new((before, old, put_back)));
        if again && self.window().buffer() == buffer {
            self.message(counted(lines, files));
        }
    }

    /// Puts `text` with its `highlights` in the list in `buffer`, at O(1). What they take the place
    /// of may be large, so the worker frees it.
    fn put_results_text(&mut self, buffer: BufferId, text: Reloaded, highlights: Highlights) {
        // Held here, so that putting the new text in frees neither.
        let old = (self.buffer(buffer)).map(|old| (old.text().clone(), old.display().clone()));
        let left = self.set_internal_reloaded(buffer, text);
        let faces = self.set_internal_highlights(buffer, highlights);
        self.free_on_the_worker(Box::new((left, faces, old)));
    }

    /// Searches again for the list the selected window shows.
    ///
    /// # Errors
    ///
    /// The window shows none, its file is open no longer, or it lists a language server's places,
    /// or a run's errors, which only the server or a run can tell again.
    pub fn search_results_again(&mut self) -> Result<(), &'static str> {
        let list = self.shown_results()?;
        let buffer = list.buffer;
        if self.results_differ(buffer) {
            return Err(editing::EDITED);
        }
        if let Some(kind) = list.places {
            if let Some(why) = kind.not_again() {
                return Err(why);
            }
            let root = list.root.clone();
            self.stop_results_editing(buffer);
            if matches!(kind, PlacesKind::Breakpoints(_)) {
                let places = self.breakpoint_places(&root);
                self.search_for_list(buffer, Some(places));
                return Ok(());
            }
            return self.list_diagnostics_again(buffer);
        }
        if let Some((root, name, file)) = self.listed_file_now(list)?
            && let Some(list) = (self.results.lists.iter_mut()).find(|list| list.buffer == buffer)
        {
            (list.root, list.name, list.file) = (root, name, Some(file));
        }
        self.stop_results_editing(buffer);
        self.search_for_list(buffer, None);
        Ok(())
    }

    /// The list the selected window shows.
    fn shown_results(&self) -> Result<&List, &'static str> {
        self.results_list(self.window().buffer())
            .ok_or("Not in a list of search results")
    }

    /// Where the line at the primary cursor of the selected window's list leads: a file's heading
    /// to its first line found.
    ///
    /// # Errors
    ///
    /// Why it leads nowhere, to say.
    pub fn result_at_cursor(&self) -> Result<ResultVisit, &'static str> {
        let list = self.shown_results()?;
        let (window, buffer) = self.current();
        let row = (buffer.text())
            .offset_to_point(window.selections.primary().cursor)
            .row;
        let ResultPlace { path, line, column } =
            (list.rows.place(row)).ok_or("No result on this line")?;
        // An open file may have another path since.
        let open = (list.file.as_ref())
            .and_then(|file| self.buffer(file.buffer)?.path())
            .map(std::path::Path::to_path_buf);
        Ok(ResultVisit {
            path: open.unwrap_or_else(|| list.root.join(&*path)),
            line,
            column,
        })
    }

    /// The file and the line, from 1, of the line at the primary cursor of the selected window's list of
    /// breakpoints.
    ///
    /// # Errors
    ///
    /// Why there is none, to say.
    pub(super) fn listed_breakpoint(&self) -> Result<(PathBuf, usize), &'static str> {
        let list = (self.results_list(self.window().buffer()))
            .filter(|list| matches!(list.places, Some(PlacesKind::Breakpoints(_))))
            .ok_or("Not in a list of breakpoints")?;
        let (window, buffer) = self.current();
        let cursor = window.selections.primary().cursor;
        if !(list.rows).is_found(buffer.text().offset_to_point(cursor).row) {
            return Err("No breakpoint on this line");
        }
        let ResultVisit { path, line, .. } = self.result_at_cursor()?;
        Ok((path, line))
    }

    /// Asks the host to show the place at the cursor of the selected window's list in another
    /// window, the list staying selected.
    ///
    /// # Errors
    ///
    /// As [`Editor::result_at_cursor`].
    pub fn show_result(&mut self) -> Result<(), &'static str> {
        let place = self.result_at_cursor()?;
        self.results.shows.push(place);
        Ok(())
    }

    /// The places to show in another window, once.
    pub fn take_result_shows(&mut self) -> Vec<ResultVisit> {
        std::mem::take(&mut self.results.shows)
    }

    /// Moves each cursor of the selected window's list to the first line found `count` files on,
    /// or back for a negative count. A cursor with no such file stays.
    ///
    /// # Errors
    ///
    /// The window shows no list, or no cursor has such a file.
    pub fn move_by_result_files(&mut self, count: isize) -> Result<(), &'static str> {
        self.shown_results()?;
        let id = self.window().buffer();
        let selected = self.selected;
        let (_, buffer) = self.current();
        let (text, display) = (buffer.text().clone(), buffer.display());
        let Some(list) = (self.results.lists.iter()).find(|list| list.buffer == id) else {
            return Ok(());
        };
        let mut moved = false;
        let update = self.windows[selected]
            .selections
            .update(|selection: &mut Selection| {
                let row = text.offset_to_point(selection.cursor).row;
                if let Some(start) = list.rows.file_from(&text, row, count) {
                    selection.cursor = cluster_start(&display, start);
                    selection.goal = None;
                    moved = true;
                }
                Ok::<(), ()>(())
            });
        if update.changed || moved {
            Ok(())
        } else if count < 0 {
            Err("No file before this one")
        } else {
            Err("No file after this one")
        }
    }
}

#[cfg(test)]
mod costs;
#[cfg(test)]
pub(super) mod tests;
