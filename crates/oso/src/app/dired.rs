//! The directory editor's glue (ADR 0134): what its commands ask, the listings the lister's
//! threads build, and the watcher's looks at shown listings' directories.
//!
//! Must not depend on: key presses or how a frame is drawn. Directories are listed on the
//! lister's threads, never here; a listing's text goes in at O(1), and what a line names comes
//! from its row table, never its text.
//!
//! - Moving to another directory from a listing lists it in the same buffer, as dired-single
//!   does; `C-x d` and `C-x C-j` show a listing of the directory if one is open.
//! - A new text keeps each window's point on the name it was on, or on the name a command
//!   asked for, and waits while the editor's text must not change ([`Editor::reload_waits`]).

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use oso_core::buffer::{BufferId, FileStamp};
use oso_core::editor::ListingRequest;

use super::App;
use crate::dired::ops::Kind;
use crate::dired::{self, Answer, Options, Row};
use ops::Chosen;

/// The listings the app keeps, by buffer.
#[derive(Default)]
pub(super) struct Listings {
    by_buffer: HashMap<BufferId, Listing>,
    /// What the next listing shows: the last order and details chosen, as dired keeps them.
    options: Options,
    /// The newest listing built for each buffer while the editor's text had to wait.
    waiting: HashMap<BufferId, Answer>,
    /// The directories the watcher was last given.
    watched: Vec<(BufferId, PathBuf)>,
    /// The file operations (ADR 0134, step 1b-2).
    ops: ops::Ops,
    next_generation: u64,
}

/// A listing buffer as the app knows it.
struct Listing {
    directory: PathBuf,
    options: Options,
    /// The newest request's: only its answers are shown.
    generation: u64,
    /// What each row's line names, from the listing shown.
    rows: Arc<[Row]>,
    /// The directory the rows are of: `directory` once the listing asked for is shown, and the
    /// one before until then, so that no row's name is taken as one in another directory.
    rows_of: PathBuf,
    header_lines: usize,
    /// The name point goes to once the next listing comes, as `^` and `C-x C-j` ask.
    point: Option<OsString>,
    /// The line point goes to once the next listing comes, as a restart carried it.
    line: Option<usize>,
    /// What the directory's metadata said when the listing shown was read, once it is whole.
    stamp: Option<Option<FileStamp>>,
    /// What the watcher last saw of it.
    seen: Option<Option<FileStamp>>,
    /// The directory's device and inode, from the listing shown.
    identity: Option<(u64, u64)>,
    /// Its real place, as the listing found it.
    real: Option<PathBuf>,
    /// Whether it shows a whole listing of `directory`, which a new one replaces at once,
    /// without partial ones that would cut it short.
    whole: bool,
    /// The names marked, kept over a new listing of the same directory, each one the listing
    /// shows marked (ADR 0134).
    marked: Arc<HashSet<OsString>>,
    /// The names flagged for deletion, none of them marked, kept as the marked are.
    flagged: Arc<HashSet<OsString>>,
    /// What the next whole listing does to the marks, in order, as `t` and `% m` asked.
    remarks: Vec<dired::Remark>,
}

impl Listing {
    /// The row at `line`, while the rows shown are of the directory it lists, and only one whose
    /// name is one entry's, so that joining it to the directory names that entry.
    fn row_at(&self, line: usize) -> Option<&Row> {
        if self.rows_of != self.directory {
            return None;
        }
        let row = self.rows.get(line.checked_sub(self.header_lines)?)?;
        let bytes = row.name.as_encoded_bytes();
        let one = !bytes.is_empty()
            && !bytes.contains(&b'/')
            && !bytes.contains(&0)
            && (cfg!(unix) || !bytes.contains(&b'\\'));
        one.then_some(row)
    }
}

impl App {
    /// A listing killed: its reading stops, and its rows are freed off this thread.
    fn forget_killed_listings(&mut self) {
        let gone: Vec<BufferId> = (self.dired.by_buffer.keys())
            .filter(|id| self.editor.listing(**id).is_none())
            .copied()
            .collect();
        for id in gone {
            self.lister.forget_dired(id);
            let listing = self.dired.by_buffer.remove(&id);
            let waiting = self.dired.waiting.remove(&id);
            self.freer
                .free((listing.map(|listing| listing.rows), waiting));
        }
    }

