//! The directory editor's listings as they come back (ADR 0134): each one shown if it is the
//! newest for its buffer, now or once the editor's text may change, with each window's point
//! kept on its name, or on the header; and the watcher's looks at shown listings' directories.
//!
//! Must not depend on: key presses or how a frame is drawn. What a listing replaces, and one no
//! longer wanted, is freed off the UI thread, and no name is looked for row by row but the one a
//! command asked for, once the whole listing is in.

use std::path::PathBuf;
use std::sync::Arc;

use oso_core::buffer::{BufferId, FileStamp};
use oso_core::editor::{Listing as Record, ListingShown};
use oso_core::window::WindowId;

use super::App;
use crate::dired::{self, Answer, Row};

impl App {
    /// A lister's thread built a listing: shows it if it is the newest for its buffer, now or
    /// once the editor's text may change. Returns whether a frame is needed.
    pub(in crate::app) fn dired_answered(&mut self, answer: Answer) -> bool {
        let newest = self
            .dired
            .by_buffer
            .get(&answer.buffer)
            .is_some_and(|listing| listing.generation == answer.generation);
        if !newest {
            self.freer.free(answer);
            return false;
        }
        // It waits too while the listing's names are being edited (`names`).
        if self.editor.reload_waits() || self.editor.listing_names_editing(answer.buffer) {
            let replaced = self.dired.waiting.insert(answer.buffer, answer);
            self.freer.free(replaced);
            return false;
        }
        self.show_built_listing(answer)
    }

    /// Shows the listings that waited, once nothing makes them wait.
    pub(super) fn show_waiting_listings(&mut self) {
        if self.dired.waiting.is_empty() || self.editor.reload_waits() {
            return;
        }
        let waiting: Vec<Answer> = (self.dired.waiting.drain())
            .map(|(_, answer)| answer)
            .collect();
        let mut shown = false;
        for answer in waiting {
            shown |= self.dired_answered(answer);
        }
        if shown {
            self.request_redraw();
        }
    }

    fn show_built_listing(&mut self, answer: Answer) -> bool {
        let built = match answer.built {
            Ok(built) => built,
            Err(why) => {
                self.editor
                    .message(format!("Cannot list the directory: {why}"));
                return false;
            }
        };
        let Some(listing) = self.dired.by_buffer.get_mut(&answer.buffer) else {
            self.freer.free(built);
            return false;
        };
        let sort = listing.options.sort;
        // A listing of the same directory again: each window stays on the name it was on, found
        // by what the rows are ordered by. One of another keeps no window's name.
        let refresh = listing.whole;
        let points = if refresh && built.done {
            self.editor.listing_points(answer.buffer)
        } else {
            Vec::new()
        };
        let old_rows = std::mem::replace(&mut listing.rows, Arc::clone(&built.rows));
        listing.rows_of.clone_from(&listing.directory);
        listing.identity = built.identity;
        listing.real = (built.resolved.as_ref()).and_then(|resolved| resolved.first().cloned());
        let old_header = std::mem::replace(&mut listing.header_lines, built.header_lines);
        let header = built.header_lines;
        // The name a command asked for, once the whole listing is in.
        let asked = if built.done {
            (listing.point.as_deref())
                .and_then(|name| dired::position_of_name(&built.rows, name))
                .map(|index| header + index)
                .or(listing.line)
        } else {
            None
        };
        let first = header + built.rows.len().min(2);
        let last = (header + built.rows.len()).saturating_sub(1);
        let line = asked.unwrap_or(first).min(last.max(header));
        let lines = if asked.is_none() {
            kept_lines(
                &points,
                (&old_rows, old_header),
                (&built.rows, header),
                sort,
            )
        } else {
            Vec::new()
        };
        let said = (built.remarked.as_ref()).and_then(|remarked| remarked.said.clone());
        let record = record_of(listing, &built);
        let stale = built.done && whole_listing_in(listing, built.remarked, built.stamp);
        // Kept, at O(1), so that what the listing replaces is freed off the UI thread.
        let old_text = (self.editor.buffer(answer.buffer))
            .map(|shown| (shown.text().clone(), shown.display()));
        let refused = self.editor.set_listing_text(
            answer.buffer,
            built.text,
            ListingShown {
                record,
                highlights: built.highlights,
                resolved: built.resolved,
                line,
                lines,
            },
        );
        // What the listing replaced is freed off this thread.
        self.freer.free((old_text, refused, old_rows));
        self.buffers_changed();
        if let Some(said) = said.filter(|_| built.done) {
            self.editor.message(said);
        }
        if stale {
            self.list_again(answer.buffer);
        }
        true
    }

