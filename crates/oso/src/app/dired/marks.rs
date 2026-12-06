//! A listing's marks (ADR 0134): the names marked and flagged for deletion, kept by the app for
//! each listing, and shown as a `*` or a `D` in each such row's first column.
//!
//! Must not depend on: key presses or how a frame is drawn. `m`, `d`, `u` and `DEL` change one
//! character a row on the UI thread; `U`, `M-DEL`, `t` and `% m`, which may change every row,
//! have the lister's thread build the listing again, so no pass over the rows runs here.

use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::editor::{ListingRequest, RowKind, RowMark, RowState};
use oso_core::syntax::Highlight;

use super::App;
use crate::dired::Remark;

impl App {
    /// Does what a command asked of a listing's marks, or gives back a request of another kind.
    pub(super) fn serve_mark_request(&mut self, request: ListingRequest) -> Option<ListingRequest> {
        match request {
            ListingRequest::Mark { buffer, lines, on } => {
                let state = if on {
                    RowState::Marked
                } else {
                    RowState::Unmarked
                };
                self.mark_listed_rows(buffer, &lines, state);
            }
            ListingRequest::Flag { buffer, lines } => {
                self.mark_listed_rows(buffer, &lines, RowState::Flagged);
            }
            ListingRequest::UnmarkAll { buffer, mark } => self.unmark_all(buffer, mark),
            ListingRequest::ToggleMarks { buffer } => self.toggle_marks(buffer),
            ListingRequest::MarkKind {
                buffer,
                kind,
                lines,
                on,
            } => self.mark_listed_kind(buffer, kind, lines.as_deref(), on),
            ListingRequest::MarkRegexp {
                buffer,
                pattern,
                lines,
                on,
            } => self.mark_listed_regexp(buffer, &pattern, lines.as_deref(), on),
            other => return Some(other),
        }
        None
    }

    /// Marks, flags or unmarks the rows at `lines` of `buffer`, as `state` says: a row is either
    /// marked or flagged, so that `m` on a flagged row marks it and `d` on a marked one flags it,
    /// as in dired; `.` and `..` are never marked. How many rows changed, or `None` if the
    /// listing could not be marked.
    pub(super) fn mark_listed_rows(
        &mut self,
        buffer: BufferId,
        lines: &[usize],
        state: RowState,
    ) -> Option<usize> {
        let listing = self.dired.by_buffer.get_mut(&buffer)?;
        if listing.rows_of != listing.directory {
            self.editor.message("Still listing the directory");
            return None;
        }
        let mut rows = Vec::new();
        let (mut marked_delta, mut flagged_delta): (isize, isize) = (0, 0);
        for &line in lines {
            let Some(row) = listing.row_at(line) else {
                continue;
            };
            if row.name == "." || row.name == ".." {
                continue;
            }
            let (name, face, name_len) = (row.name.clone(), row.face, row.name_len);
            let was = if listing.marked.contains(&name) {
                RowState::Marked
            } else if listing.flagged.contains(&name) {
                RowState::Flagged
            } else {
                RowState::Unmarked
            };
            if was == state {
                continue;
            }
            match was {
                RowState::Marked => {
                    Arc::make_mut(&mut listing.marked).remove(&name);
                    marked_delta -= 1;
                }
                RowState::Flagged => {
                    Arc::make_mut(&mut listing.flagged).remove(&name);
                    flagged_delta -= 1;
                }
                RowState::Unmarked => {}
            }
            match state {
                RowState::Marked => {
                    Arc::make_mut(&mut listing.marked).insert(name);
                    marked_delta += 1;
                }
                RowState::Flagged => {
                    Arc::make_mut(&mut listing.flagged).insert(name);
                    flagged_delta += 1;
                }
                RowState::Unmarked => {}
            }
            rows.push(RowMark {
                line,
                state,
                face,
                name_len,
            });
        }
        if rows.is_empty() {
            return Some(0);
        }
        let (marked, flagged) = self
            .editor
            .listing(buffer)
            .map_or((0, 0), |record| (record.marked, record.flagged));
        let now = (
            marked.saturating_add_signed(marked_delta),
            flagged.saturating_add_signed(flagged_delta),
        );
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
        let state = if on {
            RowState::Marked
        } else {
            RowState::Unmarked
        };
        let Some(changed) = self.mark_listed_rows(buffer, &chosen, state) else {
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

    /// Takes the mark `mark` off every row of `buffer`, `*` or `D`, or every mark with none,
    /// listing it again, and says how many it took off, as dired's `U` and `M-DEL` do. Any
    /// other character is on no row.
    pub(super) fn unmark_all(&mut self, buffer: BufferId, mark: Option<char>) {
        let Some(listing) = self.dired.by_buffer.get_mut(&buffer) else {
            return;
        };
        let (marked, flagged) = self
            .editor
            .listing(buffer)
            .map_or((0, 0), |record| (record.marked, record.flagged));
        let (unmark, unflag) = match mark {
            None => (true, true),
            Some('*') => (true, false),
            Some('D') => (false, true),
            Some(_) => (false, false),
        };
        let removed = usize::from(unmark) * marked + usize::from(unflag) * flagged;
        self.editor.message(if removed == 1 {
            "1 mark removed".to_owned()
        } else {
            format!("{removed} marks removed")
        });
        if !unmark && !unflag {
            return;
        }
        if unmark {
            listing.marked = Arc::default();
            listing.remarks.clear();
        }
        if unflag {
            listing.flagged = Arc::default();
        }
        self.list_again(buffer);
    }

    /// Marks every row of `buffer` neither marked nor flagged and unmarks the marked, as the
    /// lister's thread lists it again.
    pub(super) fn toggle_marks(&mut self, buffer: BufferId) {
        let Some(listing) = self.dired.by_buffer.get_mut(&buffer) else {
            return;
        };
        listing.remarks.push(Remark::Invert);
        self.list_again(buffer);
    }

    /// Marks the rows whose names match `pattern`, among those at `lines`, or every row with
    /// none, or unmarks them, as the lister's thread lists it again, which says how many
    /// changed (`% m`). The pattern compiles as query-replace's does: the `regex` crate's
    /// syntax, with smart case (ADR 0113).
    pub(super) fn mark_listed_regexp(
        &mut self,
        buffer: BufferId,
        pattern: &str,
        lines: Option<&[usize]>,
        on: bool,
    ) {
        let Some(listing) = self.dired.by_buffer.get_mut(&buffer) else {
            return;
        };
        if listing.rows_of != listing.directory {
            return self.editor.message("Still listing the directory");
        }
        let regex = match oso_core::editor::compile_regex(pattern) {
            Ok(regex) => Arc::new(regex),
            Err(why) => return self.editor.message(why),
        };
        let within = lines.map(|lines| {
            let names = (lines.iter())
                .filter_map(|line| listing.row_at(*line))
                .map(|row| row.name.clone())
                .collect();
            Arc::new(names)
        });
        listing.remarks.push(Remark::Regexp { regex, within, on });
        self.list_again(buffer);
    }
}
