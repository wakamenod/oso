//! One line, or a part of one, broken into rows by itself (ADR 0384): by the rules of any row, with no window's
//! rows kept.
//!
//! Must not depend on: windows or the renderer.

use super::breaks::{Cluster, Rows};
use super::fit::{Fit, WrapRule};
use super::indent::LineIndent;
use crate::display_map::DisplayCluster;

/// The clusters of a line to break, in order.
#[derive(Default)]
pub(crate) struct LineAlone {
    clusters: Vec<Cluster>,
}

impl LineAlone {
    pub(crate) fn push(&mut self, cluster: DisplayCluster<'_>) {
        self.clusters.push(Cluster::of(cluster));
    }

    /// The column after the last.
    pub(crate) fn end(&self) -> Option<usize> {
        self.clusters.last().map(|last| last.column + last.cells)
    }

    /// Where each row but the first starts, its offset and its column, in an area `columns` wide, at least
    /// [`MIN_COLUMNS`](super::MIN_COLUMNS): a row's last cell holds no more than a space.
    pub(crate) fn rows(self, columns: usize) -> impl Iterator<Item = (usize, usize)> {
        let indent = LineIndent::none(Fit::new(columns, WrapRule::Words).width);
        Rows::new(self.clusters.into_iter(), indent, 0)
            .take_while(|row| row.continues)
            .map(|row| (row.end, row.next_column))
    }
}
