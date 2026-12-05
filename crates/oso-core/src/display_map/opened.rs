//! The folds a search opened for now (ADR 0229, 6): isearch and query-replace show the folds
//! over the current match, and close them again when the match moves on, unless the search
//! ends with point in one.
//!
//! Must not depend on: `editor`, windows or the renderer.
//!
//! - They are kept in the [`DisplayMap`] and not in its snapshots, so that they follow every
//!   edit as the folds do, an undo's among them, and go with the folds at a reload.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use super::DisplayMap;
use super::fold_map::{EditKind, follow};

/// A fold a search showed for now: the text it hid, as edits since moved it, and its
/// placeholder, to fold it again with.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Opened {
    pub(crate) range: Range<usize>,
    pub(crate) placeholder: Arc<str>,
}

impl fmt::Debug for Opened {
    /// Leaves out the range, as [`super::Fold`]'s does.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opened")
            .field("placeholder", &self.placeholder)
            .finish_non_exhaustive()
    }
}

impl DisplayMap {
    /// The folds shown for now, outer ones before those inside them.
    pub(crate) fn opened(&mut self) -> &mut Vec<Opened> {
        &mut self.opened
    }

    /// Moves the folds shown for now through an edit that replaced `replaced` with
    /// `inserted` bytes as `kind` says, as a fold follows it (ADR 0229, 4). O(folds shown).
    pub(super) fn follow_opened(
        &mut self,
        replaced: &Range<usize>,
        inserted: usize,
        kind: EditKind,
    ) {
        for fold in &mut self.opened {
            fold.range = follow(fold.range.clone(), replaced.clone(), inserted, kind);
        }
    }
}
