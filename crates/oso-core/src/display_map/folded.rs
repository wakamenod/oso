//! Display lines over folds (ADR 0229, 1) and conceals (ADR 0244): what the
//! [`DisplaySnapshot`]'s points, columns and clusters are once folds hide text. A display line
//! is a buffer line with each run of hidden text that starts on it, and the rest of the line
//! the run ends on, joined to it; the run shows as its placeholder's cells. A conceal is a run
//! inside a line with no placeholder: it shows nothing and joins no line. An inlay hint (ADR
//! 0369) is a run that hides nothing and shows its text, in the drawn view alone. The pieces of
//! buffer lines between runs are read from the [`TabMap`](super::TabMap), each from the column the
//! pieces before it give, so that a tab after a run goes to the next stop of the display column,
//! as in Emacs.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state.
//!
//! Without folds, conceals and hints, none of this runs: the snapshot reads the TabMap as before.
//! Conceals are not folds to the rest: `hidden_run`, `folds_in` and `is_folded` see none.

use std::ops::Range;

use super::tab_map::{RowClusters, TabPoint};
use super::{CellKind, Clusters, DisplayCluster, DisplayPoint, DisplaySnapshot};
use crate::sum_tree::Bias;

/// A run of hidden text, folds that touch joined, as it shows: its ends on clusters' starts,
/// its first fold's placeholder and the placeholder's cells. Or an inlay hint, whose range is
/// empty and whose placeholder is its text (ADR 0369).
#[derive(Clone, Debug)]
struct Run<'a> {
    range: Range<usize>,
    placeholder: &'a str,
    cells: usize,
    /// What its cells are: a fold's placeholder's or a hint's.
    kind: CellKind,
}

/// A stretch of a display line that shows: from `start`, a cluster's start at display column
/// `column`, to `end`, the start of `run`, or the end of the buffer line with no run.
#[derive(Clone, Debug)]
struct Segment<'a> {
    start: usize,
    column: usize,
    /// `start`'s column on its buffer line.
    tab_column: usize,
    /// `start`'s buffer line.
    line: usize,
    end: usize,
    run: Option<Run<'a>>,
}

/// The cells `placeholder` takes.
fn cells_of(placeholder: &str) -> usize {
    Clusters::new(placeholder)
        .map(|(_, _, _, cells)| cells)
        .sum()
}

impl DisplaySnapshot {
    /// Whether any fold or conceal hides text, or a hint adds some, so that display lines are not
    /// read from the TabMap alone.
    pub(super) fn has_hidden(&self) -> bool {
        self.folds.count() > 0 || self.conceals.count() > 0 || self.hints.count() > 0
    }

    /// The display line `offset` is on, with folds. Conceals join no lines.
    pub(super) fn folded_line_of(&self, offset: usize) -> usize {
        if self.folds.count() == 0 {
            return self.tab_map.to_tab_point(offset).row;
        }
        self.folds.line_of(offset, &self.tab_map)
    }

    /// The number of display lines, with folds.
    pub(super) fn folded_line_count(&self) -> usize {
        if self.folds.count() == 0 {
            return self.tab_map.summary().lines + 1;
        }
        self.folds.line_count(&self.tab_map)
    }

    /// Where display line `line` starts, with folds.
    fn folded_line_start(&self, line: usize) -> usize {
        if self.folds.count() == 0 {
            let line = line.min(self.tab_map.summary().lines);
            return self.tab_map.to_offset(TabPoint::new(line, 0), Bias::Left);
        }
        self.folds.line_start(line, &self.tab_map)
    }

