//! How a [`WrapSnapshot`] follows an edit (ADR 0100): it rewraps from the row before the
//! edit, until a row starts where one did before, past the edit and at the same column
//! modulo the tab width, and splices those rows in place of the old ones.
//!
//! Must not depend on: windows or the renderer; it reads the display snapshot after the edit
//! and the rows from before it.

use super::ahead::Ahead;
use super::breaks;
use super::provisional::provisional;
use super::{Builder, Bytes, Row, RowStream, Start, WrapItem, WrapSnapshot};
use crate::display_map::{DisplayPoint, DisplaySnapshot, MAX_CLUSTER_BYTES, PrefixRule};
use crate::rope::RopeEdit;
use crate::sum_tree::Bias;

use std::ops::Range;

impl WrapSnapshot {
    /// The rows after `edit`, which made `display` from `before`, the snapshot these rows
    /// were made or last edited with. Rewraps from the row before the edit until a row starts
    /// where one did before, past the edit, at the same column modulo the tab width if a tab
    /// follows on its line; every row after that is as it was.
    pub fn edited(
        &self,
        before: &DisplaySnapshot,
        display: &DisplaySnapshot,
        edit: &RopeEdit,
    ) -> Self {
        let mut unlimited = usize::MAX;
        self.edited_within(before, display, edit, &mut unlimited).0
    }

    /// [`WrapSnapshot::edited`] reading at most `budget` bytes of rows, which it takes from.
    /// Past the budget it keeps the old rows, joined to the new ones by provisional rows, and
    /// returns the stale range, from where it stopped to the old row it joined, for a
    /// [`WrapJob`](super::WrapJob) to rewrap on until its rows meet the old ones (ADR 0100,
    /// ADR 0102). A window takes a command's budget
    /// from [`COMMAND_BUDGET`](super::COMMAND_BUDGET).
    pub fn edited_within(
        &self,
        before: &DisplaySnapshot,
        display: &DisplaySnapshot,
        edit: &RopeEdit,
        budget: &mut usize,
    ) -> (Self, Option<Range<usize>>) {
        let never = || false;
        self.edited_unless((before, display), edit, budget, (&never, true))
            .map_or_else(
                || (self.clone(), Some(edit.new.clone())),
                |(wrap, stale, _)| (wrap, stale),
            )
    }

    /// [`WrapSnapshot::edited_within`], or `None` once `stop` says so, which it asks every
    /// [`STOP_ROWS`](super::STOP_ROWS) rows. Unless `rows_from_before`, the old rows may be
    /// provisional ones, kept from before an edit, whose tabs had other columns, so that no
    /// rewrap stops where a tab follows on the line.
    fn edited_unless(
        &self,
        (before, display): (&DisplaySnapshot, &DisplaySnapshot),
        edit: &RopeEdit,
        budget: &mut usize,
        (stop, rows_from_before): (&dyn Fn() -> bool, bool),
    ) -> Option<(Self, Option<Range<usize>>, usize)> {
        let old_end = self.tree.summary().bytes;
        if old_end == 0 {
            let (wrap, stale) = self.filled(display, budget);
            return Some((wrap, stale, display.len()));
        }
        let delta = edit.new.len() as isize - edit.old.len() as isize;
        let from = self.rewrap_start(display, edit.old.start.min(old_end));
        let mut fresh = Vec::new();
        // Where the old rows take over, in the old offsets, or the end.
        let mut until = old_end;
        let mut stale = None;
        if *budget == 0 {
            let (wrap, stale) = self.spent((before, display), edit.old.clone(), (delta, 0));
            return Some((wrap, stale, edit.new.end));
        } else {
            *budget = budget.saturating_sub(super::job::SPLICE_COST);
            let mut stream = RowStream::new(display, from, self.fit);
            let mut ahead = Ahead::default();
            while let Some(row) = stream.next() {
                if fresh.len() % super::STOP_ROWS == super::STOP_ROWS - 1 && stop() {
                    return None;
                }
                fresh.push(Fresh::Row(row));
                *budget = budget.saturating_sub(row.len as usize);
                let (at, column) = stream.position();
                let line = stream.line;
                // Never inside a placeholder, where the column is not the offset's (ADR 0229).
                if at > edit.new.end && !stream.inside_placeholder() {
                    let old = at.checked_add_signed(-delta).unwrap_or(0);
                    if self.starts_row_at(
                        (before, display),
                        (old, at),
                        (DisplayPoint::new(line, column), rows_from_before),
                        &mut ahead,
                    ) {
                        until = old;
                        break;
                    }
                }
                // Nor joined there: its rows of no bytes would be neither new nor old.
                if *budget == 0 && at < display.len() && !stream.inside_placeholder() {
                    let near = if at > edit.new.end {
                        at.checked_add_signed(-delta).unwrap_or(0)
                    } else {
                        edit.old.end
                    };
                    let (join, range) =
                        self.join_old((before, display), (at, near), delta, &mut fresh);
                    (until, stale) = (join, Some(range));
                    break;
                }
            }
        }
        let mut tree = self.tree.clone();
        let (first, last, items) = self.splice(before, (from, until), &fresh);
        tree.replace_items(Bytes(first)..Bytes(last), items);
        let wrap = Self {
            tree,
            fit: self.fit,
        };
        Some((wrap, stale, until.checked_add_signed(delta).unwrap_or(0)))
    }

