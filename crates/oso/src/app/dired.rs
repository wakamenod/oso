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
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub(super) use browse::Checked;
pub(super) use open::Done as OpenDone;
use ops::Chosen;

/// The listings the app keeps, by buffer.
#[derive(Default)]
pub(super) struct Listings {
    by_buffer: HashMap<BufferId, Listing>,
    /// The newest listing built for each buffer while the editor's text had to wait.
    waiting: HashMap<BufferId, Answer>,
    /// The directories the watcher was last given.
    watched: Vec<(BufferId, PathBuf)>,
    /// The file operations (ADR 0134, step 1b-2).
    ops: ops::Ops,
    /// `W` looks at a file on its thread (ADR 0206, "A listed file in a page: `W`").
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browsing: bool,
    /// `E` judges and opens files on its thread, or asks first (ADR 0319).
    opening: open::Opening,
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
    /// The column of the blanks each row's icon is drawn over, if the listing shown has them.
    icon_column: Option<usize>,
    /// Whether the newest request asked for them.
    icons: bool,
    /// The name point goes to once the next listing comes, as `^` and `C-x C-j` ask.
    point: Option<OsString>,
    /// The line point goes to once the next listing comes, as a restart carried it.
    line: Option<usize>,
    /// What the directory's metadata said when the listing shown was read, once it is whole.
    stamp: Option<Option<FileStamp>>,
    /// What the watcher saw of it since the newest request was asked for, which reads the
    /// directory's metadata itself: a look from before says nothing of its answer.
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
    /// Whether it was to be listed again while its names were edited, as it will be once they
    /// are no longer (`names`).
    listed_after_editing: bool,
}

impl Listing {
    /// It is asked for as `generation`. Only a look from now on can say that the answer is old,
    /// so an answer never asks again by itself, without a new look (ADR 0134).
    fn asked(&mut self, generation: u64) {
        self.generation = generation;
        self.seen = None;
    }

    /// The watcher saw `stamp`. Whether it is to be listed again, as the directory changed since
    /// it was listed: once, until the listing asked for comes whole.
    fn looked(&mut self, stamp: Option<FileStamp>) -> bool {
        self.seen = Some(stamp);
        let changed = self.stamp.is_some_and(|listed| listed != stamp);
        if changed {
            self.stamp = None;
        }
        changed
    }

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

impl Listings {
    /// The rows of an open listing of `directory`, as it orders them, while they are of it:
    /// what image-mode's `n` and `p` follow, as Emacs's walk a dired buffer's lines (ADR 0231,
    /// step 4b-2). Of several, the one opened first.
    pub(super) fn rows_of(&self, directory: &Path) -> Option<Arc<[Row]>> {
        self.by_buffer
            .iter()
            .filter(|(_, listing)| listing.rows_of == listing.directory)
            .filter(|(_, listing)| {
                listing.directory == directory || listing.real.as_deref() == Some(directory)
            })
            .min_by_key(|(id, _)| **id)
            .map(|(_, listing)| Arc::clone(&listing.rows))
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
        self.forget_refused_questions(&requests);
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
                ListingRequest::Display { buffer, line } => self.display_listed_row(buffer, line),
                ListingRequest::Browse { buffer, line } => self.browse_listed_row(buffer, line),
                ListingRequest::OpenExternally { buffer, lines } => {
                    self.open_listed_rows(buffer, &lines);
                }
                ListingRequest::OpenExternallyConfirmed { buffer } => self.open_confirmed(buffer),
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
                ListingRequest::ToggleSort { buffer } => self.toggle_listing_sort(buffer),
                ListingRequest::SetSwitches { buffer, switches } => {
                    self.set_listing_switches(buffer, &switches);
                }
                ListingRequest::EditNames { buffer } => self.edit_listed_names(buffer),
                ListingRequest::AbortNames { buffer } => self.end_listed_names(buffer, true),
                ListingRequest::LeaveNames { buffer } => self.end_listed_names(buffer, false),
                ListingRequest::RenameNames { buffer } => self.rename_listed_names(buffer),
                ListingRequest::NameOverwrite { yes } => self.name_overwrite_answered(yes),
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

    /// Forgets the questions that closed with anything but `y`, unless `requests` answer one.
    fn forget_refused_questions(&mut self, requests: &[ListingRequest]) {
        let confirming = requests.iter().any(|request| {
            matches!(
                request,
                ListingRequest::DeleteConfirmed
                    | ListingRequest::OverwriteConfirmed
                    | ListingRequest::NameOverwrite { .. }
                    | ListingRequest::OpenExternallyConfirmed { .. }
            )
        });
        self.forget_refused_question(confirming);
        self.forget_refused_open(confirming);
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
            options: Options::default(),
            generation: 0,
            rows: Arc::from([]),
            rows_of: PathBuf::new(),
            header_lines: 0,
            icon_column: None,
            icons: false,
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
            listed_after_editing: false,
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
        // Its own order, which no other listing takes; switches no longer honoured give the
        // default's.
        let options = Options {
            details: entry.details,
            ..Options::default()
        };
        let options = options.with_switches(&entry.switches).unwrap_or(options);
        let id = self.editor.add_listing(entry.directory.clone());
        let listing = Listing {
            directory: entry.directory,
            options,
            generation: 0,
            rows: Arc::from([]),
            rows_of: PathBuf::new(),
            header_lines: 0,
            icon_column: None,
            icons: false,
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
            listed_after_editing: false,
        };
        self.dired.by_buffer.insert(id, listing);
        self.list_again(id);
        added.push(id);
        id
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
            // As dired's new buffer for the directory: the order and details it starts with.
            listing.options = Options::default();
        }
        self.list_again(buffer);
    }

