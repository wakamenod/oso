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

    /// Which of its lines are drawn after prefixes (ADR 0237).
    pub(crate) fn prefix_rule(&self) -> crate::display_map::PrefixRule {
        self.display.prefix_rule()
    }

    /// Draws its lines after the prefixes `rule` gives them (ADR 0237). The editor brings the
    /// windows along ([`Editor::set_line_prefixes`]).
    ///
    /// [`Editor::set_line_prefixes`]: crate::editor::Editor::set_line_prefixes
    pub(crate) fn set_prefix_rule(&mut self, rule: crate::display_map::PrefixRule) {
        let text = self.text().clone();
        self.display.set_prefix_rule(&text, rule);
    }

    /// Draws its level-1 headings, as `headings` reads them, at the scale, or none (ADR 0246).
    /// Whether it changed; the editor brings the windows along ([`Editor::set_scaled_lines`]).
    ///
    /// [`Editor::set_scaled_lines`]: crate::editor::Editor::set_scaled_lines
    pub(crate) fn set_scaled(&mut self, headings: Option<crate::display_map::Headings>) -> bool {
        let text = self.text().clone();
        self.display.set_scaled(&text, headings)
    }

    /// Draws `lines` at the scale as its titles (ADR 0354), instead of those it had. Whoever puts
    /// in the text says them with it, before the windows take it.
    pub(crate) fn set_titles(&mut self, lines: impl Iterator<Item = usize>) {
        let text = self.text().clone();
        self.display.set_titles(&text, lines);
    }

    /// Draws `titles`, among buffer lines `lines`, at the scale in place of those they had. The
    /// offsets to wrap again if they changed.
    pub(crate) fn set_titles_in(
        &mut self,
        lines: Range<usize>,
        titles: &[usize],
    ) -> Option<Range<usize>> {
        let text = self.text().clone();
        self.display.set_titles_in(&text, lines, titles)
    }

    /// Whether its stars and bullets are drawn as glyphs (ADR 0240).
    pub(crate) fn glyphs(&self) -> bool {
        self.display.glyphs()
    }

    /// Draws its stars and bullets as glyphs, or as typed (ADR 0240). No row moves, so the
    /// windows need nothing.
    pub(crate) fn set_glyphs(&mut self, on: bool) {
        let text = self.text().clone();
        self.display.set_glyphs(&text, on);
    }

    /// Conceals `hidden` on buffer lines `lines` instead of what they concealed (ADR 0244);
    /// see `DisplayMap::conceal`. The editor brings the windows along
    /// ([`Editor::conceal`](crate::editor::Editor)).
    pub(crate) fn conceal(&mut self, lines: Range<usize>, hidden: &[Range<usize>]) -> bool {
        self.display.conceal(lines, hidden)
    }

    /// Puts `blocks` below buffer lines `lines` in place of theirs (ADR 0250); see
    /// `DisplayMap::set_blocks`. The offsets to wrap again if they changed.
    pub(crate) fn set_blocks(
        &mut self,
        lines: Range<usize>,
        blocks: &[crate::display_map::Block],
    ) -> Option<Range<usize>> {
        self.display.set_blocks(lines, blocks)
    }

    /// Shows `hints` on buffer lines `lines` instead of theirs (ADR 0369); see
    /// `DisplayMap::set_hints`. Whether they changed.
    pub(crate) fn set_hints(
        &mut self,
        lines: Range<usize>,
        hints: &[crate::display_map::Hint],
    ) -> bool {
        self.display.set_hints(lines, hints)
    }

    /// As [`Buffer::set_hints`], with those on the lines `held` kept and not shown.
    pub(crate) fn set_hints_but(
        &mut self,
        lines: Range<usize>,
        hints: &[crate::display_map::Hint],
        held: &std::collections::BTreeSet<usize>,
    ) -> bool {
        self.display.set_hints_but(lines, hints, held)
    }

    /// Shows the hints of buffer lines `lines`, or keeps them from showing; see
    /// `DisplayMap::show_hints`. Whether that changed anything.
    pub(crate) fn show_hints(&mut self, lines: Range<usize>, shown: bool) -> bool {
        self.display.show_hints(lines, shown)
    }

    /// The lines whose hints are kept from showing, in order.
    pub(crate) fn lines_keeping_hints(&self) -> Vec<usize> {
        self.display.lines_keeping_hints()
    }

    /// From the first to the last of `lines` with hints, shown or not.
    pub(crate) fn lines_with_hints(&self, lines: Range<usize>) -> Option<Range<usize>> {
        self.display.lines_with_hints(lines)
    }

    /// Whether any line has padding, as a table's have (ADR 0384).
    pub(crate) fn has_padding(&self) -> bool {
        self.display.has_padding()
    }

    /// Whether any line has hints, shown or not.
    pub(crate) fn has_hints(&self) -> bool {
        self.display.has_hints()
    }

    /// Watches its edits for a mode that conceals its markup, or no longer (ADR 0244); see
    /// `DisplayMap::watch_conceals`.
    pub(crate) fn watch_conceals(&mut self, on: bool) {
        let text = self.text().clone();
        self.display.watch_conceals(&text, on);
    }

    /// Whether a mode conceals its markup.
    pub(crate) fn conceals_watched(&self) -> bool {
        self.display.conceals_watched()
    }

    /// What to read again for the conceals, and where the lines shown as typed are; see
    /// `DisplayMap::take_conceal_work`.
    pub(crate) fn take_conceal_work(&mut self) -> (Vec<Range<usize>>, Vec<usize>) {
        self.display.take_conceal_work()
    }

    /// Watches its edits for its inline images, or no longer (ADR 0246, PR 8); turned on, its
    /// whole text is to read. See `DisplayMap::watch_images`.
    pub(crate) fn watch_images(&mut self, on: bool) {
        let len = self.text().len();
        self.display.watch_images(on, len);
    }

    /// Whether its edits are watched for its inline images.
    pub(crate) fn images_watched(&self) -> bool {
        self.display.images_watched()
    }

    /// The text its edits made or changed since the last call, for its inline images.
    pub(crate) fn take_image_dirt(&mut self) -> Vec<Range<usize>> {
        self.display.take_image_dirt()
    }

    /// Adds lines shown as typed, an offset on each, to those noted.
    pub(crate) fn add_shown(&mut self, starts: &[usize]) {
        self.display.add_shown(starts);
    }

    /// Notes the lines shown as typed for the cursors, an offset on each.
    pub(crate) fn set_shown(&mut self, shown: Vec<usize>) {
        self.display.set_shown(shown);
    }

    /// Shows the outermost folds that meet `range`; see [`DisplayMap::unfold`].
    ///
    /// [`DisplayMap::unfold`]: crate::display_map::DisplayMap::unfold
    pub(crate) fn unfold(&mut self, range: Range<usize>) -> bool {
        self.display.unfold(range)
    }
}