    /// The rows after edits of `old`, rows that `before` showed, which changed its length by
    /// `delta` and made `display`, with a command's budget spent: the old rows around them
    /// stay, and the rows from the one that held their start to the first old boundary past
    /// their end are provisional, read by no rule; from their line's start where that line's
    /// scale changed ([`Self::spent_from`]). Returns them and the stale range, from the row
    /// before, which kinsoku may change too, in `display`'s offsets.
    ///
    /// What precedes `old` in these rows reads as in `before`, and in `display` it lies `base`
    /// further on, as other edits there, not yet followed, may have moved it.
    pub(super) fn spent(
        &self,
        (before, display): (&DisplaySnapshot, &DisplaySnapshot),
        old: Range<usize>,
        (delta, base): (isize, isize),
    ) -> (Self, Option<Range<usize>>) {
        let old_end = self.tree.summary().bytes;
        if old_end == 0 || display.len() == 0 {
            return self.filled(display, &mut 0);
        }
        let now = |at: usize| at.checked_add_signed(base).unwrap_or(0);
        let start = self.spent_from((before, display), old.start.min(old_end), now);
        let row = self.outside_placeholder(self.row_of(before, start));
        let from = self.row_span(before, row).0;
        let stale_from = match row.checked_sub(1).map(|row| self.row_span(before, row)) {
            Some((start, _, true)) => start,
            _ => from,
        };
        let moved = |at: usize| now(at.checked_add_signed(delta).unwrap_or(0));
        let join = self.join_boundary((before, display), old.end.min(old_end), moved);
        let join_now = now(join.checked_add_signed(delta).unwrap_or(0)).max(now(from));
        let mut fresh = Vec::new();
        provisional(display, (now(from), join_now), &mut fresh);
        let mut tree = self.tree.clone();
        let (first, last, items) = self.splice(before, (from, join), &fresh);
        tree.replace_items(Bytes(first)..Bytes(last), items);
        let wrap = Self {
            tree,
            fit: self.fit,
        };
        (wrap, Some(now(stale_from)..join_now))
    }

    /// Where [`Self::spent`]'s provisional rows for an edit at `at` of `before` start: the row
    /// that holds `at`, or the first of its line where the line, at `now(at)` in `display`, is
    /// drawn at a scale and its rows here are not, or the other way, as every row of that line
    /// kept would be of the wrong weight (ADR 0246). O(1) with no scaled line, else O(log n).
    fn spent_from(
        &self,
        (before, display): (&DisplaySnapshot, &DisplaySnapshot),
        at: usize,
        now: impl Fn(usize) -> usize,
    ) -> usize {
        if self.scaled_rows() == 0 && !display.has_scaled_lines() {
            return at;
        }
        let line = display
            .offset_to_display_point(now(at).min(display.len()))
            .row;
        if self.row_scaled(self.row_of(before, at)) == display.line_scaled(line) {
            return at;
        }
        let point = before.offset_to_display_point(at);
        before.display_point_to_offset(DisplayPoint::new(point.row, 0), Bias::Left)
    }

