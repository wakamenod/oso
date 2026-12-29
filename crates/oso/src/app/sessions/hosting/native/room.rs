//! The room in a native session's transcript (ADR 0354, step 4): [`SAID_POINTS`] above and below the
//! person's words, inside their band, and [`HEADING_POINTS`] below a heading of a reply; and which of
//! those headings are drawn larger (step 9).
//!
//! Must not depend on: key presses, a request's block or how a frame is drawn.
//!
//! - Each is a block (ADR 0250) below a line, of no text and no bytes, so that nothing of it is read,
//!   counted or copied. Its key says whether the person's band is behind it.
//! - The room above a message is below the line before it. That is the message's own blank line, or
//!   the last line of the row before, as after a turn's result, which ends with the blank one. A
//!   transcript's first message has no line before it, and no room above.
//! - A message being sent has the same, though no band yet, so that nothing moves as its row takes its
//!   place.
//! - A line holds one block, and a picture's comes first.
//! - A row drawn again loses its blocks with its line breaks, and they are set again at once, with
//!   the scale of the last frame. Another scale sets every row's again before the next one.
//! - A title may stay where the start of its line did, so each row drawn again says its own anew, none
//!   too. Only a session's rows have titles: what stands after them, a request above all, is one cell
//!   high in every row, or it would never count as read (ADR 0182).

use std::ops::Range;

use oso_core::buffer::Buffer;
use oso_core::display_map::Block;
use oso_core::editor::Editor;

use super::Native;
use super::pictures::set_row_blocks;
use crate::app::App;
use crate::app::draw::{BARE_ROOM, SAID_ROOM};
use crate::sessions::native::render::{self, persons_lines, sending_rows};
use crate::sessions::native::rows::{Kind, Row, RowChange};
use crate::sessions::native::tail::Part;

/// The room above the person's words, and below them, in points.
const SAID_POINTS: f32 = 3.0;
/// The room below a heading, in points.
const HEADING_POINTS: f32 = 4.0;

/// The scale a transcript's room is set for: physical pixels to a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Scale(f32);

impl Default for Scale {
    fn default() -> Self {
        Self(1.0)
    }
}

impl Scale {
    /// The room of `points` below buffer line `line`.
    fn block(self, line: usize, points: f32, key: u64) -> Block {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few points times a scale factor"
        )]
        let height = (points * self.0).round().max(1.0) as u32;
        Block { line, height, key }
    }
}

/// Whether `row` is the person's message, right after a row that ends with a blank line of its own.
fn joined(row: &Row) -> bool {
    matches!(row.kind, Kind::Prompt(_)) && !row.gap && !row.hidden
}

/// The rooms of row `at` itself, a message, whose first line is the buffer's line `first`: none for
/// another row.
pub(super) fn of_message(native: &Native, at: usize, first: usize) -> Vec<Block> {
    let Some(row) = native.rows.rows().get(at).filter(|row| !row.hidden) else {
        return Vec::new();
    };
    let Kind::Prompt(text) = &row.kind else {
        return Vec::new();
    };
    // As `render` draws it: a blank line if it is set apart, then its lines, one at least.
    let lines = persons_lines(text, row.folded);
    let gap = usize::from(row.gap);
    let said = |line| native.room.block(line, SAID_POINTS, SAID_ROOM);
    let above = row.gap.then(|| said(first));
    above
        .into_iter()
        .chain([said(first + gap + lines - 1)])
        .collect()
}

/// Sets the room above a message that row `at` is, or that follows it, where it is below the last
/// line of the row before, unless a picture has that line.
pub(super) fn set_beside(editor: &mut Editor, native: &Native, at: usize) {
    let end = (native.placed.range(RowChange::Changed(at), |_, _| 0)).map(|range| range.end);
    let next = end.and_then(|end| native.placed.row_at(end));
    for message in [Some(at), next].into_iter().flatten() {
        if native.rows.rows().get(message).is_some_and(joined) {
            set_above(editor, native, native.placed.start(message), SAID_ROOM);
        }
    }
}

/// Sets the room of key `key` below the line before byte `start`, a message's first.
fn set_above(editor: &mut Editor, native: &Native, start: usize, key: u64) {
    let Some(buffer) = editor.buffer(native.buffer).filter(|_| start > 0) else {
        return;
    };
    let display = buffer.display();
    let shown = display.offset_to_display_point(start - 1).row;
    if display.block_height_below(shown) > 0 {
        return;
    }
    let line = buffer.text().offset_to_point(start - 1).row;
    let room = native.room.block(line, SAID_POINTS, key);
    editor.set_blocks(native.buffer, line..line + 1, &[room]);
}

