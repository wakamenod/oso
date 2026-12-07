//! Going to a listing's rows and opening what they name (ADR 0134): `RET` and `o`, `C-o`
//! showing a row in another window with the listing still selected, `j` to a row by its name,
//! and `>` and `<` by directory rows.
//!
//! Must not depend on: key presses or how a frame is drawn. A row is found in the row table,
//! never in the text.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::rope::Rope;

use super::super::App;
use super::lexically_clean;
use crate::dired::{self, Row};

impl App {
    /// Opens what the row at `line` of `buffer` names.
    pub(super) fn visit_listed_row(&mut self, buffer: BufferId, line: usize, other_window: bool) {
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

    /// Shows what the row at `line` of `buffer` names in another window, as dired's `C-o`: a file
    /// as `o` opens it, a directory as a listing, `..` with point on the one left; the listing's
    /// window stays selected.
    pub(super) fn display_listed_row(&mut self, buffer: BufferId, line: usize) {
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        if listing.rows_of != listing.directory {
            return self.editor.message("Still listing the directory");
        }
        let Some(row) = listing.row_at(line).cloned() else {
            return self.editor.message("No file on this line");
        };
        let Some(shown) = displayed(&listing.directory, &row) else {
            return self.editor.message("No directory above");
        };
        let here = self.editor.tiled().0.id();
        self.select_window_for_row();
        if self.editor.tiled().0.id() == here {
            // No window to show it in: the split said why.
            return;
        }
        match shown {
            Displayed::Listing(path, point) => self.open_listing_of(&path, point),
            Displayed::File(path) => {
                self.editor.request_visit(path, oso_core::load::UNASKED);
                self.serve_files();
            }
        }
        self.editor.select_window(here);
    }

    /// Moves the selected window's cursors to the name of the row that names `path`, as dired's
    /// `j` does: an entry of the directory listed, spelled as its row's name is, relative to the
    /// directory or absolute. Any other path, as one in a directory below or `.`, moves nothing
    /// and says nothing, as in Emacs.
    pub(super) fn goto_listed_file(&mut self, buffer: BufferId, path: &Path) {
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
        let Some(record) = self.editor.listing(buffer).cloned() else {
            return;
        };
        move_cursors(&mut self.editor, buffer, |text, _| {
            Some(record.name_start(text, line))
        });
    }

    /// Moves each of the selected window's cursors `count` directory rows down, or up for a
    /// negative count, as dired's `>` and `<` do: `.` and `..` are directories, a link to one is
    /// not. Down, a row at whose start a cursor stands counts, as dired's search finds it there.
    /// A cursor with no such row stays; with none for any, it says so.
    pub(super) fn move_by_dirlines(&mut self, buffer: BufferId, count: isize) {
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
        let found = move_cursors(&mut self.editor, buffer, |text, cursor| {
            let point = text.offset_to_point(cursor);
            let from = if point.column == 0 && count > 0 {
                point.row
            } else {
                point.row + 1
            };
            let line = nth_dirline(&rows, header, from, count)?;
            Some(record.name_start(text, line))
        });
        if found == Some(false) {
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
}

/// What `C-o` shows for a row of a listing of `directory`.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Displayed {
    /// A directory's listing, with point on this name if given.
    Listing(PathBuf, Option<OsString>),
    /// A file, as `o` opens it.
    File(PathBuf),
}

/// What `C-o` shows for `row` of a listing of `directory`: `.` the directory itself, `..` the
/// one above with point on the one left, a row that enters a directory its listing, and any
/// other row its file. `None` for `..` of a directory with nothing above.
pub(super) fn displayed(directory: &Path, row: &Row) -> Option<Displayed> {
    if row.name == "." {
        return Some(Displayed::Listing(directory.to_path_buf(), None));
    }
    if row.name == ".." {
        let (parent, name) = (directory.parent()?, directory.file_name()?);
        return Some(Displayed::Listing(
            parent.to_path_buf(),
            Some(name.to_os_string()),
        ));
    }
    let path = directory.join(&row.name);
    Some(if row.enters {
        Displayed::Listing(path, None)
    } else {
        Displayed::File(path)
    })
}

/// The line of the `count`th directory row of `rows`, whose first is on line `header`, from
/// line `from` down, or before line `from - 1` up for a negative count: `.` and `..` among
/// them, no link. `count` 0 is the row of line `from - 1`, if it is one.
pub(super) fn nth_dirline(rows: &[Row], header: usize, from: usize, count: isize) -> Option<usize> {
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

/// Moves each of the selected window's cursors, if it shows `buffer`, to the offset `to` gives
/// for the text and the cursor's offset, or leaves it for `None`. Then the window scrolls by the
/// fewest rows that show its primary cursor: the dispatcher followed the cursor when the command
/// ended, before the host served its request, so a row out of view would leave the cursor
/// unseen. Whether any cursor had somewhere to go, or `None` if the window shows another buffer.
pub(super) fn move_cursors(
    editor: &mut Editor,
    buffer: BufferId,
    mut to: impl FnMut(&Rope, usize) -> Option<usize>,
) -> Option<bool> {
    let (window, shown) = editor.current_mut();
    if window.buffer() != buffer {
        return None;
    }
    let text = shown.text().clone();
    let mut found = false;
    let update = window.selections.update(|selection| {
        if let Some(offset) = to(&text, selection.cursor) {
            found = true;
            selection.cursor = offset;
            selection.goal = None;
        }
        Ok::<(), ()>(())
    });
    if update.changed {
        editor.follow_cursor();
    }
    Some(found)
}

/// The index of the row of `rows`, a listing of `directory`, that names `path`, made absolute
/// from `directory` and cleaned by its words, as Emacs's `expand-file-name` does: an entry of
/// `directory` whose name is spelled as the row's, case and all. `.`, `..` and a path in a
/// directory below name none.
pub(super) fn entry_named(directory: &Path, rows: &[Row], path: &Path) -> Option<usize> {
    let path = lexically_clean(path, directory);
    if path.parent()? != directory {
        return None;
    }
    dired::position_of_name(rows, path.file_name()?)
}
