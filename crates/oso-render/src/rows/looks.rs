//! The font styles, underlines and strikes a row's text takes from its highlights, where its view
//! has any (ADR 0165, "The look: styles"; ADR 0228's strike).
//!
//! Must not depend on: the GPU, `text` or the display model.
//!
//! - They are put on the row once it is read, so a style is what the shaper is given, and
//!   compared as the text is. While the revision holds, the row's runs are walked again and
//!   compared with those it was read with: highlights that come late shape it again, and nothing
//!   stale is drawn. That walk is a seek a row, as its colours take, and its cursor's allocation.
//! - A style starts and ends at a cluster's first byte, so none is cut.
//! - A row of text in no view of styles costs one test that it had none.

use oso_core::syntax::Highlights;
use oso_platform::text::FontStyle;

use super::{Rows, ShapedRow};
use crate::pane::{Face, Look};

/// The most stretches of a row's text in a style of their own, each a piece to shape, and the
/// most underlined or struck, each a rectangle: past them, a row's text is regular, and has no
/// line under or through it. A row of text has a few; a crafted one could have one every other column.
pub(super) const MAX_STRETCHES: usize = 8;

/// The most stretches of inlay hints in a row in their own style, apart from those of its text: a
/// hint past them is regular (ADR 0369).
pub(super) const MAX_HINT_STRETCHES: usize = 32;

/// What a row draws besides its text and colours.
#[derive(Default)]
pub(super) struct RowLooks {
    /// Where in the buffer the text's look changes, from none, and what to: what [`same`]
    /// compares while the revision holds.
    changes: Vec<(usize, Look)>,
    /// Where in the row's text the font style changes, from regular, and what to.
    pub(super) styles: Vec<(u32, FontStyle)>,
    /// Underlined cells: their first column, from the row's base, and how many.
    underlines: Vec<(usize, usize)>,
    /// Those of a run's places (ADR 0361), whose line is in their own colour.
    places: Vec<(usize, usize)>,
    /// Struck cells, as the underlined.
    strikes: Vec<(usize, usize)>,
    /// Whether the row just read has an inlay hint.
    pub(super) hinted: bool,
}

impl RowLooks {
    /// About the memory it holds, for the store's budget.
    pub(super) fn bytes(&self) -> usize {
        use std::mem::size_of;
        size_of::<Self>()
            + self.changes.capacity() * size_of::<(usize, Look)>()
            + self.styles.capacity() * size_of::<(u32, FontStyle)>()
            + (self.underlines.capacity() + self.strikes.capacity()) * size_of::<(usize, usize)>()
            + self.places.capacity() * size_of::<(usize, usize)>()
    }

    pub(super) fn clear(&mut self) {
        self.changes.clear();
        self.styles.clear();
        self.underlines.clear();
        self.places.clear();
        self.strikes.clear();
        self.hinted = false;
    }
}

impl ShapedRow {
    /// Where its font style changes.
    pub(super) fn styles(&self) -> &[(u32, FontStyle)] {
        self.looks.as_ref().map_or(&[], |looks| &looks.styles)
    }

    /// Its underlined cells, from its base.
    pub(crate) fn underlines(&self) -> &[(usize, usize)] {
        self.looks.as_ref().map_or(&[], |looks| &looks.underlines)
    }

    /// Its underlined cells of a run's places, from its base.
    pub(crate) fn places(&self) -> &[(usize, usize)] {
        self.looks.as_ref().map_or(&[], |looks| &looks.places)
    }

    /// Its struck cells, from its base.
    pub(crate) fn strikes(&self) -> &[(usize, usize)] {
        self.looks.as_ref().map_or(&[], |looks| &looks.strikes)
    }

    /// Takes `looks`, as it was read with them.
    pub(super) fn keep_looks(&mut self, looks: &RowLooks) {
        // No change means no underline and no strike, and no style but a bold view's.
        if looks.changes.is_empty() && looks.styles.is_empty() {
            self.looks = None;
        } else {
            let kept = self.looks.get_or_insert_default();
            kept.changes.clone_from(&looks.changes);
            kept.styles.clone_from(&looks.styles);
            kept.underlines.clone_from(&looks.underlines);
            kept.places.clone_from(&looks.places);
            kept.strikes.clone_from(&looks.strikes);
        }
    }
}

impl Rows {
    /// Puts the styles, underlines and strikes `highlights` gives, if any, on the row just read, and
    /// their own style on its inlay hints (ADR 0369), cutting its pieces where a style changes. An
    /// escape, a box, a whitespace mark and the wrap mark stay regular.
    pub(super) fn put_looks(&mut self, highlights: Option<&Highlights>) {
        if let Some(highlights) = highlights {
            (self.looks.changes).extend(changes(highlights, &self.clusters));
        } else if !self.looks.hinted {
            return;
        }
        let hint = Look::of_face(Face::InlayHint).style;
        let mut stretches = Stretches::of(MAX_STRETCHES);
        let mut hints = Stretches::of(MAX_HINT_STRETCHES);
        let (mut last, read) = (FontStyle::Regular, self.breaks.len());
        let mut clusters = self.clusters.iter().peekable();
        let mut changes = self.looks.changes.iter().peekable();
        let mut look = Look::default();
        for grapheme in &self.graphemes {
            while let Some((_, offset)) = clusters.next_if(|(start, _)| *start <= grapheme.column) {
                while let Some((_, next)) = changes.next_if(|(start, _)| start <= offset) {
                    look = *next;
                }
            }
            let lined = !matches!(
                grapheme.face,
                Face::WrapMark | Face::FoldPlaceholder | Face::InlayHint
            );
            let cells = grapheme.cells as usize;
            if look.underlined && lined {
                let lines = if look.place {
                    &mut self.looks.places
                } else {
                    &mut self.looks.underlines
                };
                push_line(lines, grapheme.column, cells);
            }
            if look.struck && lined {
                push_line(&mut self.looks.strikes, grapheme.column, cells);
            }
            let in_hint = grapheme.face == Face::InlayHint;
            let of_hint = hints.next(if in_hint { hint } else { FontStyle::Regular });
            let style = match grapheme.face {
                Face::Text => stretches.next(look.style),
                _ => of_hint,
            };
            if style != last {
                last = style;
                self.looks.styles.push((grapheme.byte, style));
                self.breaks.push(grapheme.byte);
            }
        }
        if self.breaks.len() > read {
            self.breaks.sort_unstable();
            self.breaks.dedup();
        }
    }

