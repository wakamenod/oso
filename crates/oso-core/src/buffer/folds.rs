//! A buffer's folds (ADR 0229): the calls through to its display map, which holds them, for the
//! editor to bring the windows along.
//!
//! Must not depend on: `window`, `editor` or `command`.

use std::ops::Range;

use super::Buffer;

impl Buffer {
    /// Hides `range` behind `placeholder` in every window on the buffer (ADR 0229); see
    /// [`DisplayMap::fold`]. The editor brings the windows along ([`Editor::fold`]).
    ///
    /// [`DisplayMap::fold`]: crate::display_map::DisplayMap::fold
    /// [`Editor::fold`]: crate::editor::Editor::fold
    pub(crate) fn fold(&mut self, range: Range<usize>, placeholder: &str) -> bool {
        self.display.fold(range, placeholder)
    }

    /// The folds a search shows for now (ADR 0229, 6), following the edits as folds do.
    pub(crate) fn opened(&mut self) -> &mut Vec<crate::display_map::Opened> {
        self.display.opened()
    }

    /// Folds `range` again in one batch (ADR 0229); see [`DisplayMap::refold`]. The editor
    /// brings the windows along ([`Editor::refold`]).
    ///
    /// [`DisplayMap::refold`]: crate::display_map::DisplayMap::refold
    /// [`Editor::refold`]: crate::editor::Editor::refold
    pub(crate) fn refold(
        &mut self,
        range: Range<usize>,
        keep: &dyn Fn(&Range<usize>) -> bool,
        folds: &[Range<usize>],
        placeholder: &str,
    ) -> bool {
        self.display.refold(range, keep, folds, placeholder)
    }

    /// Shows the outermost folds that meet `range`; see [`DisplayMap::unfold`].
    ///
    /// [`DisplayMap::unfold`]: crate::display_map::DisplayMap::unfold
    pub(crate) fn unfold(&mut self, range: Range<usize>) -> bool {
        self.display.unfold(range)
    }
}