    /// The rows of `display` where these, of an empty buffer, have no bytes to place a splice by,
    /// and what is stale of them: wrapped if they are within `budget`, which it takes from, and
    /// provisional past it, all of them stale, as a transcript's earlier turns or a yank may be
    /// of any length.
    fn filled(
        &self,
        display: &DisplaySnapshot,
        budget: &mut usize,
    ) -> (Self, Option<Range<usize>>) {
        let len = display.len();
        if len <= *budget || !self.wraps() {
            *budget -= len.min(*budget);
            return (Self::with_fit(display, self.fit), None);
        }
        (Self::provisional(display, self.fit), Some(0..len))
    }

    /// Joins the new rows, which reach `at`, to the old ones at the first old row boundary at
    /// or after `near`, with provisional rows between. Returns that boundary, in the old
    /// offsets, and the stale range a job should rewrap from: to the boundary, past which the
    /// job goes on until its rows meet the old ones.
    pub(super) fn join_old(
        &self,
        (before, display): (&DisplaySnapshot, &DisplaySnapshot),
        (at, near): (usize, usize),
        delta: isize,
        fresh: &mut Vec<Fresh>,
    ) -> (usize, Range<usize>) {
        let old_end = self.tree.summary().bytes;
        let moved = |at: usize| at.checked_add_signed(delta).unwrap_or(0);
        let join = self.join_boundary((before, display), near.min(old_end), moved);
        let join_new = join.checked_add_signed(delta).unwrap_or(0).max(at);
        provisional(display, (at, join_new), fresh);
        (join, at..join_new)
    }

    /// The rows with those of `range` in `display` wrapped again, as a stale range is, and
    /// where the rewrap reached, past which the rows are as before; or `None` once `stop` says
    /// so.
    pub(super) fn rewrapped_unless(
        &self,
        display: &DisplaySnapshot,
        range: Range<usize>,
        stop: &dyn Fn() -> bool,
    ) -> Option<(Self, usize)> {
        let edit = RopeEdit {
            old: range.clone(),
            new: range,
        };
        let mut unlimited = usize::MAX;
        let (wrap, _, reached) =
            self.edited_unless((display, display), &edit, &mut unlimited, (stop, false))?;
        Some((wrap, reached))
    }

    /// Where provisional rows from an edit before `near` join the old rows: [`Self::old_boundary`],
    /// or, where a line is drawn at a scale in `before` or `display`, the first old line start at
    /// or after it that `now` puts at a line's start in `display` too, as the old rows of a line
    /// whose scale changed, or that a fold joined to one, are of the wrong width and weight
    /// (ADR 0246). A line that starts there after the edit kept its text, so its scale. A fold
    /// that hides the line break before it joins it to the line above even where the edit
    /// ends at it, as the fold ends where another fold of that line's text starts.
    fn join_boundary(
        &self,
        (before, display): (&DisplaySnapshot, &DisplaySnapshot),
        near: usize,
        now: impl Fn(usize) -> usize,
    ) -> usize {
        let mut join = self.old_boundary(before, near);
        let scaling =
            self.scaled_rows() > 0 || before.has_scaled_lines() || display.has_scaled_lines();
        if !scaling {
            return join;
        }
        let (end, len) = (self.tree.summary().bytes, display.len());
        while join < end {
            let point = before.offset_to_display_point(join);
            let at = now(join);
            if point.column == 0 && (at >= len || starts_line(display, at)) {
                return join;
            }
            // The next line's start, past the end after the last line.
            join = match point.row + 1 < before.row_count() {
                true => super::line_end(before, point.row, before.len()).max(join + 1),
                false => end,
            };
        }
        end
    }

