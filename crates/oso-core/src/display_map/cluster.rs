//! What a display row is made of: its grapheme clusters, what each draws on the cell grid, and
//! the clusters of text that is no buffer's.
//!
//! Must not depend on: the display map or its layers, `selection`, `buffer`, `window` or other
//! editor state, fonts or the GPU.

use super::cell::{CellKind, CellStyle, Clusters, Escape, escape};
#[cfg(doc)]
use super::row_clusters;

/// One grapheme cluster on a display row, for rendering and hit testing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayCluster<'a> {
    /// The buffer offset where the cluster starts, or the offset in the text
    /// given to [`text_clusters`].
    pub offset: usize,
    /// The first cell it takes.
    pub column: usize,
    /// How many cells it takes. A tab takes the cells up to its tab stop.
    pub cells: usize,
    /// The cluster's text in the buffer, or in the text given to
    /// [`text_clusters`].
    pub text: &'a str,
    /// What to draw: the text, blank cells for a tab, or an escape (boxed
    /// for an invisible character or one past a cluster's limits).
    pub kind: CellKind,
    /// Whether it is drawn with its whitespace mark, if it has one (ADR 0097). Only
    /// [`row_clusters`] sets it, as it is asked, and never for a preedit's clusters.
    pub whitespace: bool,
}

/// What one piece of a display cluster puts on the cell grid: its text in
/// `cells` cells from `column`. See [`DisplayCluster::for_each_run`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRun<'a> {
    /// The first cell it takes.
    pub column: usize,
    /// How many cells it takes.
    pub cells: usize,
    /// What to draw there. Never a control character or a bidi control.
    pub text: &'a str,
    /// How to draw it.
    pub style: CellStyle,
}

impl DisplayCluster<'_> {
    /// Calls `run` for what this cluster draws, in column order: its text,
    /// a space across a tab's cells, or an escape's label with one run per
    /// cell. Everything that draws the grid goes through here, so the
    /// renderer and the text-grid snapshots agree (ADR 0045).
    pub fn for_each_run(&self, mut run: impl FnMut(CellRun<'_>)) {
        if self.whitespace
            && let Some(mark) = self.whitespace_mark()
        {
            run(CellRun {
                column: self.column,
                cells: if self.kind == CellKind::Tab {
                    1
                } else {
                    self.cells
                },
                text: mark,
                style: CellStyle::Whitespace,
            });
            if self.kind == CellKind::Tab && self.cells > 1 {
                run(CellRun {
                    column: self.column + 1,
                    cells: self.cells - 1,
                    text: " ",
                    style: CellStyle::Text,
                });
            }
            return;
        }
        let text = match self.kind {
            CellKind::Text
            | CellKind::Placeholder
            | CellKind::Hint
            | CellKind::Pad
            | CellKind::Cut
            | CellKind::Glyph { .. } => self.text,
            // A space keeps ligatures from forming across the tab, and
            // draws nothing.
            CellKind::Tab => " ",
            CellKind::LineBreak => return,
            CellKind::Control(_)
            | CellKind::Invisible(_)
            | CellKind::PastLimit(_)
            | CellKind::InvalidByte(_) => {
                let style = match self.kind {
                    CellKind::Invisible(_) | CellKind::PastLimit(_) => CellStyle::Boxed,
                    _ => CellStyle::Escape,
                };
                let escape = self.kind.escape();
                let label = escape.as_ref().map_or("?", Escape::as_str);
                for (index, c) in label.char_indices() {
                    run(CellRun {
                        column: self.column + index,
                        cells: 1,
                        text: &label[index..index + c.len_utf8()],
                        style,
                    });
                }
                return;
            }
        };
        run(CellRun {
            column: self.column,
            cells: self.cells,
            text,
            style: CellStyle::Text,
        });
    }
}

impl DisplayCluster<'_> {
    /// The mark whitespace shows in this cluster's place, if it is whitespace that has one.
    /// A space a mark or a selector follows is drawn as it is, so that nothing after it is
    /// hidden behind the mark.
    fn whitespace_mark(&self) -> Option<&'static str> {
        let mut chars = self.text.chars();
        let (first, rest) = (chars.next()?, chars.next());
        match self.kind {
            CellKind::Tab => Some("»"),
            CellKind::Text if rest.is_some() => None,
            CellKind::Text => match first {
                '\u{3000}' => Some("□"),
                '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' => Some("·"),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The clusters of `text` that is no buffer's, such as a modeline's, as one row
/// from `column`. A row of its own has no tab stops and no next line, so tabs and
/// line breaks are escapes like other control characters, and neither ends the row
/// early. Offsets are in `text`.
pub fn text_clusters(text: &str, mut column: usize) -> impl Iterator<Item = DisplayCluster<'_>> {
    let mut clusters = Clusters::new(text);
    // The line feed of a `\r\n`.
    let mut line_feed = None;
    std::iter::from_fn(move || {
        let (offset, text, kind, cells) = line_feed.take().or_else(|| clusters.next())?;
        let control = |c| {
            let label = escape(c).map_or(1, |escape| escape.as_str().len());
            (CellKind::Control(c), label)
        };
        let (text, (kind, cells)) = match kind {
            CellKind::Tab => (text, control('\t')),
            CellKind::LineBreak if text == "\r\n" => {
                line_feed = Some((offset + 1, &text[1..], kind, cells));
                (&text[..1], control('\r'))
            }
            CellKind::LineBreak => (text, control('\n')),
            _ => (text, (kind, cells)),
        };
        let cluster = DisplayCluster {
            offset,
            column,
            cells,
            text,
            kind,
            whitespace: false,
        };
        column = column.saturating_add(cells);
        Some(cluster)
    })
}

impl CellKind {
    /// Whether its cells show in the line with no text of the buffer behind them, as a hint's and
    /// padding's do.
    pub fn adds_cells(self) -> bool {
        matches!(self, Self::Hint | Self::Pad)
    }

    /// The escape this cluster is drawn as, instead of its text: for
    /// control and invisible characters, characters past a cluster's limits
    /// and invalid bytes.
    pub fn escape(self) -> Option<Escape> {
        match self {
            Self::Control(c) | Self::Invisible(c) => escape(c),
            Self::PastLimit(c) => Some(Escape::code_point(c)),
            Self::InvalidByte(byte) => Some(Escape::byte(byte)),
            Self::Text
            | Self::Tab
            | Self::LineBreak
            | Self::Placeholder
            | Self::Hint
            | Self::Pad
            | Self::Cut
            | Self::Glyph { .. } => None,
        }
    }
}
