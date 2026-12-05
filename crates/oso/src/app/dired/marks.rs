//! A listing's marks (ADR 0134): the names marked, kept by the app for each listing, and shown
//! as a `*` in each marked row's first column.
//!
//! Must not depend on: key presses or how a frame is drawn. `m`, `u` and `DEL` change one
//! character a row on the UI thread; `U` and `t`, which may change every row, have the lister's
//! thread build the listing again, so no pass over the rows runs here.

use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::editor::{RowKind, RowMark};
use oso_core::syntax::Highlight;

use super::App;

impl App {
    /// Marks the rows at `lines` of `buffer`, or unmarks them; `.` and `..` are never marked.
    /// How many rows changed, or `None` if the listing could not be marked.
    pub(super) fn mark_listed_rows(
        &mut self,
        buffer: BufferId,
        lines: &[usize],
        on: bool,
    ) -> Option<usize> {
        let listing = self.dired.by_buffer.get_mut(&buffer)?;
        if listing.rows_of != listing.directory {
            self.editor.message("Still listing the directory");
            return None;
        }
        let mut rows = Vec::new();
        let mut delta: isize = 0;
        for &line in lines {
            let Some(row) = listing.row_at(line) else {
                continue;
            };
            if row.name == "." || row.name == ".." {
                continue;
            }
            let (name, face, name_len) = (row.name.clone(), row.face, row.name_len);
            let marked = Arc::make_mut(&mut listing.marked);
            let changed = if on {
                marked.insert(name)
            } else {
                marked.remove(&name)
            };
            if changed {
                delta += if on { 1 } else { -1 };
                rows.push(RowMark {
                    line,
                    marked: on,
                    face,
                    name_len,
                });
            }
        }
        if rows.is_empty() {
            return Some(0);
        }
        let before = self
            .editor
            .listing(buffer)
            .map_or(0, |record| record.marked);
        let now = before.saturating_add_signed(delta);
        self.editor.set_listing_marks(buffer, &rows, now);
        self.request_redraw();
        Some(rows.len())
    }

    /// Marks the rows of `kind` among those at `lines`, or every row with none, or unmarks
    /// them, and says how many changed, as dired's `* /` and `* @` do. One pass over the rows,
    /// as `m` over a region of them makes.
    pub(super) fn mark_listed_kind(
        &mut self,
        buffer: BufferId,
        kind: RowKind,
        lines: Option<&[usize]>,
        on: bool,
    ) {
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        let header = listing.header_lines;
        let of_kind = |row: &crate::dired::Row| match kind {
            RowKind::Directory => {
                row.face == Some(Highlight::DiredDirectory) && row.name != "." && row.name != ".."
            }
            RowKind::Link => matches!(
                row.face,
                Some(Highlight::DiredSymlink | Highlight::DiredBrokenSymlink)
            ),
        };
        let chosen: Vec<usize> = match lines {
            Some(lines) => (lines.iter().copied())
                .filter(|line| {
                    line.checked_sub(header)
                        .and_then(|index| listing.rows.get(index))
                        .is_some_and(of_kind)
                })
                .collect(),
            None => (listing.rows.iter().enumerate())
                .filter(|(_, row)| of_kind(row))
                .map(|(index, _)| header + index)
                .collect(),
        };
        let Some(changed) = self.mark_listed_rows(buffer, &chosen, on) else {
            return;
        };
        let noun = match kind {
            RowKind::Directory => "directory file",
            RowKind::Link => "symbolic link",
        };
        let plural = if changed == 1 { "" } else { "s" };
        let un = if on { "" } else { "un" };
        self.editor
            .message(format!("{changed} {noun}{plural} {un}marked"));
        self.request_redraw();
    }

    /// Unmarks every row of `buffer`, listing it again with no marks, and says how many were
    /// marked, as dired's `U` does.
    pub(super) fn unmark_all(&mut self, buffer: BufferId) {
        let Some(listing) = self.dired.by_buffer.get_mut(&buffer) else {
            return;
        };
        let removed = self
            .editor
            .listing(buffer)
            .map_or(0, |record| record.marked);
        self.editor.message(if removed == 1 {
            "1 mark removed".to_owned()
        } else {
            format!("{removed} marks removed")
        });
        listing.marked = Arc::default();
        listing.invert = false;
        self.list_again(buffer);
    }

    /// Marks every row of `buffer` not marked and unmarks those that are, as the lister's thread
    /// lists it again.
    pub(super) fn toggle_marks(&mut self, buffer: BufferId) {
        let Some(listing) = self.dired.by_buffer.get_mut(&buffer) else {
            return;
        };
        // Twice is no change.
        listing.invert = !listing.invert;
        self.list_again(buffer);
    }
}