    /// The first place at or after `near` where a row started in `before`, which these rows
    /// were made with. Reads the tree alone in an item of rows.
    pub(super) fn old_boundary(&self, before: &DisplaySnapshot, near: usize) -> usize {
        let mut cursor = self.tree.cursor::<(Bytes, Start)>();
        cursor.seek(&Bytes(near), Bias::Right);
        let start = cursor.start().1;
        match cursor.item() {
            None => self.tree.summary().bytes,
            Some(WrapItem::Lines { .. }) => {
                // Only where its line starts: a line break of two bytes is one cluster.
                let point = before.offset_to_display_point(near);
                let line_start = before.display_point_to_offset(point, Bias::Left);
                if point.column == 0 && line_start == near {
                    near
                } else {
                    super::line_end(before, point.row, before.len())
                }
            }
            Some(WrapItem::Rows(rows)) => {
                let mut at = start.bytes;
                for row in rows.iter() {
                    // Not inside a placeholder, whose column is not its offset's (ADR 0229).
                    if at >= near && row.back == 0 {
                        return at;
                    }
                    at += row.len as usize;
                }
                at
            }
        }
    }

    /// Where a rewrap for an edit at `at` starts: the row before the one that holds `at`,
    /// on the same logical line, and further back while those rows hold too few clusters for
    /// kinsoku's reach, or while a row before reaches `at`. `at` and what precedes it read the
    /// same in `display` as before.
    ///
    /// That holds because `at` starts the chunks the rope rebuilt, which takes the chunk that
    /// ends at the edit too, and no display cluster crosses into them from before: an
    /// invisible or an escape is a cluster of its own. A row before `at` can then change only
    /// at its end, where kinsoku and a hanging space read up to [`breaks::KINSOKU_REACH`]
    /// clusters into the next row, which the rows stepped back over cover. A row that broke at
    /// the last break before a stretch with none, as `aa` before `あ。。  。`, reads on to the
    /// cluster that does not fit and one more: a break the edit makes there moves its end
    /// (ADR 0125).
    ///
    /// Where rows are indented, or lines have prefixes (ADR 0237), an edit of what a line's
    /// indent or prefixes are read from starts at the line's start (`indent.rs`), as does one
    /// that made its line drawn at a scale or no longer (ADR 0246).
    pub(super) fn rewrap_start(&self, display: &DisplaySnapshot, at: usize) -> usize {
        let point = display.offset_to_display_point(at);
        let fit = self.fit.of_line(display, point.row);
        // A line's prefixes are read from its start, its bullet's end within half a row.
        let reach = match display.prefix_rule() {
            PrefixRule::None => fit.reach(),
            PrefixRule::Org => fit.wraps().then(|| fit.most()),
        };
        if reach.is_some_and(|reach| point.column <= reach) || self.scale_changed(display, at) {
            let line = DisplayPoint::new(point.row, 0);
            return display.display_point_to_offset(line, Bias::Left);
        }
        let mut row = self.outside_placeholder(self.row_of(display, at));
        let mut start = self.row_span(display, row).0;
        // A row reads the cluster at `at` when the one before it starts within the row's
        // width: no cluster before that one overflows it. Left of a zero-cell cluster this
        // finds an earlier one, which steps back over more rows, never fewer.
        let before_at = point
            .column
            .checked_sub(1)
            .and_then(|column| {
                display
                    .clusters(DisplayPoint::new(point.row, column))
                    .next()
            })
            .map(|cluster| cluster.column);
        let reads_at = |row_start: usize| {
            before_at.is_some_and(|column| {
                column.saturating_sub(display.offset_to_display_point(row_start).column)
                    <= fit.width
            })
        };
        let (mut steps, mut short) = (0, true);
        while row > 0 {
            let (before, end, continues) = self.row_span(display, row - 1);
            if !continues || !((short && steps <= breaks::KINSOKU_REACH) || reads_at(before)) {
                break;
            }
            row -= 1;
            start = before;
            steps += 1;
            // A row longer than two clusters can be holds more than two.
            short = end - before <= 2 * MAX_CLUSTER_BYTES
                && display
                    .clusters(display.offset_to_display_point(before))
                    .take_while(|cluster| cluster.offset < end)
                    .nth(breaks::KINSOKU_REACH)
                    .is_none();
        }
        // Not inside a placeholder, whose column is not its offset's (ADR 0229).
        match self.outside_placeholder(row) {
            outside if outside < row => self.row_span(display, outside).0,
            _ => start,
        }
    }