    /// The first run at or after `at`, a cluster's start that shows, that starts on `at`'s
    /// buffer line `line`: hidden text's, or a hint's, which goes before hidden text that starts
    /// where it is. With `past_hint`, the hint at `at` is done, as its run ends where it starts.
    fn run_after(&self, at: usize, line: usize, past_hint: bool) -> Option<Run<'_>> {
        let hidden = self.hidden_run_after(at, line);
        let hint = self.hint_run_after(at, line, past_hint);
        match (hidden, hint) {
            (Some(hidden), Some(hint)) if hidden.range.start < hint.range.start => Some(hidden),
            (hidden, hint) => hint.or(hidden),
        }
    }

    /// The first hint that shows at or after `at`, or after the cluster at `at` if `past_hint`,
    /// on buffer line `line`. A hint an edit left inside a cluster shows at its start, the first
    /// of several there; one at the line's start does not show, but padding does. O(log h + log n), plus the hints the
    /// line keeps and does not show.
    fn hint_run_after(&self, at: usize, line: usize, past_hint: bool) -> Option<Run<'_>> {
        if self.hints.count() == 0 || (past_hint && at >= self.len()) {
            return None;
        }
        let from = match past_hint {
            true => self.tab_map.cluster_at(at + 1).1,
            false => at,
        };
        self.hints
            .from(from)
            .map(|hint| (self.tab_map.to_tab_point(hint.0), hint))
            .take_while(|(point, _)| point.row == line)
            .find(|(point, (_, entry))| {
                entry.shown && entry.cells > 0 && (point.column > 0 || entry.is_pad())
            })
            .map(|(_, (anchor, entry))| {
                let start = self.tab_map.cluster_at(anchor).0;
                let (end, kind) = match entry.hides() {
                    0 if entry.is_pad() => (start, CellKind::Pad),
                    0 => (start, CellKind::Hint),
                    // Never past its line.
                    hides => {
                        let line = TabPoint::new(line, usize::MAX);
                        let most = self.tab_map.to_offset(line, Bias::Left);
                        let end = self.tab_map.cluster_at((anchor + hides).min(most)).0;
                        (end.max(start), CellKind::Cut)
                    }
                };
                Run {
                    range: start..end,
                    placeholder: entry.text(),
                    cells: entry.cells,
                    kind,
                }
            })
    }

    /// The first run of hidden text at or after `at`, a cluster's start that shows, that
    /// starts on `at`'s buffer line `line`: a fold's, or a conceal's, which ends where a fold
    /// starts. A conceal that holds `at`, after a fold that ended inside it, runs from `at`.
    fn hidden_run_after(&self, at: usize, line: usize) -> Option<Run<'_>> {
        if self.folds.count() == 0 && self.conceals.count() == 0 {
            return None;
        }
        let fold = self.fold_run_after(at, line);
        let conceal = self
            .conceals
            .from(at)
            .next()
            .map(|conceal| conceal.start.max(at)..conceal.end)
            .filter(|conceal| self.tab_map.to_tab_point(conceal.start).row == line);
        let concealed = |range: Range<usize>| Run {
            range,
            placeholder: "",
            cells: 0,
            kind: CellKind::Placeholder,
        };
        match (fold, conceal) {
            (Some(fold), Some(conceal)) if conceal.start < fold.range.start => {
                Some(concealed(conceal.start..conceal.end.min(fold.range.start)))
            }
            (Some(fold), _) => Some(fold),
            (None, conceal) => conceal.map(concealed),
        }
    }

    /// The first run of folds at or after `at` that starts on buffer line `line`.
    fn fold_run_after(&self, at: usize, line: usize) -> Option<Run<'_>> {
        let fold = self.folds.folds_in(at..self.len()).next()?;
        if fold.range.start < at || self.tab_map.to_tab_point(fold.range.start).row != line {
            return None;
        }
        let (range, placeholder) = self.run_of(fold.range.start, false)?;
        Some(Run {
            range,
            placeholder,
            cells: cells_of(placeholder),
            kind: CellKind::Placeholder,
        })
    }

    /// The run of hidden text that holds or starts at `offset`, or, if `ending`, the one that
    /// holds the byte before it: folds that touch joined, its ends on clusters' starts, as it
    /// shows behind one placeholder (ADR 0229). O(log f) plus the folds in the run.
    pub(crate) fn hidden_run(&self, offset: usize, ending: bool) -> Option<Range<usize>> {
        self.run_of(offset, ending).map(|(range, _)| range)
    }

    fn run_of(&self, offset: usize, ending: bool) -> Option<(Range<usize>, &str)> {
        let run = self.folds.run_at(offset, ending)?;
        // Text that an edit joined to a fold's edge into one cluster hides with it.
        let start = self.tab_map.cluster_at(run.range.start).0;
        let end = match self.tab_map.cluster_at(run.range.end) {
            (start, _) if start == run.range.end => start,
            (_, end) => end,
        };
        Some((start..end, run.placeholder))
    }

    /// The segment that starts at `start`, a cluster's start that shows, at display column
    /// `column`.
    fn segment(&self, start: usize, column: usize) -> Segment<'_> {
        self.segment_from(start, column, false)
    }

    /// The segment after `run`, which ends at display column `column`.
    fn segment_after(&self, run: &Run<'_>, column: usize) -> Segment<'_> {
        self.segment_from(run.range.end, column, run.kind.adds_cells())
    }

    fn segment_from(&self, start: usize, column: usize, past_hint: bool) -> Segment<'_> {
        let point = self.tab_map.to_tab_point(start);
        let run = self.run_after(start, point.row, past_hint);
        let end = run.as_ref().map_or_else(
            || {
                self.tab_map
                    .to_offset(TabPoint::new(point.row, usize::MAX), Bias::Left)
            },
            |run| run.range.start,
        );
        Segment {
            start,
            column,
            tab_column: point.column,
            line: point.row,
            end,
            run,
        }
    }

    /// The first segment of display line `line`, which must be one.
    fn first_segment(&self, line: usize) -> Segment<'_> {
        self.segment(self.folded_line_start(line), 0)
    }

    /// The segment after `segment`'s run, if it has one.
    fn next_segment<'a>(&'a self, segment: &Segment<'a>) -> Option<Segment<'a>> {
        let run = segment.run.as_ref()?;
        let column = self.column_in(segment, run.range.start) + run.cells;
        Some(self.segment_after(run, column))
    }

    /// The display column of `offset`, a cluster's start in `segment` or its end.
    fn column_in(&self, segment: &Segment<'_>, offset: usize) -> usize {
        if offset <= segment.start {
            segment.column
        } else if segment.tab_column == segment.column {
            self.tab_map.to_tab_point(offset).column
        } else {
            self.tab_map
                .column_after(segment.start, segment.column, offset)
        }
    }

    /// The offset in `segment` at display column `column`, at least its start's, as
    /// [`DisplaySnapshot::display_point_to_offset`] gives it: a column past the segment gives
    /// its end, and one inside a cluster of several cells its start or its end by `bias`.
    /// O(log n) without a shift of the columns, O(log² n) with one.
    fn offset_in(&self, segment: &Segment<'_>, column: usize, bias: Bias) -> usize {
        if segment.tab_column == segment.column {
            let point = TabPoint::new(segment.line, column);
            return self.tab_map.to_offset(point, bias).min(segment.end);
        }
        // The last cluster whose column is at most `column`: the column grows with the offset.
        let (mut low, mut high) = (segment.start, segment.end);
        while low < high {
            let middle = low + (high - low).div_ceil(2);
            let at = self.tab_map.cluster_at(middle).0;
            if self.column_in(segment, at) <= column {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        let at = self.tab_map.cluster_at(low).0;
        if at >= segment.end || self.column_in(segment, at) == column {
            return at;
        }
        match bias {
            Bias::Left => at,
            Bias::Right => self.tab_map.cluster_at(at + 1).1.min(segment.end),
        }
    }

    /// [`DisplaySnapshot::offset_to_display_point`] with folds: an offset a fold hides gives
    /// the point of its run's start, and the run's end the point after its placeholder; an
    /// offset with a hint gives the point after the hint, or before it if `before_hint`.
    pub(super) fn folded_point(&self, offset: usize, before_hint: bool) -> DisplayPoint {
        let offset = offset.min(self.len());
        let line = self.folded_line_of(offset);
        self.point_from(self.first_segment(line), (line, offset), before_hint)
            .0
    }

    /// [`Self::folded_point`] on display line `line`, read from `segment` on, which starts at the offset or
    /// before it. With the segment it is in.
    fn point_from<'a>(
        &'a self,
        mut segment: Segment<'a>,
        (line, offset): (usize, usize),
        before_hint: bool,
    ) -> (DisplayPoint, Segment<'a>) {
        loop {
            let Some(run) = segment.run.as_ref().filter(|_| offset >= segment.end) else {
                let at = self.tab_map.cluster_at(offset).0.min(segment.end);
                let point = DisplayPoint::new(line, self.column_in(&segment, at));
                return (point, segment);
            };
            let at_hint = before_hint && run.kind.adds_cells() && offset == run.range.start;
            if offset < run.range.end || at_hint {
                let point = DisplayPoint::new(line, self.column_in(&segment, run.range.start));
                return (point, segment);
            }
            match self.next_segment(&segment) {
                Some(next) => segment = next,
                None => unreachable!("a segment with a run has one after it"),
            }
        }
    }

    /// [`DisplaySnapshot::display_point_to_offset`] with folds: a column on a placeholder's
    /// first cell gives its run's start, and one on its other cells its start or its end by
    /// `bias`. An empty placeholder takes no column: its column gives the run's end, but at
    /// column 0, which gives the display line's start, as every line's does.
    pub(super) fn folded_offset(&self, point: DisplayPoint, bias: Bias) -> usize {
        if point.row >= self.folded_line_count() {
            return self.len();
        }
        let mut segment = self.first_segment(point.row);
        if point.column == 0 {
            return segment.start;
        }
        loop {
            let Some(run) = segment.run.clone() else {
                return self.offset_in(&segment, point.column, bias);
            };
            let column = self.column_in(&segment, run.range.start);
            if point.column < column {
                return self.offset_in(&segment, point.column, bias);
            }
            if point.column == column && run.cells > 0 {
                return run.range.start;
            }
            if point.column < column + run.cells {
                return match bias {
                    Bias::Left => run.range.start,
                    Bias::Right => run.range.end,
                };
            }
            segment = self.segment_after(&run, column + run.cells);
        }
    }

    /// [`DisplaySnapshot::clusters`] with folds.
    pub(super) fn folded_clusters(&self, start: DisplayPoint) -> FoldedClusters<'_> {
        if start.row >= self.folded_line_count() {
            return FoldedClusters::done(self);
        }
        let mut segment = self.first_segment(start.row);
        loop {
            let Some(run) = segment.run.clone() else {
                return FoldedClusters::text(self, segment, start.column);
            };
            let column = self.column_in(&segment, run.range.start);
            if start.column < column {
                return FoldedClusters::text(self, segment, start.column);
            }
            if start.column < column + run.cells {
                return FoldedClusters {
                    snapshot: self,
                    text: None,
                    until: segment.end,
                    run: Some((run, column)),
                    placeholder: None,
                    from_column: start.column,
                };
            }
            segment = self.segment_after(&run, column + run.cells);
        }
    }
}