    /// Does what the directory editor's commands asked.
    pub(super) fn serve_listings(&mut self) {
        self.forget_killed_listings();
        let requests = self.editor.take_listing_requests();
        let confirming = requests.iter().any(|request| {
            matches!(
                request,
                ListingRequest::DeleteConfirmed | ListingRequest::OverwriteConfirmed
            )
        });
        self.forget_refused_question(confirming);
        for request in requests {
            let Some(request) = self.serve_mark_request(request) else {
                continue;
            };
            match request {
                ListingRequest::Open { directory, point } => {
                    self.open_listing_of(&directory, point)
                }
                ListingRequest::Visit {
                    buffer,
                    line,
                    other_window,
                } => self.visit_listed_row(buffer, line, other_window),
                ListingRequest::Up { buffer } => self.list_dir_above(buffer),
                ListingRequest::Goto { buffer, path } => self.goto_listed_file(buffer, &path),
                ListingRequest::Revert { buffer } => self.list_again(buffer),
                ListingRequest::CopyNames {
                    buffer,
                    lines,
                    absolute,
                } => self.copy_listed_names(buffer, &lines, absolute),
                ListingRequest::ToggleDetails { buffer } => {
                    self.change_listing_options(buffer, |options| {
                        options.details = !options.details
                    });
                }
                ListingRequest::Copy {
                    buffer,
                    lines,
                    target,
                } => self.ask_for_operation(buffer, Kind::Copy, Chosen::MarkedOr(&lines), target),
                ListingRequest::Rename {
                    buffer,
                    lines,
                    target,
                } => {
                    self.ask_for_operation(buffer, Kind::Rename, Chosen::MarkedOr(&lines), target);
                }
                ListingRequest::Delete { buffer, lines } => {
                    let chosen = Chosen::MarkedOr(&lines);
                    self.ask_for_operation(buffer, Kind::Delete, chosen, PathBuf::new());
                }
                ListingRequest::DeleteFlagged { buffer } => {
                    self.ask_for_operation(buffer, Kind::Delete, Chosen::Flagged, PathBuf::new());
                }
                ListingRequest::Mkdir { buffer, path } => self.make_listed_directory(buffer, path),
                ListingRequest::DeleteConfirmed => self.operation_confirmed(false),
                ListingRequest::OverwriteConfirmed => self.operation_confirmed(true),
                ListingRequest::Dirline { buffer, count } => self.move_by_dirlines(buffer, count),
                ListingRequest::ToggleSort { buffer } => {
                    self.change_listing_options(buffer, |options| {
                        options.sort = options.sort.toggled()
                    });
                }
                // Served above.
                ListingRequest::Mark { .. }
                | ListingRequest::UnmarkAll { .. }
                | ListingRequest::Flag { .. }
                | ListingRequest::MarkRegexp { .. }
                | ListingRequest::ToggleMarks { .. }
                | ListingRequest::MarkKind { .. } => {}
            }
        }
        self.show_waiting_listings();
    }

    /// Shows a listing of `directory`, the one open if there is one, with point on `point`.
    pub(in crate::app) fn open_listing_of(&mut self, directory: &Path, point: Option<OsString>) {
        let directory = lexically_clean(directory, self.editor.start_directory());
        if let Some(id) = self.listing_of_directory(&directory) {
            self.editor.show(id);
            if let Some(listing) = self.dired.by_buffer.get_mut(&id) {
                listing.point = point.or(listing.point.take());
            }
            self.list_again(id);
            return;
        }
        let id = self.editor.add_listing(directory.clone());
        let mut header = b"  ".to_vec();
        dired::rows::push_name(&mut header, directory.as_os_str().as_encoded_bytes());
        header.extend_from_slice(":\n  listing…\n".as_bytes());
        self.editor
            .set_internal_text(id, &String::from_utf8_lossy(&header));
        self.editor.show(id);
        let listing = Listing {
            directory,
            options: self.dired.options,
            generation: 0,
            rows: Arc::from([]),
            rows_of: PathBuf::new(),
            header_lines: 0,
            point,
            line: None,
            stamp: None,
            seen: None,
            identity: None,
            real: None,
            whole: false,
            marked: Arc::default(),
            flagged: Arc::default(),
            remarks: Vec::new(),
        };
        self.dired.by_buffer.insert(id, listing);
        self.list_again(id);
    }

    /// A listing the previous instance held, made again here and listed, unshown: the windows
    /// that showed it show it as they take their place, with point on the line it was on
    /// (ADR 0134).
    pub(super) fn listing_handed_over(
        &mut self,
        entry: crate::carry::ListingEntry,
        added: &mut Vec<BufferId>,
    ) -> BufferId {
        let options = Options {
            sort: if entry.by_date {
                dired::Sort::Date
            } else {
                dired::Sort::Name
            },
            details: entry.details,
        };
        let id = self.editor.add_listing(entry.directory.clone());
        self.dired.options = options;
        let listing = Listing {
            directory: entry.directory,
            options,
            generation: 0,
            rows: Arc::from([]),
            rows_of: PathBuf::new(),
            header_lines: 0,
            point: None,
            line: Some(entry.line),
            stamp: None,
            seen: None,
            identity: None,
            real: None,
            whole: false,
            marked: Arc::default(),
            flagged: Arc::default(),
            remarks: Vec::new(),
        };
        self.dired.by_buffer.insert(id, listing);
        self.list_again(id);
        added.push(id);
        id
    }