    /// Puts bold on the text of the row just read, in a view whose text is all bold (ADR 0354),
    /// cutting its pieces around what stays regular, as [`Rows::put_looks`] does.
    pub(super) fn put_bold(&mut self) {
        let mut stretches = Stretches::of(MAX_STRETCHES);
        let (mut last, read) = (FontStyle::Regular, self.breaks.len());
        for grapheme in &self.graphemes {
            let style = if grapheme.face == Face::Text {
                stretches.next(FontStyle::Bold)
            } else {
                stretches.next(FontStyle::Regular)
            };
            if style != last {
                last = style;
                self.looks.styles.push((grapheme.byte, style));
                self.breaks.push(grapheme.byte);
            }
        }
        if self.breaks.len() > read {
            self.breaks.sort_unstable();
            self.breaks.dedup();
        }
    }

    /// Puts the styles the faces of the line just read have in a line: a key's and a group's name in
    /// the key list (ADR 0326, as amended), the selected window's name in its header, a key to
    /// press, on a chip or not, keys in progress, and a list's selected name (ADR 0354), and the title of a call's questions in their
    /// float (ADR 0353), alone. A piece starts wherever a face does.
    pub(super) fn put_line_styles(&mut self) {
        let mut stretches = Stretches::of(MAX_STRETCHES);
        let mut last = FontStyle::Regular;
        for grapheme in &self.graphemes {
            let look = match grapheme.face {
                Face::KeyListKey
                | Face::KeyListGroup
                | Face::HeaderName
                | Face::HeaderDevice
                | Face::RequestTitle
                | Face::TellTitle
                | Face::TellFailed
                | Face::Key
                | Face::MenuKey
                | Face::OrgStrong
                | Face::CompletionName
                | Face::CompletionNameMatch => Look::of_face(grapheme.face),
                _ => Look::default(),
            };
            let style = stretches.next(look.style);
            if style != last {
                last = style;
                self.looks.changes.push((grapheme.byte as usize, look));
                self.looks.styles.push((grapheme.byte, style));
            }
        }
    }
}

/// Where the look of a row of `clusters` changes, from none, and what to: a cluster takes the one
/// its first byte has. A seek, and a step a run.
fn changes(
    highlights: &Highlights,
    clusters: &[(usize, usize)],
) -> impl Iterator<Item = (usize, Look)> {
    let range = match (clusters.first(), clusters.last()) {
        (Some(&(_, first)), Some(&(_, last))) => first..last.saturating_add(1),
        _ => 0..0,
    };
    let mut last = Look::default();
    (highlights.runs(range)).filter_map(move |(range, highlight)| {
        let look = Look::of(highlight);
        (std::mem::replace(&mut last, look) != look).then_some((range.start, look))
    })
}

/// Whether a row of `clusters`, read with `looks`, has the same from `styles` now, at the same
/// revision of its buffer. Nothing without `styles`.
pub(super) fn same(
    styles: Option<&Highlights>,
    clusters: &[(usize, usize)],
    looks: Option<&RowLooks>,
) -> bool {
    let was = looks.map_or(&[][..], |looks| &looks.changes);
    match styles {
        Some(highlights) if !clusters.is_empty() => {
            changes(highlights, clusters).eq(was.iter().copied())
        }
        _ => was.is_empty(),
    }
}

/// The stretches of a style of a row's clusters, in order, up to `most` of them.
struct Stretches {
    last: FontStyle,
    count: usize,
    most: usize,
}

impl Stretches {
    fn of(most: usize) -> Self {
        Self {
            last: FontStyle::Regular,
            count: 0,
            most,
        }
    }

    /// The style the next cluster is shaped in, if it asks for `style`.
    fn next(&mut self, style: FontStyle) -> FontStyle {
        let mut style = style;
        if style != self.last && style != FontStyle::Regular {
            if self.count == self.most {
                style = FontStyle::Regular;
            } else {
                self.count += 1;
            }
        }
        self.last = style;
        style
    }
}

/// Adds `cells` at `column` to `lines`, a row's underlined or struck cells, joining the last if
/// it ends there, up to [`MAX_STRETCHES`] of them.
fn push_line(lines: &mut Vec<(usize, usize)>, column: usize, cells: usize) {
    let room = lines.len() < MAX_STRETCHES;
    match lines.last_mut() {
        Some((start, width)) if *start + *width == column => *width += cells,
        _ if room => lines.push((column, cells)),
        _ => {}
    }
}

#[cfg(test)]
mod hint_tests;
#[cfg(test)]
mod line_tests;
#[cfg(test)]
mod tests;
