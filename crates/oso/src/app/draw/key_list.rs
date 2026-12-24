//! The key list after a prefix key (ADR 0117, step 6): a float where a completion's opens
//! (ADR 0315), as large as what it lists, over every other float but the toast. Its first row
//! says the keys typed and what the prefix is for; under it are the groups in columns, each
//! under its title, a key's cap before what it does; and its last row says its own keys.
//! A few entries have no group titles. What does not fit the window goes on further pages, all
//! in a float of one size. It is never drawn with a prompt or a menu.
//!
//! Must not depend on: key presses or commands; a frame only reads what the dispatcher shows.

mod columns;

use oso_core::complete;
use oso_core::display_map::text_clusters;
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatFamily};
use oso_render::{
    Bands, Face, FloatFill, InFloat, Layer, Pane, PaneContent, PaneId, PaneRows, Panel, Rules, Span,
};

use self::columns::{COLUMN_GAP, Column, Columns, Item};
use crate::dispatch::{KeyListEntry, KeyListShown};

/// The base of the key list's panes, a range of its own past the toast's.
const KEY_LIST_PANES: u32 = 1 << 28;

/// The list's panel, over every other float and their contents but the toast (ADR 0315).
pub(super) const PANEL: Layer = Layer(Layer::FLOAT_CONTENT.0 + 2);
/// Its text, over its panel.
const TEXT: Layer = Layer(Layer::FLOAT_CONTENT.0 + 3);

/// The rows around the columns: padding, the title, a blank, and the row of its keys.
const CHROME: usize = 4;
/// The columns between its edge and its text, a side.
const PADDING: usize = 3;
/// The columns and rows its anchor keeps around it, a side.
const MARGIN: (usize, usize) = (2, 1);
/// The fewest columns and rows of entries it shows with.
const LEAST: (usize, usize) = (20, 3);
/// The rows a completion's float takes with its list full: the answer's, the candidates',
/// the keys' and the room around them (ADR 0076, ADR 0299). The list's top is where that one's is, so every list opens in one place.
const COMPLETION_ROWS: usize = complete::ROWS + 1 + oso_core::frame::ROOM_ROWS;

/// Between a key's cap and what it does, and between the keys typed and the title.
const GAP: usize = 2;
/// Spaces that pad a key to its column.
const SPACES: &str = "                                                                ";
/// Under a group's title.
const RULE: &str = "╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌";
/// After what leads to more keys.
const MORE: &str = " ›";
/// What marks a name cut short.
const CUT: &str = "…";

/// Words on the list, and where they go.
struct Words<'a> {
    cells: CellRect,
    rows: PaneRows<'a>,
    spans: Vec<Vec<Span<'a>>>,
}

/// The key list to draw: where it goes, and its columns on the page shown.
pub(super) struct KeyList<'a> {
    shown: &'a KeyListShown,
    /// The cells its anchor keeps it and its shadow in.
    anchor: CellRect,
    /// The cells its panel covers.
    outer: CellRect,
    /// The columns of the page shown, and where each is.
    columns: Vec<(CellRect, Column)>,
    /// What its last row says after `C-h`, where it has more pages.
    paging: Option<String>,
    /// The caps behind its keys.
    caps: Vec<(CellRect, Face)>,
    /// The cells of its own keys, on its last row.
    edge: CellRect,
}

/// The key list's words, which its panes' lines borrow.
pub(super) struct KeyListWords<'a>(Vec<Words<'a>>);