    /// Opens what the row at `line` of `buffer` names.
    fn visit_listed_row(&mut self, buffer: BufferId, line: usize, other_window: bool) {
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        if listing.rows_of != listing.directory {
            return self.editor.message("Still listing the directory");
        }
        let Some(row) = listing.row_at(line).cloned() else {
            return self.editor.message("No file on this line");
        };
        let path = listing.directory.join(&row.name);
        if row.name == "." {
            return self.list_again(buffer);
        }
        if row.name == ".." {
            return self.list_dir_above(buffer);
        }
        if other_window {
            self.select_window_for_row();
        }
        if row.enters {
            if other_window {
                return self.open_listing_of(&path, None);
            }
            return self.move_listing_to(buffer, path, None);
        }
        self.editor.request_visit(path, oso_core::load::UNASKED);
        self.serve_files();
    }

    /// Moves the selected window's cursors to the name of the row that names `path`, as dired's
    /// `j` does: an entry of the directory listed, spelled as its row's name is, relative to the
    /// directory or absolute. Any other path, as one in a directory below or `.`, moves nothing
    /// and says nothing, as in Emacs.
    fn goto_listed_file(&mut self, buffer: BufferId, path: &Path) {
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        if listing.rows_of != listing.directory {
            return self.editor.message("Still listing the directory");
        }
        let Some(index) = entry_named(&listing.directory, &listing.rows, path) else {
            return;
        };
        let line = listing.header_lines + index;
        let (Some(record), Some(shown)) = (self.editor.listing(buffer), self.editor.buffer(buffer))
        else {
            return;
        };
        let offset = record.name_start(shown.text(), line);
        let (window, _) = self.editor.current_mut();
        if window.buffer() != buffer {
            return;
        }
        let _ = window.selections.update(|selection| {
            selection.cursor = offset;
            selection.goal = None;
            Ok::<(), ()>(())
        });
    }

    /// Moves each of the selected window's cursors `count` directory rows down, or up for a
    /// negative count, as dired's `>` and `<` do: `.` and `..` are directories, a link to one is
    /// not. Down, a row at whose start a cursor stands counts, as dired's search finds it there.
    /// A cursor with no such row stays; with none for any, it says so.
    fn move_by_dirlines(&mut self, buffer: BufferId, count: isize) {
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        if listing.rows_of != listing.directory {
            return self.editor.message("Still listing the directory");
        }
        let (rows, header) = (Arc::clone(&listing.rows), listing.header_lines);
        let Some(record) = self.editor.listing(buffer).cloned() else {
            return;
        };
        let (window, shown) = self.editor.current_mut();
        if window.buffer() != buffer {
            return;
        }
        let text = shown.text().clone();
        let mut found = false;
        let _ = window.selections.update(|selection| {
            let point = text.offset_to_point(selection.cursor);
            let from = if point.column == 0 && count > 0 {
                point.row
            } else {
                point.row + 1
            };
            if let Some(line) = nth_dirline(&rows, header, from, count) {
                found = true;
                selection.cursor = record.name_start(&text, line);
                selection.goal = None;
            }
            Ok::<(), ()>(())
        });
        if !found {
            self.editor.message("No more subdirectories");
        }
    }

    /// Selects the next tiled window, splitting the frame when it has one.
    fn select_window_for_row(&mut self) {
        if let Err(error) = self
            .editor
            .other_or_split_below(|_, window| window.docked().is_none(), true)
        {
            self.editor.message(error.to_string());
        }
    }

    /// Lists the directory above `buffer`'s in its place, with point on the one left.
    fn list_dir_above(&mut self, buffer: BufferId) {
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        let directory = listing.directory.clone();
        let (Some(parent), Some(name)) = (directory.parent(), directory.file_name()) else {
            return self.editor.message("No directory above");
        };
        self.move_listing_to(buffer, parent.to_path_buf(), Some(name.to_os_string()));
    }

    /// Lists `directory` in `buffer`, in place of the one it lists, as dired-single does.
    fn move_listing_to(&mut self, buffer: BufferId, directory: PathBuf, point: Option<OsString>) {
        // A listing of it open already is shown instead, so that no two list one directory.
        if let Some(open) = self.listing_of_directory(&directory)
            && open != buffer
        {
            self.editor.show(open);
            if let Some(listing) = self.dired.by_buffer.get_mut(&open) {
                listing.point = point.or(listing.point.take());
            }
            return self.list_again(open);
        }
        if let Some(listing) = self.dired.by_buffer.get_mut(&buffer) {
            listing.directory = directory;
            listing.point = point;
            listing.stamp = None;
            listing.seen = None;
            listing.whole = false;
            listing.marked = Arc::default();
            listing.flagged = Arc::default();
            listing.remarks.clear();
        }
        self.list_again(buffer);
    }

