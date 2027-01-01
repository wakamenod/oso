//! Same-width glyphs (ADR 0240): an Org buffer's heading stars and list bullets drawn as the
//! author's org-modern draws them, a character a cell, so that no column moves. Only what is
//! drawn changes: [`row_clusters`](super::row_clusters) hands the renderer a
//! [`CellKind::Glyph`] in place of the buffer's cluster, and every other reader of the display's
//! clusters, motion, words, wrapping, search and copy, sees the buffer's text.
//!
//! Must not depend on: the WrapMap, windows or the renderer.
//!
//! - A heading, a line of stars and a space: its last star is the level's bullet, `◉ ○ ◈ ◇ ✳`
//!   for levels 1 to 5 and `✳` past them, in the heading's face; its other stars are blank, but
//!   as typed while the lines have prefixes, as org-modern leaves them under `org-indent-mode`.
//! - A list bullet, `-` or `+` after any blanks or `*` after one at least, then a blank: `◦`
//!   for `-` and `+`, `•` for `*`.
//! - A table's bars and separators and a rule's dashes in box drawing ([`tables`]).
//! - The separators between the columns of a table lined up by padding as `│` (ADR 0384).
//! - None in a block Org fontifies as its own text (src, example, export), which runs from
//!   its `#+begin_` to its `#+end_` or to the next heading, nor on the heading that ends one
//!   there ([`LinePrefixes::in_protecting_block`](super::line_prefixes::LinePrefixes)).

use super::cell::CellKind;
use super::line_prefixes::{MOST_READ, PrefixRule};
use super::{DisplayCluster, DisplayMap, DisplayPoint, DisplaySnapshot};
use crate::rope::Rope;
use crate::sum_tree::Bias;

/// A heading's last star by its level, from level 1: org-modern's `org-modern-replace-stars`.
/// Deeper levels take the last.
const LEVELS: [&str; 5] = ["◉", "○", "◈", "◇", "✳"];

/// What a heading's leading stars are drawn as while they are hidden.
const HIDDEN: &str = " ";

mod tables;

