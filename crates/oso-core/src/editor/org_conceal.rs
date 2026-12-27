//! Org's concealed markup (ADR 0244): what an Org buffer of the person's hides, as Org's
//! `org-hide-emphasis-markers` and `org-link-descriptive` and org-modern's keywords say, found
//! as it opens or a setting changes, and after each command on the lines the command edited;
//! and every line that holds a cursor of a window on the buffer shown as typed.
//!
//! Must not depend on: `command` or `keymap`.
//!
//! - What hides is the buffer's own: `[org] hide-emphasis-markers` and `[org] link-descriptive`
//!   as it opens, the toggles after; the `#+` follows its glyphs (`[org] modern`, ADR 0240).
//! - A line's conceals hang on the lines before it in a run of lines whose spans go on to the
//!   next ([`conceal::joins`]): a line is read from at most [`CHAIN`] lines before it, and an
//!   edit reads on to at most [`CHAIN`] lines after it.
//! - A buffer larger than [`ORG_OUTLINE_LIMIT`] hides nothing, as reading it all on the UI
//!   thread would cost more than a frame.
//! - The link under point is given for the echo area, `LINK: ` and its target, as Org's help
//!   text on a mouse hover; the host says it at point, oso's own, for a hidden target (T3).

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use super::Editor;
use super::org_visibility::ORG_OUTLINE_LIMIT;
use crate::buffer::{Buffer, BufferId, Mode};
use crate::display_map::DisplaySnapshot;
use crate::motion::Edge;
use crate::org::conceal::{self, Hiding, LINE_LIMIT, Line};
use crate::rope::Rope;
use crate::selection::Selection;

/// The most lines before a line read for a span that comes into it, and after an edit read for
/// one that went on from it.
const CHAIN: usize = 32;

/// What each Org buffer hides, by its toggles; the `#+` is not here but in its glyphs.
#[derive(Debug, Default)]
pub(super) struct OrgConceals {
    /// `[org] hide-emphasis-markers`, for buffers that open from now on.
    hide_emphasis: bool,
    /// `[org] link-descriptive` off: links show as typed in buffers that open from now on.
    literal_links: bool,
    buffers: HashMap<BufferId, Hiding>,
}

impl Editor {
    /// Whether Org buffers opened from now on hide emphasis's markers, as
    /// `org-hide-emphasis-markers` (`[org] hide-emphasis-markers`, ADR 0244).
    pub fn set_org_hide_emphasis_markers(&mut self, on: bool) {
        self.org_visibilities.looks.conceals.hide_emphasis = on;
    }

    /// Whether Org buffers opened from now on show a link's description, or its target, in
    /// place of the link, as `org-link-descriptive` (`[org] link-descriptive`, ADR 0244).
    pub fn set_org_link_descriptive(&mut self, on: bool) {
        self.org_visibilities.looks.conceals.literal_links = !on;
    }

    /// `org-toggle-link-display` in the selected buffer: links as typed, or their descriptions.
    /// Returns whether they now show their descriptions.
    ///
    /// # Errors
    ///
    /// That the buffer is not in Org mode.
    pub fn org_toggle_link_display(&mut self) -> Result<bool, String> {
        self.org_toggle_hiding(|hiding| {
            hiding.links = !hiding.links;
            hiding.links
        })
    }

    /// `org-toggle-emphasis-markers`, oso's, in the selected buffer: emphasis's markers hidden
    /// or as typed. Returns whether they are now hidden.
    ///
    /// # Errors
    ///
    /// That the buffer is not in Org mode.
    pub fn org_toggle_emphasis_markers(&mut self) -> Result<bool, String> {
        self.org_toggle_hiding(|hiding| {
            hiding.emphasis = !hiding.emphasis;
            hiding.emphasis
        })
    }

    fn org_toggle_hiding(
        &mut self,
        toggle: impl FnOnce(&mut Hiding) -> bool,
    ) -> Result<bool, String> {
        let id = self.window().buffer();
        if self.buffer(id).map(Buffer::mode) != Some(Mode::Org) {
            return Err("Not an Org buffer".into());
        }
        let mut hiding = self.org_hiding(id);
        let on = toggle(&mut hiding);
        self.org_visibilities
            .looks
            .conceals
            .buffers
            .insert(id, hiding);
        self.conceal_whole(id);
        Ok(on)
    }

    /// Gives Org buffer `id`, as it opens, what `[org]` says it hides.
    pub(super) fn org_conceal_at_open(&mut self, id: BufferId) {
        let conceals = &mut self.org_visibilities.looks.conceals;
        let hiding = Hiding {
            emphasis: conceals.hide_emphasis,
            links: !conceals.literal_links,
            keywords: false,
        };
        conceals.buffers.insert(id, hiding);
        self.conceal_whole(id);
    }

