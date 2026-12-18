//! The key list after a prefix key (ADR 0117, step 6): one panel along the bottom of its
//! anchor, the card's (ADR 0315), of `key → name` entries in columns, down then across, a
//! column as wide as its widest entry. It takes at most a quarter of the anchor's rows, and at
//! least 3 where the anchor has them; what does not fit goes on further pages, and its last row
//! says which, `1 of 3 · C-h for more`. It is never drawn with a prompt or a menu.
//!
//! Must not depend on: key presses or commands; a frame only reads what the dispatcher shows.

use std::ops::Range;

use oso_core::display_map::text_clusters;
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatFamily};
use oso_render::{
    Bands, Face, FloatFill, Layer, Pane, PaneContent, PaneId, PaneRows, Panel, Rules, Span,
};

use crate::dispatch::{KeyListEntry, KeyListShown};

/// The base of the key list's panes, a range of its own past the toast's.
const KEY_LIST_PANES: u32 = 1 << 28;

/// The list's panel, over every other float and their contents but the toast (ADR 0315).
pub(super) const PANEL: Layer = Layer(Layer::FLOAT_CONTENT.0 + 2);
/// Its text, over its panel.
const TEXT: Layer = Layer(Layer::FLOAT_CONTENT.0 + 3);

/// The fewest rows the list takes where its anchor has them (ADR 0315, Q10).
const LEAST_ROWS: usize = 3;

/// Between an entry's key and its name.
const ARROW: &str = " → ";

/// Between two columns.
const GAP: usize = 2;

/// Spaces that pad an entry to its column; wider pads are cut, as no column is wider.
const SPACES: &str = "                                                                ";

/// What marks a name cut short.
const CUT: &str = "…";

/// The key list to draw: where it goes, and which entries each row shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct KeyListPlaced {
    /// The anchor its panel and shadow are cut to.
    anchor: CellRect,
    /// The cells its panel covers.
    outer: CellRect,
    /// The cells its text takes, a column in from each side.
    inner: CellRect,
    /// The widest key, in cells, and a column's cells.
    key_cells: usize,
    column_cells: usize,
    /// How many columns, the rows of entries a page has, the page shown and how many.
    columns: usize,
    rows: usize,
    page: usize,
    pages: usize,
}

/// The key list's spans, and each row's of them, the page line's last where it has one.
pub(super) struct KeyListSpans<'a> {
    placed: KeyListPlaced,
    spans: Vec<Span<'a>>,
    rows: Vec<Range<usize>>,
}

impl KeyListPlaced {
    /// The list `shown` lays out in `anchor`, if it has entries and the anchor has room for a
    /// row of them.
    fn of(anchor: CellRect, shown: &KeyListShown) -> Option<Self> {
        let entries = shown.entries();
        let inner_columns = anchor
            .columns
            .checked_sub(4)
            .filter(|&columns| columns > 0)?;
        if entries.is_empty() || anchor.rows == 0 {
            return None;
        }
        let key_cells = (entries.iter())
            .map(|entry| cells_of(&entry.key))
            .max()
            .unwrap_or(0);
        let name_cells = (entries.iter())
            .map(|entry| cells_of(&entry.name))
            .max()
            .unwrap_or(0);
        let column_cells = (key_cells + cells_of(ARROW) + name_cells).min(inner_columns);
        let columns = ((inner_columns + GAP) / (column_cells + GAP)).max(1);
        let most = (anchor.rows / 4).max(LEAST_ROWS).min(anchor.rows);
        let all_rows = entries.len().div_ceil(columns);
        let (rows, pages) = if all_rows <= most {
            (all_rows, 1)
        } else {
            // The last row says which page shows; a list of one row has room for none.
            let rows = most.saturating_sub(1).max(1);
            (rows, entries.len().div_ceil(rows * columns))
        };
        let shown_rows = rows + usize::from(pages > 1 && most > 1);
        let outer = CellRect {
            row: anchor.row + anchor.rows - shown_rows,
            column: anchor.column + 1,
            rows: shown_rows,
            columns: anchor.columns - 2,
        };
        let inner = CellRect {
            column: outer.column + 1,
            columns: inner_columns,
            ..outer
        };
        Some(Self {
            anchor,
            outer,
            inner,
            key_cells,
            column_cells,
            columns,
            rows,
            page: shown.page(pages),
            pages,
        })
    }

    /// The entry at `row` and `column` of the page shown, if there is one.
    fn entry<'e>(
        &self,
        entries: &'e [KeyListEntry],
        (row, column): (usize, usize),
    ) -> Option<&'e KeyListEntry> {
        let index = self.page * self.rows * self.columns + column * self.rows + row;
        entries.get(index)
    }
}

