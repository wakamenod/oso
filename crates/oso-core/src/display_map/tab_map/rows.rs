//! One row's display clusters from the TabMap, from a column to the row's end, which the
//! renderer and the WrapMap read (ADR 0035), and from a column a fold's placeholder sets
//! (ADR 0229).
//!
//! Must not depend on: cursors, windows or fonts.

use super::{TabChunk, TabMap, TabPoint};
use crate::decode::InvalidBytes;
use crate::display_map::DisplayCluster;
use crate::display_map::cell::{CellKind, Clusters, TabWidth};
use crate::sum_tree::{Bias, Cursor};

impl TabMap {
    /// The clusters of `start.row`, from the one at `start.column` to the
    /// end of the row.
    pub fn clusters(&self, start: TabPoint) -> RowClusters<'_> {
        let (offset, point, past_limit_until) = self.locate(start, Bias::Left);
        let mut cursor = self.tree.cursor::<usize>();
        cursor.seek(&offset, Bias::Right);
        let base = *cursor.start();
        let clusters = match cursor.item() {
            // Chunks end on grapheme cluster boundaries, and a grapheme cluster
            // longer than a chunk is measured piece by piece, so the chunk is
            // all the context a cluster needs. The scan says if `offset` is past
            // a limit.
            Some(item) => Clusters::with_invalid_from(
                &item.text,
                base,
                offset - base,
                past_limit_until.saturating_sub(base),
                &self.invalid,
            ),
            None => Clusters::new(""),
        };
        RowClusters {
            cursor,
            clusters,
            base,
            column: point.column,
            tab_width: self.tab_width,
            invalid: &self.invalid,
            done: false,
        }
    }
}

/// Iterates over the clusters of one row. See [`TabMap::clusters`].
pub struct RowClusters<'a> {
    cursor: Cursor<'a, TabChunk, usize>,
    clusters: Clusters<'a>,
    /// The buffer offset where `clusters` starts.
    base: usize,
    column: usize,
    tab_width: TabWidth,
    invalid: &'a InvalidBytes,
    done: bool,
}

impl RowClusters<'_> {
    /// The clusters with the first at display column `column`, as after a fold's
    /// placeholder (ADR 0229): what follows keeps its cells, and a tab goes to the next stop
    /// from where it now starts.
    pub(crate) fn at_column(mut self, column: usize) -> Self {
        self.column = column;
        self
    }
}

impl<'a> Iterator for RowClusters<'a> {
    type Item = DisplayCluster<'a>;

    fn next(&mut self) -> Option<DisplayCluster<'a>> {
        if self.done {
            return None;
        }
        loop {
            if let Some((index, text, kind, cells)) = self.clusters.next() {
                let cells = match kind {
                    CellKind::LineBreak => {
                        self.done = true;
                        return None;
                    }
                    CellKind::Tab => self.tab_width.next_stop(self.column) - self.column,
                    CellKind::Text
                    | CellKind::Control(_)
                    | CellKind::Invisible(_)
                    | CellKind::PastLimit(_)
                    | CellKind::InvalidByte(_)
                    | CellKind::Placeholder
                    | CellKind::Hint
                    | CellKind::Pad
                    | CellKind::Cut
                    | CellKind::Glyph { .. } => cells,
                };
                let cluster = DisplayCluster {
                    offset: self.base + index,
                    column: self.column,
                    cells,
                    text,
                    kind,
                    whitespace: false,
                };
                self.column = self.column.saturating_add(cells);
                return Some(cluster);
            }
            self.cursor.next();
            let Some(item) = self.cursor.item() else {
                self.done = true;
                return None;
            };
            self.base = *self.cursor.start();
            self.clusters = Clusters::with_invalid(&item.text, self.base, self.invalid);
        }
    }
}