/// The lines of each of the key list's panes but its panel.
pub(super) type KeyListLines<'a> = Vec<Vec<&'a [Span<'a>]>>;

impl<'a> KeyList<'a> {
    /// The list `shown` to draw, if one is and neither a prompt nor a menu, `menu_shown`, shows, the keys
    /// in progress are not withheld around a secret (ADR 0044), and its anchor has room.
    pub(super) fn of(
        editor: &Editor,
        shown: Option<&'a KeyListShown>,
        menu_shown: bool,
    ) -> Option<Self> {
        let hidden = menu_shown || editor.prompt().is_some() || editor.keys_withheld();
        let shown = shown.filter(|_| !hidden)?;
        Self::placed(editor.float_anchor(FloatFamily::Completion), shown)
    }

    /// The list `shown` in `anchor`, if it has entries and the anchor has room.
    fn placed(anchor: CellRect, shown: &'a KeyListShown) -> Option<Self> {
        let entries = shown.entries();
        let room = (
            (anchor.columns).checked_sub(2 * (MARGIN.0 + PADDING))?,
            (anchor.rows).checked_sub(2 * MARGIN.1 + CHROME)?,
        );
        if entries.is_empty() || room.0 < LEAST.0 || room.1 < LEAST.1 {
            return None;
        }
        let mut laid = Columns::of(entries, room);
        let at = shown.page(laid.pages.len());
        let paging = (laid.pages.len() > 1)
            .then(|| format!(" next page, {} of {}  ", at + 1, laid.pages.len()));
        let hint_cells: usize = hint(paging.as_deref())
            .iter()
            .map(|s| cells_of(s.text))
            .sum();
        let title_cells = cells_of(shown.keys()) + GAP + cells_of(shown.title());
        let columns = laid.cells.max(title_cells).max(hint_cells).min(room.0);
        let rows = laid.rows + CHROME;
        let full = COMPLETION_ROWS.min(anchor.rows);
        // Higher than a completion's only where it would go past the anchor.
        let top =
            (anchor.row + (anchor.rows - full) / 2).min(anchor.row + anchor.rows - MARGIN.1 - rows);
        let outer = CellRect {
            row: top,
            column: anchor.column + (anchor.columns - columns - 2 * PADDING) / 2,
            rows,
            columns: columns + 2 * PADDING,
        };
        let mut left = outer.column + PADDING;
        let keys = CellRect {
            row: top + 1,
            column: left,
            rows: 1,
            columns: cells_of(shown.keys()).min(columns),
        };
        let mut caps = vec![(keys, Face::MenuKey)];
        let mut placed = Vec::new();
        for column in laid.pages.swap_remove(at) {
            let cells = CellRect {
                row: top + CHROME - 1,
                column: left,
                rows: column.items.len(),
                columns: column.cells,
            };
            left += column.cells + COLUMN_GAP;
            key_caps(&column, cells, entries, &mut caps);
            placed.push((cells, column));
        }
        let edge = CellRect {
            row: top + rows - 1,
            column: outer.column + PADDING,
            rows: 1,
            columns: hint_cells.min(columns),
        };
        Some(Self {
            shown,
            anchor,
            outer,
            columns: placed,
            paging,
            caps,
            edge,
        })
    }

    /// Its words.
    pub(super) fn words(&'a self) -> KeyListWords<'a> {
        let title = CellRect {
            row: self.outer.row + 1,
            column: self.outer.column + PADDING,
            rows: 1,
            columns: self.outer.columns - 2 * PADDING,
        };
        let spans = vec![
            span(self.shown.keys(), Face::MenuKey),
            span(&SPACES[..GAP], Face::Text),
            span(self.shown.title(), Face::MenuTitle),
        ];
        let mut words = vec![Words {
            cells: title,
            rows: PaneRows::Grid,
            spans: vec![spans],
        }];
        let entries = self.shown.entries();
        words.extend(self.columns.iter().map(|(cells, column)| {
            Words {
                cells: *cells,
                rows: PaneRows::Grid,
                spans: (column.items.iter())
                    .map(|item| item_spans(*item, column, entries))
                    .collect(),
            }
        }));
        words.push(Words {
            cells: self.edge,
            rows: PaneRows::InFloat(InFloat::ViewKeys),
            spans: vec![hint(self.paging.as_deref())],
        });
        KeyListWords(words)
    }

    /// Its panes into `list`: its panel, cut to its anchor, and its words over it.
    fn panes(
        &'a self,
        words: &KeyListWords<'a>,
        lines: &'a KeyListLines<'a>,
        list: &mut Vec<Pane<'a>>,
    ) {
        let panel = Panel {
            cells: self.outer,
            field: None,
            field_room: CellRect {
                rows: 0,
                columns: 0,
                ..self.outer
            },
            keys: &self.caps,
            selected: None,
            marked: None,
            fill: FloatFill::Surface,
            edge: Face::FloatEdge,
            chips: &[],
            inside: oso_render::Inside {
                first: Some(self.outer.row + 1),
                keys: Some((self.edge.row, InFloat::ViewKeys)),
                ..oso_render::Inside::NONE
            },
        };
        list.push(Pane {
            panel: Some(panel),
            ..pane((0, PANEL), self.anchor, PaneRows::Grid, &[])
        });
        for ((id, words), lines) in (1..).zip(&words.0).zip(lines) {
            list.push(pane((id, TEXT), words.cells, words.rows, lines));
        }
    }
}

impl<'a> KeyListWords<'a> {
    /// Each pane's lines.
    pub(super) fn lines(&'a self) -> KeyListLines<'a> {
        (self.0.iter())
            .map(|words| words.spans.iter().map(Vec::as_slice).collect())
            .collect()
    }
}

/// The panes of the list `keys` into `list`, if it shows, with its `words` and their `lines`, on
/// the grid of a completion's float.
pub(super) fn panes<'a>(
    editor: &Editor,
    (keys, words, lines): (
        &'a Option<KeyList<'a>>,
        &Option<KeyListWords<'a>>,
        &'a Option<KeyListLines<'a>>,
    ),
    list: &mut Vec<Pane<'a>>,
) {
    if let (Some(keys), Some(words), Some(lines)) = (keys, words, lines) {
        let origin = editor.float_origin(FloatFamily::Completion);
        super::on_grid(list, origin, |list| keys.panes(words, lines, list));
    }
}

/// A pane of `lines` in `region`, the list's `id`th, with no panel.
fn pane<'a>(
    (id, layer): (u32, Layer),
    region: CellRect,
    rows: PaneRows<'a>,
    lines: &'a [&'a [Span<'a>]],
) -> Pane<'a> {
    Pane {
        id: PaneId(KEY_LIST_PANES + id),
        region,
        layer,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows,
        content: PaneContent::Lines(lines),
        dim: 0.0,
    }
}

fn span(text: &str, face: Face) -> Span<'_> {
    Span { text, face }
}