    /// Asks the lister for `buffer`'s listing again.
    fn list_again(&mut self, buffer: BufferId) {
        self.dired.next_generation += 1;
        let generation = self.dired.next_generation;
        let Some(listing) = self.dired.by_buffer.get_mut(&buffer) else {
            return;
        };
        listing.generation = generation;
        self.lister.list_for_dired(dired::Request {
            buffer,
            generation,
            directory: listing.directory.clone(),
            options: listing.options,
            home: self.editor.home().map(Path::to_path_buf),
            partials: !listing.whole,
            marked: Arc::clone(&listing.marked),
            flagged: Arc::clone(&listing.flagged),
            remarks: listing.remarks.clone(),
        });
    }

    fn change_listing_options(&mut self, buffer: BufferId, change: impl FnOnce(&mut Options)) {
        let Some(listing) = self.dired.by_buffer.get_mut(&buffer) else {
            return;
        };
        change(&mut listing.options);
        self.dired.options = listing.options;
        self.list_again(buffer);
    }

    /// The listing that lists `directory`, as the app knows it: it moves to the directory it
    /// lists next as soon as it is asked to.
    fn listing_of_directory(&self, directory: &Path) -> Option<BufferId> {
        (self.dired.by_buffer.iter())
            .find(|(_, listing)| listing.directory == directory)
            .map(|(id, _)| *id)
    }

    /// Copies the names of the rows at `lines`, or their absolute paths, as a kill.
    fn copy_listed_names(&mut self, buffer: BufferId, lines: &[usize], absolute: bool) {
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        let rows: Vec<&Row> = lines
            .iter()
            .filter_map(|line| listing.row_at(*line))
            .filter(|row| row.name != "." && row.name != "..")
            .collect();
        if rows.is_empty() {
            return self.editor.message("No file on this line");
        }
        // Copied as text, a name that is not UTF-8 would name another file, and a line break in
        // one would read as two.
        let mut names = Vec::with_capacity(rows.len());
        for row in rows {
            let name = if absolute {
                listing.directory.join(&row.name).into_os_string()
            } else {
                row.name.clone()
            };
            match name.into_string() {
                Ok(name) if !name.contains(['\n', '\r']) => names.push(name),
                _ => return self.editor.message("A name is not plain text; not copied"),
            }
        }
        let text = names.join(" ");
        let secret = self
            .editor
            .buffer(buffer)
            .is_some_and(|shown| shown.is_secret());
        self.editor.kill_new(&text, secret);
        self.write_clipboard();
        if !secret {
            self.editor.message(text);
        }
    }
}

/// The line of the `count`th directory row of `rows`, whose first is on line `header`, from
/// line `from` down, or before line `from - 1` up for a negative count: `.` and `..` among
/// them, no link. `count` 0 is the row of line `from - 1`, if it is one.
fn nth_dirline(rows: &[Row], header: usize, from: usize, count: isize) -> Option<usize> {
    let is_dir = |index: &usize| {
        rows.get(*index)
            .is_some_and(|row| row.face == Some(oso_core::syntax::Highlight::DiredDirectory))
    };
    let n = count.unsigned_abs();
    let index = if count > 0 {
        (from.saturating_sub(header)..rows.len())
            .filter(is_dir)
            .nth(n - 1)?
    } else if count < 0 {
        let before = from
            .saturating_sub(1)
            .saturating_sub(header)
            .min(rows.len());
        (0..before).rev().filter(is_dir).nth(n - 1)?
    } else {
        from.checked_sub(1)?
            .checked_sub(header)
            .filter(|i| *i < rows.len())?
    };
    Some(header + index)
}

/// The index of the row of `rows`, a listing of `directory`, that names `path`, made absolute
/// from `directory` and cleaned by its words, as Emacs's `expand-file-name` does: an entry of
/// `directory` whose name is spelled as the row's, case and all. `.`, `..` and a path in a
/// directory below name none.
fn entry_named(directory: &Path, rows: &[Row], path: &Path) -> Option<usize> {
    let path = lexically_clean(path, directory);
    if path.parent()? != directory {
        return None;
    }
    dired::position_of_name(rows, path.file_name()?)
}

/// `directory` made absolute from `start` and cleaned by its words: `.` dropped and `..` taking
/// the name before it, as Emacs's `expand-file-name` does, with no look at the disk.
pub(in crate::app) fn lexically_clean(directory: &Path, start: &Path) -> PathBuf {
    let joined = if directory.is_absolute() {
        directory.to_path_buf()
    } else {
        start.join(directory)
    };
    let mut clean = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                clean.pop();
            }
            other => clean.push(other),
        }
    }
    clean
}

mod marks;
mod ops;
mod show;
#[cfg(test)]
mod tests;