    /// Whether the line that holds `at` in `display` is drawn at a scale where its row here was
    /// not, or the other way (ADR 0246). O(1) with no scaled line before or now.
    fn scale_changed(&self, display: &DisplaySnapshot, at: usize) -> bool {
        if self.scaled_rows() == 0 && !display.has_scaled_lines() {
            return false;
        }
        let line = display.offset_to_display_point(at).row;
        self.row_scaled(self.row_of(display, at)) != display.line_scaled(line)
    }

    /// Whether a row started at `old` in `before`, as one now starts at `at`, the same place
    /// in `display` after the edit with what precedes it unchanged, at `point`. Past a tab on
    /// the line, the columns must also agree modulo the tab width, for its cells to. Where rows
    /// are indented, the line's indent must be as it was, or `at` start a line; where lines
    /// have prefixes (ADR 0237), its prefixes must be as they were, at a line's start too. Its
    /// line must be drawn at the scale it was (ADR 0246).
    fn starts_row_at(
        &self,
        (before, display): (&DisplaySnapshot, &DisplaySnapshot),
        (old, at): (usize, usize),
        (point, rows_from_before): (DisplayPoint, bool),
        ahead: &mut Ahead,
    ) -> bool {
        // Where lines have prefixes, a heading's level moves every line to the next heading.
        let prefixed =
            display.prefix_rule() != PrefixRule::None || before.prefix_rule() != PrefixRule::None;
        let scaled = (before.has_scaled_lines() || display.has_scaled_lines())
            .then(|| display.line_scaled(display.offset_to_display_point(at).row));
        let mut cursor = self.tree.cursor::<(Bytes, Start)>();
        cursor.seek(&Bytes(old), Bias::Right);
        let start = cursor.start().1;
        match cursor.item() {
            None => false,
            Some(WrapItem::Lines { .. }) => {
                scaled != Some(true)
                    && (old == start.bytes || display.offset_to_display_point(at).column == 0)
                    && (!prefixed
                        || (rows_from_before
                            && ahead.same_indent(self.fit, (before, display), (old, point.row))))
            }
            Some(WrapItem::Rows(rows)) => {
                let mut row_start = start.bytes;
                for index in 0..rows.len() {
                    if row_start == old {
                        if rows[index].back > 0
                            || scaled.is_some_and(|scaled| scaled != rows[index].scaled())
                        {
                            return false;
                        }
                        if (prefixed || (point.column > 0 && self.fit.reach().is_some()))
                            && !(rows_from_before
                                && ahead.same_indent(self.fit, (before, display), (old, point.row)))
                        {
                            return false;
                        }
                        if !Self::tab_follows(&mut cursor, (index, old), &mut ahead.tabs) {
                            return true;
                        }
                        if !rows_from_before {
                            return false;
                        }
                        let tab_width = display.tab_width().get() as usize;
                        let was = before.offset_to_display_point(old).column;
                        return was % tab_width == point.column % tab_width;
                    }
                    row_start += rows[index].len as usize;
                }
                false
            }
        }
    }