    /// The directories of the shown listings, for the watcher, when they changed since it was
    /// last given them. Nothing is allocated while they have not.
    pub(in crate::app) fn listings_to_watch(&mut self) -> Option<Vec<(BufferId, PathBuf)>> {
        let shown = |id: &BufferId| self.editor.windows().any(|window| window.buffer() == *id);
        let watched = &self.dired.watched;
        let count = (self.dired.by_buffer.keys()).filter(|id| shown(id)).count();
        let same = count == watched.len()
            && watched.iter().all(|(id, directory)| {
                shown(id)
                    && (self.dired.by_buffer.get(id))
                        .is_some_and(|listing| listing.directory == *directory)
            });
        if same {
            return None;
        }
        let mut now: Vec<(BufferId, PathBuf)> = (self.dired.by_buffer.iter())
            .filter(|(id, _)| shown(id))
            .map(|(id, listing)| (*id, listing.directory.clone()))
            .collect();
        now.sort_unstable_by_key(|(id, _)| *id);
        self.dired.watched.clone_from(&now);
        Some(now)
    }

    /// What the watcher saw of the shown listings' directories: one that changed since it was
    /// listed is listed again, keeping each window's point on its name.
    pub(in crate::app) fn listing_stamps_seen(&mut self, seen: Vec<(BufferId, Option<FileStamp>)>) {
        let mut changed = Vec::new();
        for (id, stamp) in seen {
            let Some(listing) = self.dired.by_buffer.get_mut(&id) else {
                continue;
            };
            listing.seen = Some(stamp);
            // Once, until the listing asked for comes whole.
            if listing.stamp.is_some_and(|listed| listed != stamp) {
                listing.stamp = None;
                changed.push(id);
            }
        }
        for id in changed {
            self.list_again(id);
        }
    }
}

/// The line each window of `points` keeps in a new listing of the same directory, from the
/// rows and header lines shown before, `old`, to those shown now, `new`: the row of the name it
/// was on, found by what the rows are ordered by, or the header line it was on, as dired's
/// revert keeps point on the header. A window on a name gone keeps none.
pub(super) fn kept_lines(
    points: &[(WindowId, usize)],
    (old_rows, old_header): (&[Row], usize),
    (rows, header): (&[Row], usize),
    sort: dired::Sort,
) -> Vec<(WindowId, usize)> {
    points
        .iter()
        .filter_map(|(window, line)| {
            if *line < old_header {
                return Some((*window, (*line).min(header.saturating_sub(1))));
            }
            let old = old_rows.get(line - old_header)?;
            let index = dired::position(rows, sort, old)?;
            Some((*window, header + index))
        })
        .collect()
}

/// What the editor is told of `listing` as `built` shows it.
fn record_of(listing: &super::Listing, built: &dired::Built) -> Record {
    let options = &listing.options;
    let order = if options.sort.key == dired::switches::Key::Date {
        oso_core::editor::ListingOrder::Date
    } else {
        oso_core::editor::ListingOrder::Name
    };
    Record {
        directory: listing.directory.clone(),
        header_lines: built.header_lines,
        name_column: built.name_column,
        rows: built.rows.len(),
        details: options.details,
        order,
        note: options.note(),
        switches: options.switches.clone(),
        marked: built.marked,
        flagged: built.flagged,
    }
}

/// Notes that the whole listing asked for is in: what a command asked for is done, the marks
/// its remarks made, as `t` and `% m` asked, are the ones kept from now on, and the stamp read
/// before it is the listing's. Whether the watcher saw the directory change while it was read.
fn whole_listing_in(
    listing: &mut super::Listing,
    remarked: Option<dired::Remarked>,
    stamp: Option<FileStamp>,
) -> bool {
    listing.point = None;
    listing.line = None;
    if let Some(remarked) = remarked {
        listing.marked = remarked.marked;
        listing.flagged = remarked.flagged;
        listing.remarks.clear();
    }
    listing.stamp = Some(stamp);
    listing.whole = true;
    listing.seen.is_some_and(|seen| seen != stamp)
}
