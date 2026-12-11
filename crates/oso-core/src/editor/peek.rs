//! A peek (ADR 0263): a buffer that no window need show, laid out as a window of a size the
//! caller gives would show it from a line, for a picture an agent asks for. It is a `Window`
//! the tree does not hold, as `C-x b`'s stand-in is (`behind.rs`, ADR 0232), under an id no
//! tiled window takes, with its own wrap at its width, built provisionally as the stand-in's.
//! The editor stores nothing: the value lives for one call, and the window-taking forms of the
//! screen, gutter, diagnostics' and Org blocks' cells draw it.
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.
//!
//! - A peek has no cursor, region, current line or matches of its own to draw (ADR 0263): its
//!   gutter marks no row as the cursor's, and nothing here gives a region or a band.
//! - Its cursor is at its top, where the agent asked, never the person's.

use super::Editor;
use super::behind::wrap_as;
use crate::buffer::BufferId;
use crate::display_map::wrap_map::COMMAND_BUDGET;
use crate::display_map::{DisplayPoint, DisplaySnapshot};
use crate::frame::{CellRect, WindowRegions};
use crate::selection::SelectionSet;
use crate::sum_tree::Bias;
use crate::window::{Scroll, Window, WindowId};

/// The id a peek's window takes: windows are numbered up from 0, so none ever takes it.
const PEEK_WINDOW: WindowId = WindowId::new(u64::MAX);

/// A buffer laid out as a window of a given size would show it from a line (ADR 0263), for one
/// call: drawn through [`Editor::window_screen_into`], [`Editor::window_gutter_into`],
/// [`Editor::window_diagnostic_cells`] and [`Editor::window_org_block_cells`].
#[derive(Debug)]
pub struct Peek {
    window: Window,
    regions: WindowRegions,
    line: usize,
}

impl Peek {
    /// The window it is, which no tiled window's id names.
    pub fn window(&self) -> &Window {
        &self.window
    }

    /// Its regions, at the frame's origin: its gutter, then its text area of the columns and
    /// rows asked for, and no modeline or divider. Their area is the picture's size.
    pub fn regions(&self) -> WindowRegions {
        self.regions
    }

    /// The buffer it shows.
    pub fn buffer(&self) -> BufferId {
        self.window.buffer()
    }

    /// The buffer line at its top, 1-based: the one asked for, or the last line if that was
    /// past it.
    pub fn line(&self) -> usize {
        self.line
    }
}

/// Whether `window` is a peek's, which marks no row in its gutter as the cursor's.
pub(super) fn is_peek(window: &Window) -> bool {
    window.id() == PEEK_WINDOW
}

impl Editor {
    /// `buffer` laid out as a window whose text area is `columns` by `rows` cells would show it
    /// scrolled to buffer line `line` (1-based; 0 is taken as 1, and a line past the end as the
    /// last), wrapped at `columns` while the buffer wraps (ADR 0263). Its gutter, as wide as a
    /// window showing the buffer takes, is at the text area's left, outside those columns. A
    /// line a fold hides puts the fold's line at the top, as a window shows it. At least one
    /// row and column. None for a buffer oso does not hold, or one that may hold secrets or is
    /// not judged yet, which no peek draws.
    pub fn peek(&self, buffer: BufferId, columns: usize, rows: usize, line: usize) -> Option<Peek> {
        let shown = self
            .buffer(buffer)
            .filter(|shown| !shown.verdict().is_withheld())?;
        let (columns, rows) = (columns.max(1), rows.max(1));
        let mut window = Window::new(PEEK_WINDOW, buffer);
        let regions = peek_regions(columns, rows, self.gutter_columns(&window));
        window.set_size(regions.text.view_size());
        wrap_as(&mut window, shown, &self.frame);
        let display = shown.display();
        let text = shown.text();
        let line = line
            .saturating_sub(1)
            .min(text.line_count().saturating_sub(1));
        // The start of the display line that holds the buffer line: the fold's when it hides
        // the line (ADR 0229), never a block's row (ADR 0250).
        let row = display.offset_to_display_point(text.line_start(line)).row;
        let start = display.display_point_to_offset(DisplayPoint::new(row, 0), Bias::Left);
        let scroll = Scroll { start, left: 0 };
        window.restore_positions(SelectionSet::new(start), scroll, &display);
        realize_in_view(&mut window, &display, start);
        Some(Peek {
            window,
            regions,
            line: line + 1,
        })
    }
}

/// Wraps at once `window`'s rows from `start`, its top, to its last row in view, spending a
/// command's budget a pass as many times as they need: no job reports to a peek, so rows left
/// provisional would be drawn one a line. Rows wrap from an anchor a bounded way before the top
/// and stop past the last row in view, so this reads about the bytes in view, whatever the
/// buffer; the passes stop at [`IN_VIEW_BYTES`] a cell of the view and [`ANCHOR_BYTES`] more.
fn realize_in_view(window: &mut Window, display: &DisplaySnapshot, start: usize) {
    let size = window.size();
    let cells = size.rows.saturating_mul(size.columns);
    let bytes = (cells.saturating_mul(IN_VIEW_BYTES)).saturating_add(ANCHOR_BYTES);
    let passes = bytes / COMMAND_BUDGET + 2;
    for _ in 0..passes {
        let Some(wrap) = window.wrap_map_mut() else {
            return;
        };
        wrap.refill();
        if !window.realize(display, start, size.rows) {
            return;
        }
    }
}

/// The bytes a cell in view is taken to hold at most, for [`realize_in_view`]'s bound: a CJK
/// character's three in two cells, an accent or two on a letter. Text that holds more keeps the
/// rows past the bound provisional, drawn one a line.
const IN_VIEW_BYTES: usize = 8;

/// The bytes before the top a long line's rows may wrap from, for [`realize_in_view`]'s bound:
/// the wrap's furthest anchor (64 KiB).
const ANCHOR_BYTES: usize = 64 * 1024;

/// A peek's regions at the frame's origin: `gutter` columns of gutter, then a text area of
/// `columns` by `rows` (ADR 0097, ADR 0263).
fn peek_regions(columns: usize, rows: usize, gutter: usize) -> WindowRegions {
    let area = CellRect {
        row: 0,
        column: 0,
        rows,
        columns: gutter.saturating_add(columns),
    };
    WindowRegions {
        gutter: CellRect {
            columns: gutter,
            ..area
        },
        text: CellRect {
            column: gutter,
            columns,
            ..area
        },
        modeline: CellRect {
            row: rows,
            rows: 0,
            ..area
        },
        divider: None,
    }
}

#[cfg(test)]
mod tests;
