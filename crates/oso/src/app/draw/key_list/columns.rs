//! How the key list's entries go into columns and pages (ADR 0117): each group under its title,
//! one group after another down a column, the lowest rows that fit the width on one page. A
//! group that does not fit a column goes on in the next under its title again.
//!
//! Must not depend on: the editor, the renderer, key presses or commands; these count cells.

use super::{GAP, MORE, cells_of};
use crate::bindings::key_names::OTHER;
use crate::dispatch::KeyListEntry;

/// Between two columns.
pub(super) const COLUMN_GAP: usize = 4;
/// With as many entries or fewer, the groups have no titles.
const FLAT: usize = 8;
/// The rows of a list of one group before it takes a second column.
const FLAT_ROWS: usize = 10;
/// A group's title and the rule under it.
const HEAD: usize = 2;

/// A row of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    /// A group's title.
    Title(&'static str),
    /// The rule under a title.
    Rule,
    /// The row between two groups.
    Blank,
    /// An entry, by its index.
    Entry(usize),
}

/// A column, and the cells its keys and it take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Column {
    pub(super) items: Vec<Item>,
    pub(super) key_cells: usize,
    pub(super) cells: usize,
}

/// The columns of each page, and the cells and rows of the largest.
#[derive(Debug)]
pub(super) struct Columns {
    pub(super) pages: Vec<Vec<Column>>,
    pub(super) cells: usize,
    pub(super) rows: usize,
}

/// A group's title, if the list shows titles, and its entries' indexes.
type Block = (Option<&'static str>, Vec<usize>);

impl Columns {
    /// `entries` in `room`, its columns and rows: in the fewest rows that take one page, or on
    /// as many pages as it needs with every row used.
    pub(super) fn of(entries: &[KeyListEntry], (cells, rows): (usize, usize)) -> Self {
        let blocks = blocks(entries);
        let least = match &blocks[..] {
            [(None, only)] => only.len().min(FLAT_ROWS),
            _ => (blocks.iter().map(|(_, group)| HEAD + group.len()))
                .max()
                .unwrap_or(0),
        };
        let laid = |rows| pages(flow(&blocks, rows), entries, cells);
        let pages = (least.min(rows)..rows)
            .map(laid)
            .find(|pages| pages.len() == 1)
            .unwrap_or_else(|| laid(rows));
        let page_cells = |page: &Vec<Column>| {
            let columns: usize = page.iter().map(|column| column.cells).sum();
            columns + COLUMN_GAP * (page.len().saturating_sub(1))
        };
        Self {
            cells: pages.iter().map(page_cells).max().unwrap_or(0),
            rows: (pages.iter().flatten())
                .map(|column| column.items.len())
                .max()
                .unwrap_or(0),
            pages,
        }
    }
}

/// The groups of `entries`, which are side by side. A group of one goes with the others, the
/// last group; a list of few entries, or of one group, has no titles.
fn blocks(entries: &[KeyListEntry]) -> Vec<Block> {
    let mut groups: Vec<Block> = Vec::new();
    let mut others = Vec::new();
    let mut start = 0;
    for group in entries.chunk_by(|a, b| a.group == b.group) {
        let indexes = start..start + group.len();
        start = indexes.end;
        if group.len() == 1 || group[0].group == OTHER {
            others.extend(indexes);
        } else {
            groups.push((Some(group[0].group), indexes.collect()));
        }
    }
    if entries.len() <= FLAT || groups.is_empty() || (groups.len() == 1 && others.is_empty()) {
        return vec![(None, (0..entries.len()).collect())];
    }
    if !others.is_empty() {
        groups.push((Some(OTHER), others));
    }
    groups
}

/// `blocks` down columns of `rows`: a group starts in the column the one before ends in only
/// where all of it fits.
fn flow(blocks: &[Block], rows: usize) -> Vec<Vec<Item>> {
    let mut columns = Vec::new();
    let mut column: Vec<Item> = Vec::new();
    for (title, group) in blocks {
        let head: &[Item] = &title.map_or(vec![], |title| vec![Item::Title(title), Item::Rule]);
        if !column.is_empty() {
            if column.len() + 1 + head.len() + group.len() <= rows {
                column.push(Item::Blank);
            } else {
                columns.push(std::mem::take(&mut column));
            }
        }
        column.extend(head);
        for &index in group {
            if column.len() >= rows {
                columns.push(std::mem::take(&mut column));
                column.extend(head);
            }
            column.push(Item::Entry(index));
        }
    }
    columns.push(column);
    columns
}

/// `columns` on pages of at most `room` cells; a column wider than that is cut to it.
fn pages(columns: Vec<Vec<Item>>, entries: &[KeyListEntry], room: usize) -> Vec<Vec<Column>> {
    let mut pages: Vec<Vec<Column>> = Vec::new();
    let mut page: Vec<Column> = Vec::new();
    let mut used = 0;
    for items in columns {
        let column = Column::of(items, entries, room);
        if !page.is_empty() && used + COLUMN_GAP + column.cells > room {
            pages.push(std::mem::take(&mut page));
            used = 0;
        }
        used += column.cells + if page.is_empty() { 0 } else { COLUMN_GAP };
        page.push(column);
    }
    pages.push(page);
    pages
}

impl Column {
    /// The column of `items`, no wider than `room`.
    fn of(items: Vec<Item>, entries: &[KeyListEntry], room: usize) -> Self {
        let (mut keys, mut names, mut titles) = (0, 0, 0);
        for item in &items {
            match item {
                Item::Title(title) => titles = titles.max(cells_of(title)),
                Item::Entry(index) => {
                    let entry = &entries[*index];
                    let more = if entry.more { cells_of(MORE) } else { 0 };
                    keys = keys.max(keys_cells(entry));
                    names = names.max(cells_of(&entry.name) + more);
                }
                Item::Rule | Item::Blank => {}
            }
        }
        Self {
            items,
            key_cells: keys,
            cells: (keys + GAP + names).max(titles).min(room),
        }
    }
}

/// The cells the keys of `entry` take, a space between two.
pub(super) fn keys_cells(entry: &KeyListEntry) -> usize {
    let keys: usize = entry.keys.iter().map(|key| cells_of(key)).sum();
    keys + entry.keys.len().saturating_sub(1)
}