/// What its last row says: `C-h` and `paging`, where there are more pages, and `C-g`.
fn hint(paging: Option<&str>) -> Vec<Span<'_>> {
    let mut spans = Vec::with_capacity(4);
    if let Some(paging) = paging {
        spans.extend([span("C-h", Face::Key), span(paging, Face::Prompt)]);
    }
    spans.extend([span("C-g", Face::Key), span(" leave", Face::Prompt)]);
    spans
}

/// The caps of the keys of `column`, which is at `cells`, into `caps`.
fn key_caps(
    column: &Column,
    cells: CellRect,
    entries: &[KeyListEntry],
    caps: &mut Vec<(CellRect, Face)>,
) {
    let end = cells.column + cells.columns;
    for (row, item) in (cells.row..).zip(&column.items) {
        let Item::Entry(index) = item else { continue };
        let mut at = cells.column;
        for key in &entries[*index].keys {
            if at >= end {
                break;
            }
            let columns = cells_of(key);
            let cap = CellRect {
                row,
                column: at,
                rows: 1,
                columns: columns.min(end - at),
            };
            caps.push((cap, Face::MenuKey));
            at += columns + 1;
        }
    }
}

/// The spans of `item`, a row of `column`.
fn item_spans<'a>(item: Item, column: &Column, entries: &'a [KeyListEntry]) -> Vec<Span<'a>> {
    let index = match item {
        Item::Blank => return Vec::new(),
        Item::Title(title) => return vec![span(title, Face::MenuTitle)],
        Item::Rule => return vec![span(cut_to(RULE, column.cells), Face::MenuNote)],
        Item::Entry(index) => index,
    };
    let entry = &entries[index];
    let mut spans = Vec::with_capacity(2 * entry.keys.len() + 3);
    for (n, key) in entry.keys.iter().enumerate() {
        if n > 0 {
            spans.push(span(" ", Face::Text));
        }
        spans.push(span(key, Face::MenuKey));
    }
    let pad = column.key_cells + GAP - columns::keys_cells(entry);
    spans.push(span(&SPACES[..pad.min(SPACES.len())], Face::Text));
    let (face, after) = if entry.more {
        (Face::KeyListPrefix, MORE)
    } else {
        (Face::Text, "")
    };
    let room = (column.cells).saturating_sub(column.key_cells + GAP + cells_of(after));
    if cells_of(&entry.name) <= room {
        spans.push(span(&entry.name, face));
    } else {
        spans.push(span(cut_to(&entry.name, room.saturating_sub(1)), face));
        spans.push(span(CUT, face));
    }
    spans.push(span(after, face));
    spans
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

#[cfg(test)]
mod tests;