/// The glyphs of a display line (ADR 0240).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum LineGlyphs {
    /// None.
    #[default]
    None,
    /// A heading's `stars`, whose title's face starts at `title`; the stars before its last are
    /// blank if `hidden`.
    Stars {
        stars: usize,
        hidden: bool,
        title: usize,
    },
    /// A list's bullet at `column`, drawn as `glyph`.
    Bullet { column: usize, glyph: &'static str },
    /// A table row's or a rule's glyphs, by their offsets, in order.
    Cells(Vec<(usize, &'static str)>),
}

impl LineGlyphs {
    /// Draws `cluster`, one of its line's, as its glyph if it has one: as text in the same
    /// cells, with no whitespace mark.
    pub(crate) fn apply(&self, cluster: &mut DisplayCluster<'_>) {
        // A tab that parts two columns takes one cell, as what is before it is padded up to there.
        let parts = cluster.kind == CellKind::Tab && cluster.cells == 1;
        if cluster.kind != CellKind::Text && !(parts && matches!(self, Self::Cells(_))) {
            return;
        }
        let (text, faced_at) = match self {
            Self::None => return,
            &Self::Stars {
                stars,
                hidden,
                title,
            } if cluster.column < stars => {
                if cluster.column + 1 == stars {
                    (LEVELS[(stars - 1).min(LEVELS.len() - 1)], title)
                } else if hidden {
                    (HIDDEN, cluster.offset)
                } else {
                    return;
                }
            }
            &Self::Bullet { column, glyph } if cluster.column == column => (glyph, cluster.offset),
            Self::Cells(cells) => {
                match cells.binary_search_by_key(&cluster.offset, |&(at, _)| at) {
                    Ok(index) => (cells[index].1, cluster.offset),
                    Err(_) => return,
                }
            }
            Self::Stars { .. } | Self::Bullet { .. } => return,
        };
        cluster.text = text;
        cluster.kind = CellKind::Glyph { faced_at };
        cluster.whitespace = false;
    }
}

impl DisplayMap {
    /// Draws the stars and bullets of `buffer` as glyphs, or as typed (ADR 0240), and says so
    /// to caches of rows through the fold revision. O(n) if the headings and blocks are not
    /// held yet, which reads every line's start, once.
    pub(crate) fn set_glyphs(&mut self, buffer: &Rope, on: bool) {
        if on != self.prefixes.glyphs() {
            let rule = self.prefixes.rule();
            self.prefixes.set(buffer, rule, on);
            self.fold_revision += 1;
        }
    }

    /// Whether the stars and bullets are drawn as glyphs (ADR 0240).
    pub(crate) fn glyphs(&self) -> bool {
        self.prefixes.glyphs()
    }
}

impl DisplaySnapshot {
    /// The glyphs of display line `line`, as org-modern draws them (ADR 0240); none while they
    /// are off. O(log n) plus its first clusters, the line if it starts with a `|` or a `-`
    /// past its blanks, at most [`tables::MOST_LINE`] bytes, and the blocks' lines of its
    /// section if it has glyphs.
    pub(crate) fn line_glyphs(&self, line: usize) -> LineGlyphs {
        if self.has_padding() {
            let start = self.display_point_to_offset(DisplayPoint::new(line, 0), Bias::Left);
            let end = self.display_point_to_offset(DisplayPoint::new(line + 1, 0), Bias::Left);
            return LineGlyphs::Cells(self.separators(start, end));
        }
        if !self.prefixes.glyphs() {
            return LineGlyphs::None;
        }
        let start = self.display_point_to_offset(DisplayPoint::new(line, 0), Bias::Left);
        let found = shape(
            self.clusters(DisplayPoint::new(line, 0))
                .take_while(|cluster| cluster.column <= MOST_READ),
        );
        let found = match found {
            Shape::None => match self.table_glyphs(start) {
                LineGlyphs::None => return LineGlyphs::None,
                cells => Shape::Cells(cells),
            },
            found => found,
        };
        match found {
            Shape::None => LineGlyphs::None,
            _ if self.prefixes.in_protecting_block(start) => LineGlyphs::None,
            Shape::Cells(cells) => cells,
            Shape::Heading(stars) => LineGlyphs::Stars {
                stars,
                hidden: self.prefixes.rule() == PrefixRule::None,
                title: start + stars,
            },
            Shape::Bullet(column, glyph) => LineGlyphs::Bullet { column, glyph },
        }
    }
}

/// What a line starts with, for its glyphs.
enum Shape {
    None,
    /// Stars and a space: a heading's.
    Heading(usize),
    /// A bullet at a column and a blank after it, with its glyph.
    Bullet(usize, &'static str),
    /// A table row's or a rule's.
    Cells(LineGlyphs),
}

/// What the line whose clusters from its start are `clusters` starts with, as org-modern reads
/// it: stars then a space at the line's start are a heading; a `-` or `+` after any blanks, or
/// a `*` after one blank at least, then a space or a tab, is a bullet.
fn shape<'a>(clusters: impl Iterator<Item = DisplayCluster<'a>>) -> Shape {
    let mut clusters = clusters.peekable();
    let text = |cluster: &DisplayCluster<'_>, of: &[&str]| {
        cluster.kind == CellKind::Text && of.contains(&cluster.text)
            || cluster.kind == CellKind::Tab && of.contains(&"\t")
    };
    let mut stars = 0;
    while clusters.next_if(|cluster| text(cluster, &["*"])).is_some() {
        stars += 1;
    }
    if stars > 0 {
        return match clusters.peek() {
            Some(cluster) if text(cluster, &[" "]) => Shape::Heading(stars),
            // A line of stars is a bullet's only if its blanks come first.
            _ => Shape::None,
        };
    }
    let mut indented = false;
    while clusters
        .next_if(|cluster| text(cluster, &[" ", "\t"]))
        .is_some()
    {
        indented = true;
    }
    let Some(bullet) = clusters.next() else {
        return Shape::None;
    };
    let glyph = match bullet.text {
        "-" | "+" => "◦",
        "*" if indented => "•",
        _ => return Shape::None,
    };
    match clusters.next() {
        Some(blank) if bullet.kind == CellKind::Text && text(&blank, &[" ", "\t"]) => {
            Shape::Bullet(bullet.column, glyph)
        }
        _ => Shape::None,
    }
}

#[cfg(test)]
mod tests;