    /// Shows buffer `id` as typed, as another mode hides nothing.
    pub(super) fn org_conceal_off(&mut self, id: BufferId) {
        self.org_visibilities.looks.conceals.buffers.remove(&id);
        self.conceal_whole(id);
    }

    /// What buffer `id` hides: its toggles, and the `#+` with its glyphs; nothing in a buffer
    /// that is no Org buffer of the person's, or past the limit.
    fn org_hiding(&self, id: BufferId) -> Hiding {
        let Some(buffer) = self.buffer(id).filter(|buffer| {
            buffer.mode() == Mode::Org
                && !buffer.is_internal()
                && buffer.text().len() <= ORG_OUTLINE_LIMIT
        }) else {
            return Hiding::default();
        };
        let hiding = self
            .org_visibilities
            .looks
            .conceals
            .buffers
            .get(&id)
            .copied()
            .unwrap_or_default();
        Hiding {
            keywords: buffer.glyphs(),
            ..hiding
        }
    }

    /// Finds again all buffer `id` hides, and brings its windows along. O(n).
    pub(super) fn conceal_whole(&mut self, id: BufferId) {
        let hiding = self.org_hiding(id);
        let Some(buffer) = self.buffer_mut(id) else {
            return;
        };
        if !hiding.any() && !buffer.conceals_watched() {
            return;
        }
        buffer.watch_conceals(hiding.any());
        let before = buffer.drawn();
        let lines = buffer.text().line_count();
        let shown = self.cursor_lines(id);
        let hidden = self.found(id, 0..lines, hiding, &shown);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.conceal(0..lines, &hidden);
            let text = buffer.text().clone();
            buffer.set_shown(shown.iter().map(|&row| text.line_start(row)).collect());
        }
        self.whole_display_changed(id, before);
    }

    /// After each command, in every buffer whose markup hides: reads again the lines edited
    /// since, and those around them whose spans they hold, and shows as typed the lines that
    /// now hold a cursor, concealing again those that no longer do. Nothing when no line
    /// changed. O(buffers · cursors) plus the lines read.
    pub(crate) fn conceal_after_command(&mut self) {
        let ids: Vec<BufferId> = self
            .org_visibilities
            .looks
            .conceals
            .buffers
            .keys()
            .copied()
            .collect();
        for id in ids {
            if self.buffer(id).is_none() {
                self.org_visibilities.looks.conceals.buffers.remove(&id);
                continue;
            }
            if self.buffer(id).is_some_and(Buffer::conceals_watched) {
                self.conceal_changed_lines(id);
            }
        }
    }

    fn conceal_changed_lines(&mut self, id: BufferId) {
        let hiding = self.org_hiding(id);
        if !hiding.any() {
            // Past the limit now, or no longer Org: all shows as typed.
            self.conceal_whole(id);
            return;
        }
        let shown = self.cursor_lines(id);
        let Some(buffer) = self.buffer_mut(id) else {
            return;
        };
        let (dirt, was) = buffer.take_conceal_work();
        let text = buffer.text().clone();
        let row = |at: usize| text.offset_to_point(at.min(text.len())).row;
        let was: BTreeSet<usize> = was.into_iter().map(row).collect();
        buffer.set_shown(shown.iter().map(|&line| text.line_start(line)).collect());
        if dirt.is_empty() && was == shown {
            return;
        }
        let mut spans: Vec<Range<usize>> = was
            .symmetric_difference(&shown)
            .map(|&line| line..line + 1)
            .collect();
        let lines = text.line_count();
        for range in &dirt {
            // The lines it touched, the next, which a span from them may reach, and the one
            // before, whose span may have reached into them: `chained` judges the edited line
            // as it is now, and a line that no longer joins would leave that span hidden.
            let last = row(range.end);
            spans.push(row(range.start).saturating_sub(1)..(last + 2).min(lines));
        }
        spans.sort_by_key(|span| span.start);
        let mut merged: Vec<Range<usize>> = Vec::new();
        for span in spans {
            match merged.last_mut() {
                Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
                _ => merged.push(span),
            }
        }
        for span in merged {
            let span = self.chained(id, span);
            let hidden = self.found(id, span.clone(), hiding, &shown);
            self.conceal(id, span, &hidden);
        }
    }

    /// `span`, buffer lines, widened back to where a run of lines that hold each other's spans
    /// starts and on to where it ends, by at most [`CHAIN`] lines each way.
    fn chained(&self, id: BufferId, span: Range<usize>) -> Range<usize> {
        let Some(buffer) = self.buffer(id) else {
            return span;
        };
        let (text, display) = (buffer.text(), buffer.display());
        let joins = |row: usize| conceal::joins(line(text, &display, row, &mut String::new()));
        let mut start = span.start;
        while start > 0 && span.start - start < CHAIN && joins(start - 1) && joins(start) {
            start -= 1;
        }
        let mut end = span.end;
        while end < text.line_count() && end - span.end < CHAIN && joins(end - 1) && joins(end) {
            end += 1;
        }
        start..end
    }

    /// What buffer lines `lines` of `id` hide under `hiding`, in bytes, but on the lines of
    /// `shown`, read from the first as if no span came into it.
    fn found(
        &self,
        id: BufferId,
        lines: Range<usize>,
        hiding: Hiding,
        shown: &BTreeSet<usize>,
    ) -> Vec<Range<usize>> {
        let Some(buffer) = self.buffer(id).filter(|_| hiding.any()) else {
            return Vec::new();
        };
        let (text, display) = (buffer.text(), buffer.display());
        let mut texts: Vec<String> = vec![String::new(); lines.len()];
        let mut read = Vec::with_capacity(lines.len());
        for (row, owned) in lines.clone().zip(&mut texts) {
            read.push(line(text, &display, row, owned).protected);
        }
        let read: Vec<Line<'_>> = texts
            .iter()
            .zip(read)
            .map(|(text, protected)| Line { text, protected })
            .collect();
        let mut hidden = Vec::new();
        for (row, ranges) in lines.zip(conceal::conceals(&read, hiding)) {
            if shown.contains(&row) {
                continue;
            }
            let start = text.line_start(row);
            hidden.extend(
                ranges
                    .into_iter()
                    .map(|range| start + range.start..start + range.end),
            );
        }
        hidden
    }

    /// The lines of buffer `id` that hold a cursor of a window on it.
    pub(super) fn cursor_lines(&self, id: BufferId) -> BTreeSet<usize> {
        let Some(text) = self.buffer(id).map(Buffer::text) else {
            return BTreeSet::new();
        };
        self.windows
            .iter()
            .filter(|window| window.buffer() == id)
            .flat_map(|window| window.selections.iter())
            .map(|selection| text.offset_to_point(selection.cursor.min(text.len())).row)
            .collect()
    }

    /// Shows as typed, now, the lines `motion` takes the selected window's cursors to, so that
    /// a line motion lands by their text as typed, as it shows once there (ADR 0244, 4).
    /// Nothing in a buffer whose markup shows as typed.
    pub fn show_landing_lines_as_typed(
        &mut self,
        mut motion: impl FnMut(&DisplaySnapshot, &mut Selection) -> Result<(), Edge>,
    ) {
        let (window, buffer) = self.current();
        if !buffer.conceals_watched() {
            return;
        }
        let id = window.buffer();
        let display = buffer.display();
        let text = buffer.text();
        let mut rows: Vec<usize> = window
            .selections
            .iter()
            .map(|selection| {
                let mut moved = *selection;
                let _ = motion(&display, &mut moved);
                text.offset_to_point(moved.cursor.min(text.len())).row
            })
            .collect();
        rows.sort_unstable();
        rows.dedup();
        let starts: Vec<usize> = rows.iter().map(|&row| text.line_start(row)).collect();
        for row in rows {
            self.conceal(id, row..row + 1, &[]);
        }
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.add_shown(&starts);
        }
    }

    /// What the echo area says of the link under the selected window's primary cursor, as
    /// Org's help text for it says: `LINK: ` and its target, hidden or not (ADR 0244, 4). None
    /// off a link, or in a buffer that is no Org buffer of the person's or is past the limit.
    /// O(the line).
    pub fn org_link_at_point(&self) -> Option<String> {
        let (window, buffer) = self.current();
        if buffer.mode() != Mode::Org
            || buffer.is_internal()
            || buffer.text().len() > ORG_OUTLINE_LIMIT
        {
            return None;
        }
        let text = buffer.text();
        let at = window.selections.primary().cursor.min(text.len());
        let row = text.offset_to_point(at).row;
        let mut owned = String::new();
        let read = line(text, &buffer.display(), row, &mut owned);
        let target = conceal::link_target_at(read, at - text.line_start(row))?;
        Some(format!("LINK: {}", &read.text[target]))
    }
}

/// Buffer line `row` of `text` as the finder reads it, its text put in `owned`; a line past
/// [`LINE_LIMIT`] is read as empty and protected, which hides nothing and takes no span.
fn line<'a>(text: &Rope, display: &DisplaySnapshot, row: usize, owned: &'a mut String) -> Line<'a> {
    let start = text.line_start(row);
    let end = text.line_end(row);
    if end - start > LINE_LIMIT {
        owned.clear();
        return Line {
            text: owned,
            protected: true,
        };
    }
    owned.clear();
    owned.extend(text.chunks_in_range(start..end));
    Line {
        text: owned,
        protected: display.in_protecting_block(start),
    }
}

#[cfg(test)]
mod tests;
