//! Which rows a screen shows (ADR 0246): a window's size of them from its top, or, where its
//! rows have blocks or scaled lines among them, those any pixel of which is in the window's pixels, from a
//! `vscroll` into its top row's tall unit, the first perhaps in part above the window's top.
//!
//! Must not depend on: `editor`, `command` or anything that draws.
//!
//! A buffer with neither costs the one test that it has none: the screen holds the window's
//! rows from its top, as before.

use super::{Screen, ScreenSource, fill};
use crate::display_map::wrap_map::RowHeights;
use crate::display_map::{DisplaySnapshot, Preedit};
use crate::motion;
use crate::window::{PxRows, Rows, Scroll, TopPx, ViewSize, ViewTop};

/// The rows a screen with tall rows among them shows past its top's: how many are above the first
/// that shows, which that is, and how many show, as its rows count them; and the pixels from
/// its top row's top to the window's top, and to its bottom.
struct Shown {
    above: usize,
    first: usize,
    count: usize,
    offset: usize,
    bottom: usize,
}

/// Which rows `source` shows, if its rows have blocks or scaled lines among them.
fn shown(source: &ScreenSource<'_>) -> Option<Shown> {
    if !source.rows.has_tall_rows() {
        return None;
    }
    let px = PxRows::new(source.rows, source.heights, source.size.rows).seen(source.seen);
    let row = source.rows.row_of(source.scroll.start);
    let at = TopPx {
        row,
        vscroll: source.vscroll,
    };
    let (first, _, count) = px.shown(at);
    let offset = px.px(at) - px.top(row);
    Some(Shown {
        above: first - row,
        first,
        count,
        offset,
        bottom: offset + px.window(),
    })
}

impl Screen {
    /// Fills it with the rows `source` shows over `display`, with `preedit` spliced in at its
    /// cursor if there is one, and places them.
    pub(crate) fn fill(
        &mut self,
        source: ScreenSource<'_>,
        display: &DisplaySnapshot,
        preedit: Option<&Preedit>,
    ) {
        self.heights = source.heights;
        self.vscroll = 0;
        let shown = shown(&source);
        self.budget = shown.as_ref().map(|shown| shown.bottom);
        match shown {
            None => fill(source, display, preedit, (source.size.rows, self)),
            Some(shown) => {
                // From the top row's top to the window's bottom, by pixels, so that a preedit's
                // rows count too.
                let wanted = shown.above.saturating_add(shown.count);
                fill(source, display, preedit, (wanted, self));
                self.drop_above(shown.offset);
                self.top = shown.first;
            }
        }
        self.place();
    }

    /// Drops the rows wholly above the window's top, `offset` pixels below its first row's top,
    /// a tall unit's (at most a block's and its line's last rows), and keeps how many pixels
    /// of the first left are above it.
    fn drop_above(&mut self, offset: usize) {
        let mut top = 0;
        let mut above = 0;
        for row in &self.rows {
            let bottom = top + self.row_px(row);
            if bottom > offset {
                break;
            }
            (top, above) = (bottom, above + 1);
        }
        self.rows.drain(..above);
        self.vscroll = u32::try_from(offset - top).unwrap_or(u32::MAX);
    }

    /// Its rows in a text area `rows` cells tall: where it has tall rows among them, all of
    /// them, as it holds those any pixel of which shows, perhaps more than the area's cells or
    /// fewer (ADR 0246); else at most `rows`, as before. What reads a screen by the area's rows
    /// takes them from here.
    pub fn in_view(&self, rows: usize) -> &[super::ScreenRow] {
        match self.budget {
            Some(_) => &self.rows,
            None => &self.rows[..self.rows.len().min(rows)],
        }
    }

    /// The pixels of its first row above the window's top: some, where a `vscroll` starts the
    /// window inside a row (ADR 0246). Each row's [`top`](super::ScreenRow::top) is from that
    /// row's top, so a row is drawn this much higher.
    pub fn vscroll(&self) -> u32 {
        self.vscroll
    }

    /// Fills it with the logical lines of `display` from `top`, unwrapped, as a view of `size`
    /// shows them, for a view no window holds, such as a sample of a theme: each row
    /// `cell_height` physical pixels tall.
    pub fn show_lines(
        &mut self,
        display: &DisplaySnapshot,
        top: ViewTop,
        size: ViewSize,
        cell_height: u32,
    ) {
        let start = motion::line_start(display, top.row.min(display.row_count() - 1));
        let view = ScreenSource {
            rows: Rows::new(display, None),
            scroll: Scroll {
                start,
                left: top.left,
            },
            size,
            seen: usize::MAX,
            cursor: start,
            heights: RowHeights::new(cell_height),
            vscroll: 0,
        };
        self.fill(view, display, None);
    }
}
