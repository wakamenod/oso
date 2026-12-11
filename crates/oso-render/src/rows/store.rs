//! Rows shaped before, kept by what the shaper and the placer were given, behind the panes'
//! caches by line and column (ADR 0274).
//!
//! Must not depend on: the GPU, `text` or a buffer: a row here is its shaping input and its
//! glyphs, and nothing says where it came from.
//!
//! - A buffer's view row goes in when its pane's cache lets it go: evicted past the rows kept
//!   near the view, its window showing another buffer or something else, or its pane gone. A
//!   buffer that may hold secrets puts nothing in and takes nothing out.
//! - A row about to be shaped is looked for first, by a hash of its input, and found only if
//!   all of its input is the same: the hash only picks the candidates, so no collision can show
//!   another row's glyphs. A row found leaves the store for its pane's cache.
//! - The store keeps at most [`STORE_BYTES`], and lets go of the rows put in longest ago
//!   first. A row found leaves, so the oldest put in is the one least recently used.
//! - A change of font, of scale or of text system empties it, as it does the panes' caches.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};

use oso_platform::text::FontStyle;

use super::ShapedRow;
use crate::grid::{Grapheme, PlacedGlyph};
use crate::sprite::Sprite;

/// The most the store keeps, by [`ShapedRow::bytes`]: about 4,000 rows of 60 ideographs, or
/// 2,500 of 100 Latin letters, which is a hundred screens or more.
pub(crate) const STORE_BYTES: usize = 16 * 1024 * 1024;

/// Shaped rows, by a hash of their input. No `Debug`: it holds buffer text (ADR 0028).
pub(crate) struct Store {
    budget: usize,
    /// The rows of each hash, each with the serial number it was put in with.
    rows: HashMap<u64, Vec<(u64, ShapedRow)>>,
    /// Each row's hash and serial, the oldest first. A row taken out leaves its pair here, to be
    /// skipped when it comes to the front; [`Store::compact`] drops those pairs.
    order: VecDeque<(u64, u64)>,
    /// How many rows it holds, and their bytes.
    count: usize,
    bytes: usize,
    serial: u64,
}

impl Default for Store {
    fn default() -> Self {
        Self::with_budget(STORE_BYTES)
    }
}

impl Store {
    /// A store that keeps at most `budget` bytes of rows.
    pub(crate) fn with_budget(budget: usize) -> Self {
        Self {
            budget,
            rows: HashMap::new(),
            order: VecDeque::new(),
            count: 0,
            bytes: 0,
            serial: 0,
        }
    }

    /// Lets go of every row, for when the font changes.
    pub(crate) fn clear(&mut self) {
        self.rows.clear();
        self.order.clear();
        self.count = 0;
        self.bytes = 0;
    }

    /// Keeps `row`, letting go of the oldest rows past the budget. A row larger than the whole
    /// budget, or of the same input as one kept, is dropped.
    pub(crate) fn put(&mut self, mut row: ShapedRow) {
        // Read again whenever a row is used, so not worth keeping.
        row.boxes = Vec::new();
        row.clusters = Vec::new();
        let bytes = row.bytes();
        if bytes > self.budget {
            return;
        }
        let hash = hash(row.input());
        let same = self.rows.get(&hash).is_some_and(|kept| {
            let input = row.input();
            kept.iter().any(|(_, kept)| kept.input() == input)
        });
        if same {
            return;
        }
        self.serial += 1;
        self.rows.entry(hash).or_default().push((self.serial, row));
        self.order.push_back((hash, self.serial));
        self.count += 1;
        self.bytes += bytes;
        while self.bytes > self.budget {
            let Some((hash, serial)) = self.order.pop_front() else {
                break;
            };
            self.remove(hash, |(kept, _)| *kept == serial);
        }
        self.compact();
    }

    /// Takes out the row shaped from `input`, if the store has it.
    pub(crate) fn take(&mut self, input: Input<'_>) -> Option<ShapedRow> {
        if self.count == 0 {
            return None;
        }
        self.remove(hash(input), |(_, row)| row.input() == input)
    }

    /// How many rows it holds, and their bytes, for tests.
    #[cfg(test)]
    pub(crate) fn held(&self) -> (usize, usize) {
        (self.count, self.bytes)
    }

    /// Takes out the row of hash `hash` that `which` picks, if there is one.
    fn remove(
        &mut self,
        hash: u64,
        which: impl Fn(&(u64, ShapedRow)) -> bool,
    ) -> Option<ShapedRow> {
        let rows = self.rows.get_mut(&hash)?;
        let at = rows.iter().position(which)?;
        let (_, row) = rows.swap_remove(at);
        if rows.is_empty() {
            self.rows.remove(&hash);
        }
        self.count -= 1;
        self.bytes -= row.bytes();
        Some(row)
    }

    /// Drops the pairs of rows taken out from `order` once they are most of it, keeping its
    /// order: so it stays within twice the rows held, whatever is taken out.
    fn compact(&mut self) {
        if self.order.len() <= 2 * self.count + 64 {
            return;
        }
        let rows = &self.rows;
        self.order.retain(|(hash, serial)| {
            rows.get(hash)
                .is_some_and(|kept| kept.iter().any(|(kept, _)| kept == serial))
        });
    }
}

/// The hash `input` is kept by: of its text, its pieces and its scale, which tell most rows
/// apart. The rest of the input is compared when a row is looked for.
fn hash(input: Input<'_>) -> u64 {
    let mut hasher = DefaultHasher::new();
    input.text.hash(&mut hasher);
    input.breaks.hash(&mut hasher);
    input.scaled.hash(&mut hasher);
    hasher.finish()
}

/// What the shaper and the placer are given for a row. A row's glyphs depend on nothing else
/// but the font, so two rows of the same input have the same glyphs, and comparing all of it
/// leaves no false match that could show stale text.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Input<'a> {
    pub(super) text: &'a str,
    pub(super) graphemes: &'a [Grapheme],
    pub(super) breaks: &'a [u32],
    pub(super) styles: &'a [(u32, FontStyle)],
    pub(super) sprites: &'a [(usize, Sprite)],
    pub(super) scaled: bool,
}

impl ShapedRow {
    /// What it was shaped and placed from.
    pub(super) fn input(&self) -> Input<'_> {
        Input {
            text: &self.text,
            graphemes: &self.graphemes,
            breaks: &self.breaks,
            styles: self.styles(),
            sprites: &self.sprites,
            scaled: self.scaled,
        }
    }

    /// About the memory it holds, for the [`Store`]'s budget.
    fn bytes(&self) -> usize {
        use std::mem::size_of;
        let looks = self.looks.as_ref().map_or(0, |looks| looks.bytes());
        size_of::<Self>()
            + self.text.capacity()
            + self.graphemes.capacity() * size_of::<Grapheme>()
            + self.breaks.capacity() * size_of::<u32>()
            + self.glyphs.capacity() * size_of::<PlacedGlyph>()
            + self.boxes.capacity() * size_of::<(usize, usize)>()
            + self.clusters.capacity() * size_of::<(usize, usize)>()
            + self.sprites.capacity() * size_of::<(usize, Sprite)>()
            + looks
    }
}
