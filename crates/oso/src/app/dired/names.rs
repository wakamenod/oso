//! Editing a listing's names (ADR 0134, "Editing names"), as Emacs's wdired: which names and
//! links' targets may change, the listing kept as typed while they are edited, and what
//! `C-c C-c` asks of the `oso-files` thread.
//!
//! Must not depend on: winit or the GPU; the editor keeps what was typed, and the thread
//! renames.
//!
//! - A name, or a link's target, may change if its row shows it exactly: valid UTF-8 with no
//!   line break, carriage return or backslash, which a row writes escaped. `.` and `..` never
//!   change.
//! - While the names are edited, a listing asked for again, by the watcher, an operation or a
//!   command, waits; the newest is asked for once the editing ends.
//! - `C-c C-c` checks every new name before anything runs (the author's answer Q1): a path
//!   below the directory listed, of plain parts; two rows never go to one name. An emptied name
//!   leaves its row as it was, and an emptied target points the link at `/dev/null`, as in
//!   Emacs. A file whose buffer has unsaved edits stops it, as `R` does (Q4).
//! - What is at a new name already is asked about one file at a time (Q2): `y` writes over it,
//!   `n` leaves that row as it was, and `C-g` renames nothing and keeps the names as typed.
//! - Once the thread has run, whatever it came to, the editing ends with no undo (Q3) and the
//!   listing is listed again.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use oso_core::buffer::BufferId;
use oso_core::editor::{EditedName, NameField};

use super::super::App;
use super::ops::said;
use crate::dired::Row;
use crate::dired::ops::names::{Change, parts};
use crate::dired::ops::{Existing, Kind, Plan};

/// What the editing asked, waiting for the person's answers about files that are there already.
pub(in crate::app) struct Asked {
    buffer: BufferId,
    plan: Plan,
    /// The listing's generation then, which must hold when the last answer comes.
    generation: u64,
    /// The files not asked about yet, the one asked now last.
    left: Vec<PathBuf>,
    /// The question open, while it is.
    pub(super) prompt: Option<oso_core::minibuffer::PromptId>,
}

impl App {
    /// `C-x C-q`: the names that may change become the only text of `buffer` that takes typing,
    /// once its whole listing is in.
    pub(super) fn edit_listed_names(&mut self, buffer: BufferId) {
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        if !listing.whole || listing.rows_of != listing.directory {
            return self.editor.message("Listing not read yet");
        }
        let fields = name_fields(listing.header_lines, &listing.rows);
        if fields.is_empty() {
            return self.editor.message("No file names to edit");
        }
        if self.editor.edit_listing_names(buffer, &fields) {
            self.editor
                .message("Press C-c C-c when finished or C-c ESC to abort changes");
        }
    }

    /// Ends the editing of `buffer`'s names, giving each back first if `restore`
    /// (`C-c C-k`), and lists it again if that was asked meanwhile.
    pub(super) fn end_listed_names(&mut self, buffer: BufferId, restore: bool) {
        let said = if restore {
            "Changes aborted"
        } else {
            "(No changes need to be saved)"
        };
        self.finish_names(buffer, restore, said);
    }

    /// Ends the editing, saying `said`, and lists the listing again if that was asked meanwhile.
    fn finish_names(&mut self, buffer: BufferId, restore: bool, said: &str) {
        if !self.editor.listing_names_editing(buffer) {
            return;
        }
        self.editor.end_listing_names(buffer, restore);
        self.editor.message(said);
        let waited = self.dired.waiting.remove(&buffer);
        let asked = (self.dired.by_buffer.get_mut(&buffer))
            .is_some_and(|listing| std::mem::take(&mut listing.listed_after_editing));
        if waited.is_some() || asked {
            self.freer.free(waited);
            self.list_again(buffer);
        }
    }