/// The display points of offsets asked for in order, for less than each by itself: one on the line of the
/// last is read from where that was, and not from the line's start, as a table's line has a run a field.
pub(crate) struct Points<'a> {
    display: &'a DisplaySnapshot,
    last: Option<(usize, Segment<'a>)>,
}

impl<'a> Points<'a> {
    pub(crate) fn new(display: &'a DisplaySnapshot) -> Self {
        Self {
            display,
            last: None,
        }
    }

    /// [`DisplaySnapshot::offset_to_display_point`], or [`DisplaySnapshot::offset_to_end_point`] for an `end`.
    pub(crate) fn of(&mut self, offset: usize, end: bool) -> DisplayPoint {
        let display = self.display;
        if !display.has_hidden() {
            return display.offset_to_display_point(offset);
        }
        let offset = offset.min(display.len());
        let line = display.folded_line_of(offset);
        let near = self.last.take();
        // One that starts at the offset may be past a hint there, which an end is before.
        let near = near.filter(|(last, segment)| {
            *last == line && segment.start <= offset && !(end && segment.start == offset)
        });
        let from = near.map_or_else(|| display.first_segment(line), |(_, segment)| segment);
        let (point, segment) = display.point_from(from, (line, offset), end);
        self.last = Some((line, segment));
        point
    }
}