    /// Asks the lister for `buffer`'s listing again.
    fn list_again(&mut self, buffer: BufferId) {
        // A listing whose names are being edited keeps what was typed until the editing ends.
        if self.editor.listing_names_editing(buffer) {
            if let Some(listing) = self.dired.by_buffer.get_mut(&buffer) {
                listing.listed_after_editing = true;
            }
            return;
        }
        self.dired.next_generation += 1;
        let generation = self.dired.next_generation;
        let Some(listing) = self.dired.by_buffer.get_mut(&buffer) else {
            return;
        };
        listing.asked(generation);
        listing.icons = self.configuration.marks_as_images();
        self.lister.list_for_dired(dired::Request {
            buffer,
            generation,
            directory: listing.directory.clone(),
            options: listing.options.clone(),
            icons: listing.icons,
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
        self.list_again(buffer);
    }

    /// `s`: by date, or back from it, as dired's `dired-sort-toggle` changes the switches.
    fn toggle_listing_sort(&mut self, buffer: BufferId) {
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        let options = &listing.options;
        let toggled = dired::switches::toggled(&options.switches, options.sort);
        self.set_listing_switches(buffer, &toggled);
    }

    /// `C-u s`: the listing ordered as `switches` ask, or a message naming those oso does not
    /// honour, with the order left as it was.
    fn set_listing_switches(&mut self, buffer: BufferId, switches: &str) {
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        match listing.options.with_switches(switches) {
            Ok(options) => self.change_listing_options(buffer, |old| *old = options),
            Err(refused) => {
                let refused: Vec<String> = (refused.iter())
                    .map(|switch| oso_core::editor::row_text(switch))
                    .collect();
                self.editor
                    .message(format!("Not honoured: {}", refused.join(" ")));
            }
        }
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
        let text = match names_to_copy(listing, lines, absolute) {
            Ok(text) => text,
            Err(why) => return self.editor.message(why),
        };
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

/// What `w` copies from `listing`: the names of the rows at `lines`, or their absolute paths,
/// separated by spaces. With no row there but the header, the directory's absolute path ending
/// in a separator (`/`, on Windows `\`), whatever `absolute` says, as dired's `w` on a
/// directory's header line copies it.
fn names_to_copy(
    listing: &Listing,
    lines: &[usize],
    absolute: bool,
) -> Result<String, &'static str> {
    let rows: Vec<&Row> = lines
        .iter()
        .filter_map(|line| listing.row_at(*line))
        .filter(|row| row.name != "." && row.name != "..")
        .collect();
    let on_header = lines.iter().any(|line| *line < listing.header_lines);
    let names: Vec<OsString> = if rows.is_empty() && on_header {
        let mut directory = listing.directory.clone().into_os_string();
        let ends = directory.as_encoded_bytes().last().copied();
        if !ends.is_some_and(|byte| std::path::is_separator(char::from(byte))) {
            directory.push(std::path::MAIN_SEPARATOR_STR);
        }
        vec![directory]
    } else {
        (rows.iter())
            .map(|row| {
                if absolute {
                    listing.directory.join(&row.name).into_os_string()
                } else {
                    row.name.clone()
                }
            })
            .collect()
    };
    if names.is_empty() {
        return Err("No file on this line");
    }
    // Copied as text, a name that is not UTF-8 would name another file, and a line break in one
    // would read as two.
    let mut texts = Vec::with_capacity(names.len());
    for name in names {
        match name.into_string() {
            Ok(name) if !name.contains(['\n', '\r']) => texts.push(name),
            _ => return Err("A name is not plain text; not copied"),
        }
    }
    Ok(texts.join(" "))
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

mod browse;
mod icons;
mod marks;
mod names;
mod open;
mod ops;
mod show;
#[cfg(test)]
mod tests;
mod visit;