    /// `C-c C-c`: checks what was typed and asks the thread to rename and point links again.
    /// What is wrong is said, and the editing goes on.
    pub(super) fn rename_listed_names(&mut self, buffer: BufferId) {
        if !self.editor.listing_names_editing(buffer) {
            return;
        }
        if self.file_operation_running().is_some() || self.dired.ops.names_asked.is_some() {
            return self.editor.message("A file operation runs: C-g stops it");
        }
        let edited = self.editor.listing_names_edited(buffer);
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        let rows: Vec<(&Row, &EditedName)> = (edited.iter())
            .filter_map(|edited| Some((listing.row_at(edited.line)?, edited)))
            .collect();
        let plan = match planned(&listing.directory, listing.identity, &rows) {
            Ok(Some(plan)) => plan,
            // Only emptied names: each row stays as it was.
            Ok(None) => return self.finish_names(buffer, true, "(No changes to be performed)"),
            Err(why) => return self.editor.message(why),
        };
        if let Some(name) = self.unsaved_under(&renamed_only(&plan)) {
            return self
                .editor
                .message(format!("{name} has unsaved edits: save or kill it first"));
        }
        self.start_operation(buffer, plan);
    }

    /// The thread found files at new names: asks about each, the first now.
    pub(super) fn ask_name_overwrites(
        &mut self,
        buffer: BufferId,
        plan: Plan,
        existing: Vec<Existing>,
    ) {
        let Some(generation) =
            (self.dired.by_buffer.get(&buffer)).map(|listing| listing.generation)
        else {
            return;
        };
        let mut left: Vec<PathBuf> = existing.into_iter().map(|there| there.path).collect();
        left.reverse();
        self.ask_next_name(Asked {
            buffer,
            plan,
            generation,
            left,
            prompt: None,
        });
    }

    /// Asks about the next file of `asked`, or with none left runs what the answers kept.
    fn ask_next_name(&mut self, mut asked: Asked) {
        let Some(path) = asked.left.last() else {
            return self.names_answered(asked);
        };
        if self.editor.prompt().is_some() {
            return self
                .editor
                .message("Files are there already: nothing was renamed; C-c C-c asks again");
        }
        let question = format!(
            "File {} already exists; rename to it anyway?",
            said(path.as_os_str())
        );
        match (self.editor).ask_with_no(
            question,
            "wdired-rename-over-confirmed",
            "wdired-rename-over-refused",
        ) {
            Ok(prompt) => {
                asked.prompt = Some(prompt);
                self.dired.ops.names_asked = Some(asked);
                self.request_redraw();
            }
            Err(error) => self.editor.message(error.to_string()),
        }
    }

    /// The person's `y` or `n` about the file asked about.
    pub(super) fn name_overwrite_answered(&mut self, yes: bool) {
        let Some(mut asked) = self.dired.ops.names_asked.take() else {
            return;
        };
        let Some(path) = asked.left.pop() else {
            return;
        };
        if yes {
            asked.plan.overwrite.get_or_insert_with(Vec::new).push(path);
        } else {
            // That row stays as it was: its rename is left out, its link's change kept.
            let directory = asked.plan.directory.clone();
            for change in &mut asked.plan.changes {
                if change
                    .to
                    .as_ref()
                    .is_some_and(|to| directory.join(to) == path)
                {
                    change.to = None;
                }
            }
        }
        self.ask_next_name(asked);
    }

    /// Every file asked about is answered: the thread runs what is left, if the listing is the
    /// one asked about and the buffers are still saved.
    fn names_answered(&mut self, asked: Asked) {
        let same = (self.dired.by_buffer.get(&asked.buffer))
            .is_some_and(|listing| listing.generation == asked.generation);
        if !same || !self.editor.listing_names_editing(asked.buffer) {
            return self
                .editor
                .message("The listing changed since it asked: nothing was renamed");
        }
        let Some(plan) = kept(asked.plan) else {
            return self.finish_names(asked.buffer, true, "(No changes to be performed)");
        };
        if let Some(name) = self.unsaved_under(&renamed_only(&plan)) {
            return self
                .editor
                .message(format!("{name} has unsaved edits: save or kill it first"));
        }
        self.start_operation(asked.buffer, plan);
    }