    /// The items that replace the old rows from `from` to `until`, both old offsets where a
    /// row starts, with `fresh`: the old items that hold them, cut where `from` and `until`
    /// fall, around the new rows. Returns the old items' range with them. It reads `before`,
    /// which these rows were made with, at no offset past `until`, so that rows further on may
    /// already follow other edits.
    pub(super) fn splice(
        &self,
        before: &DisplaySnapshot,
        (from, until): (usize, usize),
        fresh: &[Fresh],
    ) -> (usize, usize, Vec<WrapItem>) {
        let mut cursor = self.tree.cursor::<(Bytes, Start)>();
        cursor.seek(&Bytes(from), Bias::Right);
        if cursor.item().is_none() {
            cursor.seek(&Bytes(from), Bias::Left);
        }
        let head = cursor.start().1;
        // Whether a line starts at the item, as the row before it says.
        let starts_line = head
            .rows
            .checked_sub(1)
            .is_none_or(|row| !self.row_span(before, row).2);
        let mut builder = Builder::new(starts_line);
        match cursor.item() {
            Some(WrapItem::Lines { .. }) if from > head.bytes => {
                let lines = before.offset_to_display_point(from).row - head.lines;
                builder.lines(u32::try_from(lines).unwrap_or(u32::MAX), from - head.bytes);
            }
            Some(WrapItem::Rows(rows)) => {
                let mut at = head.bytes;
                // Rows wholly inside a placeholder have no bytes, and start where the row at
                // `from` does when that is the fold's end: they come before it (ADR 0229).
                for row in rows.iter().take_while(|row| {
                    let before = at < from || (at == from && row.inside_only());
                    at += row.len as usize;
                    before
                }) {
                    builder.row(*row);
                }
            }
            _ => {}
        }
        for piece in fresh {
            match *piece {
                Fresh::Row(row) => builder.row(row),
                Fresh::Lines(lines, bytes) => builder.lines(lines, bytes),
            }
        }
        let old_end = self.tree.summary().bytes;
        let mut last = old_end;
        if until < old_end {
            let mut cursor = self.tree.cursor::<(Bytes, Start)>();
            cursor.seek(&Bytes(until), Bias::Right);
            let tail = cursor.start().1;
            let item_end = tail.bytes + cursor.item_summary().map_or(0, |summary| summary.bytes);
            last = item_end;
            match cursor.item() {
                Some(WrapItem::Lines { lines, .. }) if until > tail.bytes => {
                    // The item's lines past `until`: its own count, less those before.
                    let passed = before.offset_to_display_point(until).row - tail.lines;
                    let remaining = (*lines as usize).saturating_sub(passed);
                    builder.lines(
                        u32::try_from(remaining).unwrap_or(u32::MAX),
                        item_end - until,
                    );
                }
                Some(WrapItem::Rows(rows)) => {
                    let mut at = tail.bytes;
                    for row in rows.iter() {
                        // Those inside a placeholder that ends at `until` come before it, so
                        // `fresh` has them.
                        if at > until || (at == until && !row.inside_only()) {
                            builder.row(*row);
                        }
                        at += row.len as usize;
                    }
                }
                Some(WrapItem::Lines { .. }) | None => last = until,
            }
            if last > until {
                // Items of no bytes after the last one cut are in the range too, and go back:
                // the empty line after a last line break, and rows inside a placeholder.
                cursor.next();
                while let Some(item) = cursor.item() {
                    match item {
                        WrapItem::Lines { lines, bytes: 0 } => builder.lines(*lines, 0),
                        // With a block below it, that line is a row of its own (ADR 0250). So
                        // is a part of a fold's placeholder that wraps, past the buffer's end
                        // when the fold reaches it: a row of no bytes, at the fold's end.
                        WrapItem::Rows(rows) if rows.iter().all(|row| row.len == 0) => {
                            rows.iter().for_each(|row| builder.row(*row));
                        }
                        _ => break,
                    }
                    cursor.next();
                }
            }
        }
        (head.bytes, last, builder.finish())
    }
}

/// What a rewrap puts in place of old rows: rows, or provisional lines of one row each.
#[derive(Clone, Copy)]
pub(super) enum Fresh {
    Row(Row),
    Lines(u32, usize),
}

/// Whether a line of `display` starts at `at`. Column 0 alone does not say so: an offset a fold
/// hides reads as its fold's start, which may be a line's, as where a fold that ends there
/// meets the next one (ADR 0229). O(log n).
pub(super) fn starts_line(display: &DisplaySnapshot, at: usize) -> bool {
    let point = display.offset_to_display_point(at);
    point.column == 0 && display.display_point_to_offset(point, Bias::Left) == at
}
