//! Where each row starts, one after the other from a row's start, as a build, an edit and the
//! rows near a view read them: a line's clusters through the rules (`breaks.rs`), or a line
//! found to fit from its bytes.
//!
//! Must not depend on: the tree of rows, windows or the renderer.

use super::breaks::{Cluster, RowEnd, Rows};
use super::fit::Fit;
use super::indent::LineIndent;
use super::{Row, buffer_end, line_end};
use crate::display_map::{DisplayCluster, DisplayPoint, DisplaySnapshot};

/// The clusters of a row as the rules see them.
type Clustered<'a> =
    std::iter::Map<crate::display_map::LineClusters<'a>, fn(DisplayCluster<'a>) -> Cluster>;

/// Where each row the edit or the build reads starts, as [`breaks`] finds them, from a row's
/// start to the end of the buffer.
pub(super) struct RowStream<'a> {
    display: &'a DisplaySnapshot,
    fit: Fit,
    /// The logical line being read, and its rows.
    pub(super) line: usize,
    rows: Option<Rows<'a, Clustered<'a>>>,
    /// A line in one row, found with no cluster read: where it ends and whether it holds a
    /// tab.
    pub(super) whole: Option<(usize, bool)>,
    /// Where the next row starts, and its cell column on its line, which is `back` cells
    /// before its offset's where it starts inside a fold's placeholder (ADR 0229, 7) or on a hint
    /// (ADR 0369).
    at: usize,
    column: usize,
    back: u8,
    end: usize,
    /// Whether a line may be found to fit from its bytes; off in tests that compare it with
    /// a scan of its clusters.
    pub(super) plain: bool,
    /// Whether the buffer has blocks, whose rows a line's last row carries (ADR 0250).
    blocks: bool,
    /// Whether the buffer has lines drawn at a scale, and whether the line being read is one,
    /// whose rows hold the scaled width (ADR 0246).
    scaling: bool,
    scaled: bool,
}

impl<'a> RowStream<'a> {
    /// The rows of `display` from `start`, a row's start, laid out as `fit` says. Not one
    /// inside a fold's placeholder, whose column its offset does not give: callers step back
    /// over those rows first.
    pub(super) fn new(display: &'a DisplaySnapshot, start: usize, fit: Fit) -> Self {
        let point = display.offset_to_display_point(start);
        let mut stream = Self {
            display,
            fit,
            line: point.row,
            rows: None,
            whole: None,
            at: start,
            column: point.column,
            back: 0,
            end: buffer_end(display),
            plain: true,
            blocks: display.has_blocks(),
            scaling: display.has_scaled_lines(),
            scaled: false,
        };
        stream.open(point);
        stream
    }

    /// Starts reading the line of `point` from its column.
    pub(super) fn open(&mut self, point: DisplayPoint) {
        let line_end = line_end(self.display, point.row, self.end);
        self.scaled = self.scaling && self.display.line_scaled(point.row);
        if point.column == 0
            && self.plain
            && let Some(tabs) = self.fits_plainly((self.at, line_end), point.row)
        {
            self.whole = Some((line_end, tabs));
            self.rows = None;
            return;
        }
        let clusters: Clustered<'a> = self.display.clusters(point).map(Cluster::of);
        let indent = LineIndent::of(self.fit.at(self.scaled), self.display, point.row);
        self.rows = Some(Rows::new(clusters, indent, line_end));
    }