    /// The thread ran the editing's changes, whatever they came to: the editing ends, with no
    /// undo, and the listing is listed again, by the operation's end, with what is there now.
    pub(super) fn names_renamed(&mut self, buffer: BufferId) {
        self.editor.end_listing_names(buffer, false);
        if let Some(listing) = self.dired.by_buffer.get_mut(&buffer) {
            listing.listed_after_editing = false;
        }
        if let Some(waited) = self.dired.waiting.remove(&buffer) {
            self.freer.free(Some(waited));
        }
    }
}

/// `plan` with only its rows that still change, or `None` if none does.
fn kept(mut plan: Plan) -> Option<Plan> {
    let rows: Vec<usize> = (0..plan.changes.len())
        .filter(|index| {
            let change = &plan.changes[*index];
            change.to.is_some() || change.link.is_some()
        })
        .collect();
    plan.names = rows
        .iter()
        .map(|index| plan.names[*index].clone())
        .collect();
    plan.directories = rows.iter().map(|index| plan.directories[*index]).collect();
    plan.changes = rows
        .iter()
        .map(|index| plan.changes[*index].clone())
        .collect();
    (!plan.changes.is_empty()).then_some(plan)
}

/// `plan` with only the names it renames, for the check of unsaved buffers: a link pointed
/// again moves no file.
fn renamed_only(plan: &Plan) -> Plan {
    Plan {
        names: (plan.names.iter().zip(&plan.changes))
            .filter(|(_, change)| change.to.is_some())
            .map(|(name, _)| name.clone())
            .collect(),
        ..plan.clone()
    }
}

/// The plan of the changes `rows` asks, each row with what was typed in it, from `directory`
/// as listed; `None` if no row changes; or why it may not run.
pub(super) fn planned(
    directory: &Path,
    identity: Option<(u64, u64)>,
    rows: &[(&Row, &EditedName)],
) -> Result<Option<Plan>, String> {
    let mut plan = Plan {
        kind: Kind::Names,
        directory: directory.to_path_buf(),
        identity,
        names: Vec::new(),
        directories: Vec::new(),
        target: PathBuf::new(),
        overwrite: None,
        changes: Vec::new(),
    };
    let mut new_names: Vec<PathBuf> = Vec::new();
    for (row, edited) in rows {
        let to = match edited.name.as_deref() {
            // An emptied name leaves its row as it was, as in Emacs.
            None | Some("") => None,
            Some(name) if name.contains('\0') || parts(name.as_ref()).is_none() => {
                return Err(format!(
                    "{}: a new name is a path below this directory, with no `..`, `.` or empty part",
                    said(name.as_ref())
                ));
            }
            Some(name) => Some(PathBuf::from(name)),
        };
        let link = match edited.target.as_deref() {
            None => None,
            // An emptied target points the link at `/dev/null`, as in Emacs.
            Some("") => Some(PathBuf::from("/dev/null")),
            Some(target) if target.contains('\0') => {
                return Err(format!("{}: a link's target holds no NUL", said(&row.name)));
            }
            Some(target) => Some(PathBuf::from(target)),
        };
        if let Some(to) = &to {
            if new_names.contains(to) {
                return Err("Trying to rename 2 files to the same name".to_owned());
            }
            new_names.push(to.clone());
        }
        if to.is_none() && link.is_none() {
            continue;
        }
        plan.names.push(OsString::from(&row.name));
        plan.directories
            .push(row.face == Some(oso_core::syntax::Highlight::DiredDirectory));
        plan.changes.push(Change { to, link });
    }
    Ok((!plan.changes.is_empty()).then_some(plan))
}

/// The fields of the rows of a listing whose first row is on line `header`: each name a row
/// shows exactly, `.` and `..` left out, with its link's target if the row shows that exactly
/// too.
pub(super) fn name_fields(header: usize, rows: &[Row]) -> Vec<NameField> {
    (rows.iter().enumerate())
        .filter(|(_, row)| row.name != "." && row.name != "..")
        .filter_map(|(index, row)| {
            let name = row.name.to_str()?;
            let exact = !name.contains(['\n', '\r', '\\']) && name.len() == row.name_len;
            exact.then_some(NameField {
                line: header + index,
                len: row.name_len,
                target: row.target_len,
            })
        })
        .collect()
}