/// Sets the room below `headings`, lines of the reply that row `at` is, in order.
pub(super) fn set_below_headings(
    editor: &mut Editor,
    native: &Native,
    at: usize,
    headings: &[usize],
) {
    let (Some(first), Some(last)) = (headings.first(), headings.last()) else {
        return;
    };
    let Some(text) = editor.buffer(native.buffer).map(Buffer::text) else {
        return;
    };
    let start = text.offset_to_point(native.placed.start(at)).row;
    let rooms: Vec<Block> = (headings.iter())
        .map(|line| (native.room).block(start + line, HEADING_POINTS, BARE_ROOM))
        .collect();
    editor.set_blocks(native.buffer, start + first..start + last + 1, &rooms);
}

/// Draws lines `titles` of the row that starts at byte `start` larger, and no other line of the bytes
/// `drawn`, whole lines drawn just now.
pub(super) fn set_titles(
    editor: &mut Editor,
    native: &Native,
    (start, drawn): (usize, Range<usize>),
    titles: &[usize],
) {
    let Some(text) = editor.buffer(native.buffer).map(Buffer::text) else {
        return;
    };
    let line = |offset: usize| text.offset_to_point(offset).row;
    let (first, lines) = (line(start), line(drawn.start)..line(drawn.end));
    let titles: Vec<usize> = titles.iter().map(|title| first + title).collect();
    editor.set_native_titles(native.buffer, lines, &titles);
}

/// [`set_titles`] of row `at`, drawn whole.
pub(super) fn set_titles_of(editor: &mut Editor, native: &Native, at: usize, titles: &[usize]) {
    if let Some(drawn) = native.placed.range(RowChange::Changed(at), |_, _| 0) {
        set_titles(editor, native, (drawn.start, drawn), titles);
    }
}

/// Sets the room of the person's messages being sent, whose lines among those of
/// [`Part::Sending`] are `said`.
pub(super) fn set_sending(editor: &mut Editor, native: &Native, said: &[Range<usize>]) {
    // The last row's line before them, as it was without them.
    let last = (native.placed.end().checked_sub(1)).and_then(|end| native.placed.row_at(end));
    if let Some(last) = last {
        set_row_blocks(editor, native, last);
    }
    let place = native.part_place(Part::Sending);
    let Some(text) = editor.buffer(native.buffer).map(Buffer::text) else {
        return;
    };
    let line = |offset: usize| text.offset_to_point(offset).row;
    let (first, end) = (line(place.start), line(place.end));
    let room = |line| native.room.block(line, SAID_POINTS, BARE_ROOM);
    let rooms: Vec<Block> = (said.iter())
        .flat_map(|said| {
            let above = said.start.checked_sub(1).map(|above| room(first + above));
            above.into_iter().chain([room(first + said.end - 1)])
        })
        .collect();
    if !rooms.is_empty() {
        editor.set_blocks(native.buffer, first..end, &rooms);
    }
    if said.first().is_some_and(|said| said.start == 0) {
        set_above(editor, native, place.start, BARE_ROOM);
    }
}

/// Sets every room of `native` again, for `scale`.
fn set_all(editor: &mut Editor, native: &mut Native, scale: Scale) {
    native.room = scale;
    for (at, row) in native.rows.rows().iter().enumerate() {
        let drawn = native.placed.range(RowChange::Changed(at), |_, _| 0);
        if drawn.is_none_or(|range| range.is_empty()) {
            continue;
        }
        if matches!(row.kind, Kind::Reply { .. }) {
            let width = native.widths.drawn_for(at, native.rows.width());
            let headings = render::render(row, native.rows.directory(), width).headings;
            set_below_headings(editor, native, at, &headings);
        }
        set_row_blocks(editor, native, at);
    }
    if native.sending.any() {
        set_sending(
            editor,
            native,
            &sending_rows(&native.rows, native.driver.name()).said,
        );
    }
}

impl App {
    /// Before a frame: sets the room in each transcript again if the window's scale is another.
    pub(in crate::app) fn sync_transcripts_room(&mut self) {
        let scale = self.transcripts_scale();
        for native in self.hosting.natives.map.values_mut() {
            if native.room != scale {
                set_all(&mut self.editor, native, scale);
            }
        }
    }

    /// The scale of the window's display, for a transcript's room.
    pub(super) fn transcripts_scale(&self) -> Scale {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a scale factor fits an f32"
        )]
        let scale = |view: &crate::app::draw::View| Scale(view.window.scale_factor() as f32);
        self.view.as_ref().map(scale).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