/// The clusters of a display line with folds, from a column on: the buffer's, and for each
/// run of hidden text, its placeholder's as [`CellKind::Placeholder`] clusters, the first at
/// the run's start and the rest at its end. A row that breaks inside a placeholder so ends at
/// the run's end, its hidden bytes with the first cluster, and the next row starts on a
/// cluster at that end (ADR 0229, 7). See [`DisplaySnapshot::clusters`].
pub(super) struct FoldedClusters<'a> {
    snapshot: &'a DisplaySnapshot,
    /// The current segment's clusters, if it is not done.
    text: Option<RowClusters<'a>>,
    /// Where the current segment ends.
    until: usize,
    /// The run after the current segment, and its column.
    run: Option<(Run<'a>, usize)>,
    /// The placeholder's clusters being given, and the next one's column.
    placeholder: Option<(Clusters<'a>, usize)>,
    /// The column clusters that end at or before it are left out from, for a start inside
    /// a placeholder.
    from_column: usize,
}

impl<'a> FoldedClusters<'a> {
    /// A buffer line's clusters, `clusters`, with no folds.
    pub(super) fn plain(snapshot: &'a DisplaySnapshot, clusters: RowClusters<'a>) -> Self {
        Self {
            text: Some(clusters),
            ..Self::done(snapshot)
        }
    }

    fn done(snapshot: &'a DisplaySnapshot) -> Self {
        Self {
            snapshot,
            text: None,
            until: 0,
            run: None,
            placeholder: None,
            from_column: 0,
        }
    }

    /// From the cluster at `column` in `segment`.
    fn text(snapshot: &'a DisplaySnapshot, segment: Segment<'a>, column: usize) -> Self {
        let at = snapshot.offset_in(&segment, column, Bias::Left);
        let run = segment.run.clone().map(|run| {
            let column = snapshot.column_in(&segment, run.range.start);
            (run, column)
        });
        Self {
            snapshot,
            text: Some(snapshot.clusters_at(at, snapshot.column_in(&segment, at))),
            until: segment.end,
            run,
            placeholder: None,
            from_column: 0,
        }
    }
}

impl DisplaySnapshot {
    /// The TabMap's clusters from `at`, a cluster's start, its column set to `column`.
    fn clusters_at(&self, at: usize, column: usize) -> RowClusters<'_> {
        self.tab_map
            .clusters(self.tab_map.to_tab_point(at))
            .at_column(column)
    }
}

