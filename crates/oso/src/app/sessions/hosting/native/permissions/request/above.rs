//! The blank room above a request that waits, in a conversation shorter than its window: it puts the
//! request at the composer, right above its keys' row (ADR 0353, "Its place").
//!
//! Must not depend on: key presses, what was read, or how a frame is drawn.
//!
//! - It is a block (ADR 0250) of its own [`KEY`], below the blank line that parts the request from
//!   what is above. It has no text and no bytes, so that nothing of it is read, counted or copied.
//! - A line holds one block. That blank line is the request's own, the first of its title's part of the
//!   transcript's tail: the blocks of the session's rows, as a picture's, end before it, so that the
//!   two never want one line.
//! - It is as tall as what is left of the rows the person sees once the whole transcript is in them, to
//!   the pixel, as a picture above may be of any height; there is none where nothing is left.
//! - It fits the window that carries the keys' row. Another window on the session has the same room, as
//!   a block is its buffer's.
//! - It stays as the title's text is replaced, whose first line break does not change. It is fitted
//!   after each event, before what is in view is looked at, and before each frame.

use oso_core::display_map::Block;
use oso_core::display_map::wrap_map::WrapSnapshot;
use oso_core::editor::Editor;
use oso_core::selection::MarkActive;
use oso_core::window::{DockSlot, Scroll, Window, WindowId};

use super::head::{put, to_end};
use super::read::uncovered;
use crate::app::App;
use crate::app::draw::hidden_draft;
use crate::app::sessions::hosting::native::Native;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::sessions::native::tail::Part;

/// The room's block's key: not one of a picture, which all have a higher bit
/// ([`THUMB_IDS`](crate::app::draw::THUMB_IDS)).
pub(super) const KEY: u64 = 1 << 59;

/// The rows a transcript keeps free under its end for the pill of a hidden draft: the pill's, and one
/// between (ADR 0308).
const PILL_ROWS: usize = 2;

/// The pixels left of `seen` rows of `cell` pixels under `rows` rows of text and `blocks` pixels of
/// blocks among them: 0 where they do not fit.
fn left(seen: usize, cell: u32, rows: usize, blocks: u32) -> u32 {
    let free = u32::try_from(seen.saturating_sub(rows)).unwrap_or(u32::MAX);
    free.saturating_mul(cell).saturating_sub(blocks)
}

/// The display line of `native`'s transcript that the room is below, and the room's height as its
/// window is now, with the window that carries the keys' row: no height while none does.
fn fitted(editor: &Editor, native: &Native) -> Option<(usize, u32, Option<WindowId>)> {
    let title = native.part_place(Part::Title);
    if title.is_empty() {
        return None;
    }
    let display = editor.buffer(native.buffer)?.display();
    let line = display.offset_to_display_point(title.start).row;
    let Some((id, regions)) = carrier(editor, native.buffer, DockSlot::Card) else {
        return Some((line, 0, None));
    };
    let pill = hidden_draft(editor, native.buffer).map_or(0, |_| PILL_ROWS);
    let seen = uncovered(editor, native.buffer, regions).saturating_sub(pill);
    // The rows of text: a window's own count has the blocks among them.
    let rows = (editor.window_by_id(id)?.wrap_of(&display))
        .map_or_else(|| display.row_count(), WrapSnapshot::row_count);
    // A longer one is not looked through: as many lines at most as the window has rows.
    let height = if rows < seen {
        let others = (0..display.row_count()).filter(|other| *other != line);
        let blocks = others.fold(0_u32, |sum, other| {
            sum.saturating_add(display.block_height_below(other))
        });
        left(seen, editor.frame().cell_height(), rows, blocks)
    } else {
        0
    };
    Some((line, height, Some(id)))
}

/// Whether `window` follows its transcript, `len` bytes long: its one cursor is at the end, with no
/// region.
fn follows(window: &Window, len: usize) -> bool {
    let its = &window.selections;
    its.len() == 1 && its.primary().cursor == len && its.mark_active() == MarkActive::Inactive
}

/// Makes the room above `native`'s request as tall as its window leaves now, if it has one and the
/// room is another. Whether it changed.
pub(super) fn fit(editor: &mut Editor, native: &Native) -> bool {
    let Some((line, height, carrier)) = fitted(editor, native) else {
        return false;
    };
    let Some(buffer) = editor.buffer(native.buffer) else {
        return false;
    };
    if buffer.display().block_height_below(line) == height {
        return false;
    }
    let len = buffer.text().len();
    let at = (buffer.text())
        .offset_to_point(native.part_place(Part::Title).start)
        .row;
    let block = Block {
        line: at,
        height,
        key: KEY,
    };
    let blocks = if height > 0 { vec![block] } else { Vec::new() };
    // The windows wrap within a budget of their own (ADR 0103).
    editor.refill_wraps();
    if !editor.set_blocks(native.buffer, at..at + 1, &blocks) {
        return false;
    }
    // A room that was too tall until now, as in a window made lower, put the view some rows down.
    let following: Vec<WindowId> = (editor.windows())
        .filter(|window| window.buffer() == native.buffer && follows(window, len))
        .map(Window::id)
        .collect();
    to_end(editor, native.buffer, &following);
    if let Some(id) = carrier.filter(|id| height > 0 && !following.contains(id)) {
        let cursor = editor
            .window_by_id(id)
            .map(|w| w.selections.primary().cursor);
        let plain = editor.window_by_id(id).is_some_and(|window| {
            window.selections.len() == 1
                && window.selections.mark_active() == MarkActive::Inactive
                && window.scroll() != Scroll::default()
        });
        if let Some(cursor) = cursor.filter(|_| plain) {
            put(editor, id, cursor, Scroll::default());
        }
    }
    true
}

impl App {
    /// Fits the room above each request that waits, as its window is now.
    pub(in crate::app) fn fit_rooms_above(&mut self) {
        let mut changed = false;
        let natives = &self.hosting.natives;
        for waiting in &natives.permissions.requests.waiting {
            if let Some(native) = natives.map.get(&waiting.key) {
                changed |= fit(&mut self.editor, native);
            }
        }
        if changed {
            self.request_redraw();
        }
    }
}