impl<'a> KeyListSpans<'a> {
    /// The list's spans, if `shown` shows one and neither a prompt nor a menu, `menu_shown`,
    /// does, and the keys in progress are not withheld around a secret (ADR 0044). Its page line is written into `page`, which the frame keeps.
    pub(super) fn of(
        editor: &Editor,
        (shown, page): (Option<&'a KeyListShown>, &'a mut String),
        menu_shown: bool,
    ) -> Option<Self> {
        let hidden = menu_shown || editor.prompt().is_some() || editor.keys_withheld();
        let shown = shown.filter(|_| !hidden)?;
        let placed = KeyListPlaced::of(editor.float_anchor(FloatFamily::Card), shown)?;
        let entries = shown.entries();
        let (mut spans, mut rows) = (Vec::new(), Vec::with_capacity(placed.outer.rows));
        for row in 0..placed.rows {
            let start = spans.len();
            for column in 0..placed.columns {
                let Some(entry) = placed.entry(entries, (row, column)) else {
                    break;
                };
                if column > 0 {
                    spans.push(Span {
                        text: &SPACES[..GAP],
                        face: Face::Text,
                    });
                }
                entry_spans(entry, (placed.key_cells, placed.column_cells), &mut spans);
            }
            rows.push(start..spans.len());
        }
        if placed.outer.rows > placed.rows {
            use std::fmt::Write as _;
            let _ = write!(
                page,
                "{} of {} · C-h for more",
                placed.page + 1,
                placed.pages
            );
            let page: &'a String = page;
            let start = spans.len();
            spans.push(Span {
                text: page,
                face: Face::KeyListDim,
            });
            rows.push(start..spans.len());
        }
        Some(Self {
            placed,
            spans,
            rows,
        })
    }

    /// The row its panel starts on.
    pub(super) fn top(&self) -> usize {
        self.placed.outer.row
    }

    /// Its lines, one per row, the page line last where it has one.
    pub(super) fn lines(&'a self) -> Vec<&'a [Span<'a>]> {
        (self.rows.iter())
            .map(|row| &self.spans[row.clone()])
            .collect()
    }
}

/// An entry's spans: its key, padded to `key_cells`, the arrow, and its name, cut to fit a
/// column of `column_cells` and padded to it.
fn entry_spans<'a>(
    entry: &'a KeyListEntry,
    (key_cells, column_cells): (usize, usize),
    spans: &mut Vec<Span<'a>>,
) {
    let key = cut_to(&entry.key, column_cells);
    spans.push(Span {
        text: key,
        face: Face::KeyListKey,
    });
    let mut used = cells_of(key);
    let pad = key_cells.saturating_sub(used).min(column_cells - used);
    spans.push(Span {
        text: &SPACES[..pad.min(SPACES.len())],
        face: Face::Text,
    });
    used += pad;
    let arrow_cells = cells_of(ARROW);
    if used + arrow_cells >= column_cells {
        return;
    }
    spans.push(Span {
        text: ARROW,
        face: Face::KeyListDim,
    });
    used += arrow_cells;
    let room = column_cells - used;
    let face = if entry.more {
        Face::KeyListPrefix
    } else {
        Face::Text
    };
    if cells_of(&entry.name) <= room {
        spans.push(Span {
            text: &entry.name,
            face,
        });
        used += cells_of(&entry.name);
    } else {
        let name = cut_to(&entry.name, room - 1);
        spans.push(Span { text: name, face });
        spans.push(Span {
            text: CUT,
            face: Face::KeyListDim,
        });
        used += cells_of(name) + 1;
    }
    let pad = column_cells.saturating_sub(used).min(SPACES.len());
    spans.push(Span {
        text: &SPACES[..pad],
        face: Face::Text,
    });
}

/// The longest start of `text` that takes at most `cells`.
fn cut_to(text: &str, cells: usize) -> &str {
    let mut used = 0;
    let mut end = 0;
    for cluster in text_clusters(text, 0) {
        if used + cluster.cells > cells {
            break;
        }
        used += cluster.cells;
        end = cluster.offset + cluster.text.len();
    }
    &text[..end]
}

/// The cells `text` takes on a row.
fn cells_of(text: &str) -> usize {
    text_clusters(text, 0).map(|cluster| cluster.cells).sum()
}

/// The list's panes into `list`, if it shows: its panel, cut to its anchor, and `lines`, its
/// rows, over every float but the toast.
pub(super) fn panes<'a>(
    (spans, lines): (Option<&'a KeyListSpans<'a>>, Option<&'a [&'a [Span<'a>]]>),
    list: &mut Vec<Pane<'a>>,
) {
    let (Some(spans), Some(lines)) = (spans, lines) else {
        return;
    };
    let placed = &spans.placed;
    list.push(Pane {
        id: PaneId(KEY_LIST_PANES),
        region: placed.anchor,
        layer: PANEL,
        origin: None,
        background: None,
        panel: Some(Panel {
            cells: placed.outer,
            field: None,
            field_room: placed.outer,
            keys: &[],
            selected: None,
            marked: None,
            fill: FloatFill::Surface,
            edge: Face::FloatEdge,
            chips: &[],
        }),
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::Lines(&[]),
        dim: 0.0,
    });
    list.push(Pane {
        id: PaneId(KEY_LIST_PANES + 1),
        region: placed.inner,
        layer: TEXT,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::Lines(lines),
        dim: 0.0,
    });
}

#[cfg(test)]
mod tests;