impl<'a> Iterator for FoldedClusters<'a> {
    type Item = DisplayCluster<'a>;

    fn next(&mut self) -> Option<DisplayCluster<'a>> {
        loop {
            if let Some(text) = &mut self.text {
                match text.next() {
                    Some(cluster) if self.run.is_none() || cluster.offset < self.until => {
                        return Some(cluster);
                    }
                    _ => self.text = None,
                }
            }
            let (run, column) = self.run.as_ref()?;
            let (clusters, at) = self
                .placeholder
                .get_or_insert_with(|| (Clusters::new(run.placeholder), *column));
            if let Some((_, text, _, cells)) = clusters.next() {
                let first = *at == *column;
                let cluster = DisplayCluster {
                    offset: if first {
                        run.range.start
                    } else {
                        run.range.end
                    },
                    column: *at,
                    cells,
                    text,
                    kind: run.kind,
                    whitespace: false,
                };
                *at += cells;
                if cluster.column + cells <= self.from_column && cells > 0 {
                    continue;
                }
                return Some(cluster);
            }
            // The text after the run.
            let (column, end) = (*at, run.range.end);
            let segment = self.snapshot.segment_after(run, column);
            self.text = Some(self.snapshot.clusters_at(end, column));
            self.until = segment.end;
            self.run = segment.run.clone().map(|run| {
                let column = self.snapshot.column_in(&segment, run.range.start);
                (run, column)
            });
            self.placeholder = None;
            self.from_column = 0;
        }
    }
}

#[cfg(test)]
mod hint_tests;
#[cfg(test)]
mod tests;
