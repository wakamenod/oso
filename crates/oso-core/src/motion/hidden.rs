//! Motion over folds (ADR 0229, 5): where a placeholder's clusters stand in the buffer, and
//! where Emacs's point adjustment takes point that a command left inside hidden text.
//!
//! Must not depend on: `buffer`, `window` or `editor`; it reads a display snapshot.
//!
//! A fold's placeholder shows as clusters of its own text: the first at the fold's start,
//! holding the hidden bytes, and the rest at the fold's end. So a cluster's text is not the
//! buffer's there, and a walk over clusters that takes a cluster's end as its offset and
//! length lands inside the fold.

use crate::display_map::{CellKind, DisplayCluster, DisplaySnapshot};

/// Whether `cluster` is a placeholder's cluster after its first: one at the fold's end that
/// stands for nothing in the buffer, so it is no step of a walk. A fold's start is drawn on
/// its placeholder's first cell, and its end past the last.
pub(crate) fn is_later_piece(display: &DisplaySnapshot, cluster: &DisplayCluster<'_>) -> bool {
    cluster.kind == CellKind::Placeholder
        && display.offset_to_display_point(cluster.offset).column != cluster.column
}

/// Where `cluster` ends in the buffer: after its text, or for a placeholder's first cluster
/// at the end of the hidden run it stands for, folds that touch joined; its later ones end
/// where they are, at that end.
pub(crate) fn cluster_text_end(display: &DisplaySnapshot, cluster: &DisplayCluster<'_>) -> usize {
    if cluster.kind != CellKind::Placeholder {
        return cluster.offset + cluster.text.len();
    }
    if is_later_piece(display, cluster) {
        return cluster.offset;
    }
    display
        .hidden_run(cluster.offset, false)
        .map_or(cluster.offset, |run| run.end)
}

/// Where `cluster` starts in the buffer: at its offset, or for a placeholder's later cluster
/// at the start of the hidden run that ends where it is.
pub(crate) fn cluster_text_start(display: &DisplaySnapshot, cluster: &DisplayCluster<'_>) -> usize {
    if !is_later_piece(display, cluster) {
        return cluster.offset;
    }
    display
        .hidden_run(cluster.offset, true)
        .map_or(cluster.offset, |run| run.start)
}

/// Where point goes once a command has taken it from `from` to `to`, as Emacs's point
/// adjustment takes point out of hidden text shown with an ellipsis
/// (`adjust_point_for_property`, Emacs 32): from inside a run of hidden text, folds that touch
/// one another making one run, to the run's edge. Point that came from outside the run goes
/// back to the edge it came from; point that was at its edge goes on to the edge it moved
/// towards. `to` itself outside any run. O(log f) plus the folds in the run.
pub(crate) fn out_of_folds(display: &DisplaySnapshot, from: usize, to: usize) -> usize {
    let Some(run) = display.hidden_run(to, false).filter(|run| run.start < to) else {
        return to;
    };
    let back = to < from;
    if from < run.start || from > run.end {
        if back { run.end } else { run.start }
    } else if back {
        run.start
    } else {
        run.end
    }
}

#[cfg(test)]
mod tests;