    /// Whether line `line`, from `start` to `end`, its line break included, fits in a row with no
    /// rule to read: always unwrapped, and otherwise when it is printable ASCII and tabs, each
    /// character a cluster of its own. Says too whether it holds a tab.
    fn fits_plainly(&self, (start, end): (usize, usize), line: usize) -> Option<bool> {
        if !self.fit.wraps() {
            return Some(true);
        }
        // A prefix before the line's first row takes of its width (ADR 0237).
        let fit = self.fit.at(self.scaled);
        let width = fit.width - fit.first_prefix(self.display, line);
        let len = end - start;
        if len > width + 2 {
            return None;
        }
        // A fold's placeholder stands for bytes it does not count (ADR 0229), a conceal shows
        // none of its own (ADR 0244), and a hint has none (ADR 0369).
        if self.display.folds_in(start..end).next().is_some()
            || self.display.hints_meet(start..end + 1)
            || self.display.conceals_meet(start..end)
        {
            return None;
        }
        let tab_width = self.display.tab_width().get() as usize;
        let (mut column, mut tabs, mut carriage) = (0, false, false);
        let bytes = self.display.text_in(start..end).flat_map(str::bytes);
        for (index, byte) in bytes.enumerate() {
            if carriage && byte != b'\n' {
                // A lone `\r` is an escape of two cells.
                return None;
            }
            match byte {
                b'\t' => {
                    tabs = true;
                    column += tab_width - column % tab_width.max(1);
                }
                0x20..=0x7e => column += 1,
                // The line break that ends it, `\n` or `\r\n`.
                b'\n' if index + 1 == len => {}
                b'\r' if index + 2 == len => carriage = true,
                _ => return None,
            }
        }
        (column <= width).then_some(tabs)
    }

    /// Where the next row will start, and its cell column on its line.
    pub(super) fn position(&self) -> (usize, usize) {
        (self.at, self.column)
    }

    /// Whether the next row starts inside a fold's placeholder, where no rewrap may join old
    /// rows: its offset is the fold's end, but its column is before that end's.
    pub(super) fn inside_placeholder(&self) -> bool {
        self.back > 0
    }

    /// The height in physical pixels of the block below the line being read, which ends at
    /// `end`, or 0 if none (ADR 0250, ADR 0246).
    fn below(&self, end: usize) -> u16 {
        if !self.blocks {
            return 0;
        }
        below(self.display, self.line, end)
    }
}

/// The height of the block below display line `line` of `display`, which ends at `end`, past
/// its line break, in physical pixels (ADR 0250, ADR 0246).
pub(super) fn below(display: &DisplaySnapshot, line: usize, end: usize) -> u16 {
    display
        .block_below(line, end)
        .map_or(0, |block| block.height)
}

impl Iterator for RowStream<'_> {
    type Item = Row;

    fn next(&mut self) -> Option<Row> {
        loop {
            if let Some((end, tabs)) = self.whole.take() {
                let back = std::mem::take(&mut self.back);
                let row = Row::new(end - self.at, (false, tabs), back, self.below(end))
                    .at_scale(self.scaled);
                self.at = end;
                self.column = 0;
                if self.line + 1 < self.display.row_count() {
                    self.line += 1;
                    self.open(DisplayPoint::new(self.line, 0));
                }
                return Some(row);
            }
            let rows = self.rows.as_mut()?;
            let Some(RowEnd {
                end,
                continues,
                next_column,
                tabs,
                before_offset,
            }) = rows.next()
            else {
                if self.line + 1 >= self.display.row_count() {
                    self.rows = None;
                    return None;
                }
                self.line += 1;
                self.open(DisplayPoint::new(self.line, 0));
                continue;
            };
            let below = if continues { 0 } else { self.below(end) };
            let row =
                Row::new(end - self.at, (continues, tabs), self.back, below).at_scale(self.scaled);
            // A row that starts inside a placeholder starts at the fold's end, before the
            // column of that end (ADR 0229, 7), as one on a hint does before its anchor's.
            self.back = if continues && before_offset {
                let column = self.display.offset_to_display_point(end).column;
                u8::try_from(column.saturating_sub(next_column)).unwrap_or(u8::MAX)
            } else {
                0
            };
            self.at = end;
            self.column = next_column;
            if !continues && self.line + 1 >= self.display.row_count() {
                // The last line's last row: nothing follows.
                self.rows = None;
            }
            return Some(row);
        }
    }
}
