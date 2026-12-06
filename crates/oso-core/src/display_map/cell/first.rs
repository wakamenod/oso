//! Where a grapheme cluster's first display cluster ends: before an invisible character it
//! would hide, or at a display cluster's limits (see [`super`]).
//!
//! Must not depend on: fonts, glyph metrics or editor state.

use super::{MAX_CLUSTER_CHARS, MAX_CLUSTER_MARKS, is_hidden_extend, is_invisible, is_mark};

/// The first display cluster in a grapheme cluster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FirstCluster {
    /// Its length: the whole grapheme cluster, or the part before an invisible
    /// character it would hide or before its limits, or the invisible character
    /// itself.
    pub(crate) len: usize,
    /// Whether it stopped at its limits, so that the rest of the grapheme
    /// cluster is past them.
    pub(crate) at_limit: bool,
}

/// Where `piece`, with no hidden characters in it, reaches a display cluster's
/// limits, if it does. Telling a mark costs more than scanning, and real clusters
/// are too short to reach the limit on marks, so the marks are only looked at in
/// a piece long enough to hold too many.
fn limit_in(piece: &str) -> Option<usize> {
    piece.chars().nth(MAX_CLUSTER_MARKS + 1)?;
    let mut marks = 0;
    for (held, (index, c)) in (0..).zip(piece.char_indices()).skip(1) {
        marks += usize::from(is_mark(c));
        if marks > MAX_CLUSTER_MARKS || held == MAX_CLUSTER_CHARS {
            return Some(index);
        }
    }
    None
}

/// Finds the first display cluster in a grapheme cluster.
pub(crate) fn first_display_cluster(cluster: &str) -> FirstCluster {
    let mut chars = cluster.char_indices();
    let Some((_, base)) = chars.next() else {
        return FirstCluster {
            len: 0,
            at_limit: false,
        };
    };
    if is_invisible(base) {
        return FirstCluster {
            len: base.len_utf8(),
            at_limit: false,
        };
    }
    let end = chars
        .find(|&(_, c)| is_hidden_extend(c, base))
        .map_or(cluster.len(), |(index, _)| index);
    match limit_in(&cluster[..end]) {
        Some(len) => FirstCluster {
            len,
            at_limit: true,
        },
        None => FirstCluster {
            len: end,
            at_limit: false,
        },
    }
}
