//! The head of a native session's call's block, shown by a window that follows its transcript, where
//! the block is taller than the window (ADR 0182, "Point" 7).
//!
//! Must not depend on: key presses or how a frame is drawn; the host says when a block came, an event
//! ended, or it goes.
//!
//! - Once a call and a window: the first time a window is looked at while the call waits, with no
//!   region or search in it.
//! - Point goes to the block's first row, so that the window follows no more. As the block goes, a
//!   window whose first row is in it, and point then, is at the transcript's end.
//! - Nothing of it counts as read: what a window shows is what is read.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::selection::MarkActive;
use oso_core::sum_tree::Bias;
use oso_core::window::{Scroll, Window, WindowId};

use super::read::uncovered;
use crate::app::App;
use crate::app::draw::hidden_draft;
use crate::app::sessions::hosting::native::Native;
use crate::sessions::native::tail::Part;
use crate::sessions::worker::SessionKey;

/// The windows looked at for a block's head.
#[derive(Debug, Default)]
pub(super) struct Heads {
    /// Each, and whether oso showed the head in it.
    seen: Vec<(WindowId, bool)>,
}

/// The first byte of `native`'s block: its title, past the row between it and what is above.
pub(super) fn first(native: &Native) -> usize {
    native.part_place(Part::Title).start + 1
}

/// Puts point of window `id` at `offset` alone, the view at `top` and then as little from there as
/// shows it.
pub(super) fn put(editor: &mut Editor, id: WindowId, offset: usize, top: Scroll) {
    let Some(window) = editor.window_by_id(id) else {
        return;
    };
    let mut selections = window.selections.clone();
    selections.keep_primary();
    selections.move_primary(offset);
    editor.restore_positions_in(id, selections, top);
}

/// Puts window `id` at `offset`, at its top, or its transcript's end at its bottom if fewer rows are
/// below than it has in view: those above its composer's float, and above a hidden draft's pill, so
/// that no row stays under what lies on the last of them.
pub(super) fn show_at(editor: &mut Editor, id: WindowId, offset: usize) {
    let top = Scroll {
        start: offset,
        left: 0,
    };
    put(editor, id, offset, top);
    let blank = editor.window_by_id(id).and_then(|window| {
        let display = editor.buffer(window.buffer())?.drawn();
        let below = (window.row_count(&display)).saturating_sub(window.top_row(&display));
        let pill = usize::from(hidden_draft(editor, window.buffer()).is_some());
        let rows = uncovered(editor, window.buffer(), editor.regions(id)?).saturating_sub(pill);
        isize::try_from(rows.saturating_sub(below)).ok()
    });
    if let Some(rows) = blank.filter(|rows| *rows > 0) {
        editor.scroll_view(id, -rows);
    }
}

/// Puts window `id` at the end of `native`'s transcript, the block's last row in view: which it
/// follows, unless the rows kept free under its end (ADR 0308) are all a low window has.
pub(super) fn end(editor: &mut Editor, native: &Native, id: WindowId) {
    let (Some(window), Some(buffer)) = (editor.window_by_id(id), editor.buffer(native.buffer))
    else {
        return;
    };
    let (text, top) = (buffer.text(), window.scroll());
    let body = native.part_place(Part::Body);
    let last = text.clip_offset(body.end.saturating_sub(1), Bias::Left);
    let end = text.len();
    put(editor, id, end, top);
    let past = |window: &Window| window.scroll().start >= body.end;
    if editor.window_by_id(id).is_some_and(past) {
        put(editor, id, last, top);
    }
}

/// Whether window `id` may be taken to a block's head: no region is marked in it, and no search runs
/// there. Looked at again after each event until it may.
fn free(editor: &Editor, id: WindowId) -> bool {
    let searched = editor.tiled().0.id() == id
        && (editor.isearch().is_some() || editor.replace().is_some() || editor.jump().is_some());
    let marked = |window: &Window| window.selections.mark_active() != MarkActive::Inactive;
    !searched && !editor.window_by_id(id).is_some_and(marked)
}

/// Puts window `id` at `native`'s block's head, if it follows its transcript, as its point is at the
/// end, and the block is taller than it. Whether it did.
pub(super) fn show(editor: &mut Editor, native: &Native, id: WindowId) -> bool {
    let (Some(window), Some(buffer)) = (editor.window_by_id(id), editor.buffer(native.buffer))
    else {
        return false;
    };
    let end = buffer.text().len();
    let follows = window.selections.len() == 1 && window.selections.primary().cursor == end;
    let start = first(native);
    if !follows || window.scroll().start <= start {
        return false;
    }
    put(editor, id, start, Scroll { start, left: 0 });
    true
}

/// The windows whose first row is in `native`'s block, and point then, which is in view.
pub(super) fn in_block(editor: &Editor, native: &Native) -> Vec<WindowId> {
    let start = native.part_place(Part::Title).start;
    let inside =
        |window: &&Window| window.buffer() == native.buffer && window.scroll().start >= start;
    (editor.windows().filter(inside)).map(Window::id).collect()
}

/// Puts each of `windows`, which show `transcript`, at its end, its last row at the window's bottom.
pub(in crate::app::sessions::hosting::native) fn to_end(
    editor: &mut Editor,
    transcript: BufferId,
    windows: &[WindowId],
) {
    let Some(end) = editor.buffer(transcript).map(|buffer| buffer.text().len()) else {
        return;
    };
    if !windows.is_empty() {
        editor.refill_wraps();
    }
    for &id in windows {
        // From above it, so that the end comes in at the bottom.
        put(editor, id, end, Scroll::default());
    }
}

impl App {
    /// Shows the head of session `key`'s call's block in each window not looked at before.
    pub(super) fn show_heads(&mut self, key: SessionKey) {
        let natives = &mut self.hosting.natives;
        let Some(native) = natives.map.get(&key) else {
            return;
        };
        let Some(waiting) = natives.permissions.requests.waiting(key) else {
            return;
        };
        let heads = &mut waiting.heads.seen;
        let new: Vec<WindowId> = (self.editor.windows())
            .filter(|window| window.buffer() == native.buffer)
            .map(Window::id)
            .filter(|id| heads.iter().all(|(seen, _)| seen != id))
            .filter(|id| (self.editor.regions(*id)).is_some_and(|regions| regions.text.rows > 0))
            .filter(|id| free(&self.editor, *id))
            .collect();
        if new.is_empty() {
            return;
        }
        let editor = &mut self.editor;
        heads.retain(|(id, _)| editor.window_by_id(*id).is_some());
        // One budget for all of them, as a command's.
        editor.refill_wraps();
        for id in new {
            heads.push((id, show(editor, native, id)));
        }
    }
}

#[cfg(test)]
#[path = "head_tests.rs"]
mod tests;
