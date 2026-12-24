//! The band behind an Org buffer's src, example and export blocks (ADR 0228, step 13), as Org's
//! `org-block` and its begin and end lines' faces with `:extend t` draw it, and behind a
//! Markdown buffer's fenced code (ADR 0351): on every row of the block's lines, from its first line to its last, from past the line's prefix to the window's
//! edge.
//!
//! Must not depend on: `command`, `keymap` or the host.
//!
//! - Org's blocks are those it fontifies, from the line prefixes' index of block lines: none
//!   while it holds none, as in a buffer past the Org outline's limit. A heading that ends a
//!   block keeps its own look.
//! - Markdown's are those the heading index reads, both fences' lines among them. A block that
//!   never closes has no band, so that typing a fence does not flash the rest of the file.
//! - A frame reads the blocks that meet the rows in view: O(log n) plus their sections' block
//!   lines, or the fences and level-1 headings in view, and a step a row.

use super::Editor;
use crate::buffer::Mode;
use crate::frame::{CellRect, WindowRegions};
use crate::window::{Screen, Window, WindowId};

impl Editor {
    /// The cells of the band behind the blocks of code the tiled window `id` shows, as `screen`
    /// shows it ([`Editor::screen_of`]), into `out`, which is emptied first: one a row, from
    /// past its prefix to the text area's edge. None in a window on a mode other than Org or Markdown.
    pub fn block_band_cells(&self, id: WindowId, screen: &Screen, out: &mut Vec<CellRect>) {
        match self.window_in_tree(id) {
            Some((window, _, regions)) => {
                self.window_block_band_cells((window, regions), screen, out);
            }
            None => out.clear(),
        }
    }

    /// As [`Editor::block_band_cells`], for `window` in `regions`, a tiled window or a peek
    /// (ADR 0263), as `screen` shows it ([`Editor::window_screen_into`]).
    pub fn window_block_band_cells(
        &self,
        (window, regions): (&Window, WindowRegions),
        screen: &Screen,
        out: &mut Vec<CellRect>,
    ) {
        out.clear();
        let Some(buffer) = self.buffer(window.buffer()) else {
            return;
        };
        if !matches!(buffer.mode(), Mode::Org | Mode::Markdown) {
            return;
        }
        let text = regions.text;
        let rows = screen.in_view(text.rows);
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            return;
        };
        let blocks = (buffer.display()).code_blocks(first.start..last.end.max(first.start + 1));
        let mut blocks = blocks.iter().peekable();
        for (index, row) in rows.iter().enumerate() {
            // A row of a block below a line (ADR 0250), not a block of code, holds no text.
            if row.block.is_some() {
                continue;
            }
            while blocks.next_if(|block| block.end <= row.start).is_some() {}
            if blocks.peek().is_some_and(|block| block.start <= row.start) {
                // Where the row's text starts: past a first row's prefix, a row's rest prefix.
                let lead = (screen.lead(row) + row.column.saturating_sub(screen.origin(row)))
                    .min(text.columns);
                out.push(CellRect {
                    row: text.row + index,
                    column: text.column + lead,
                    rows: 1,
                    columns: text.columns.saturating_sub(lead),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests;
