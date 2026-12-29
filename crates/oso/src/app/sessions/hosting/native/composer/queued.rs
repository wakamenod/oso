//! A native session's queue in its transcript (ADR 0165, step 2): its rows, grey at the
//! transcript's end after its rows, which new rows go in above, their heading naming the keys
//! that work where point is, and what the keys on a queued row do: `RET` takes the message back, `e` edits it in its place, `d` drops it and
//! `M-<up>`/`M-<down>` move it, point with it. The first of an idle session's queue goes from
//! here, after each event; oso's waiting wake stands under the rows, and `d` on it drops it
//! (ADR 0302).
//!
//! Must not depend on: key presses or how a frame is drawn; the composer's keys ask.

use std::ops::Range;

use oso_core::buffer::{Buffer, BufferId, Replacement};
use oso_core::editor::{Editor, NativeAction};
use oso_core::window::WindowId;

use super::Composing;
use crate::app::App;
use crate::app::sessions::hosting::native::put_tail;
use crate::sessions::driver::Driver;
use crate::sessions::native::queue::{Message, Move, Sent};
use crate::sessions::native::render::{Face, queue_rows};
use crate::sessions::native::tail::Part;
use crate::sessions::worker::SessionKey;

/// The windows whose point is on a row of the queue's, which are at `place` in `buffer`, with the
/// row's number: below the heading and before its end.
fn windows_on_rows(
    editor: &Editor,
    buffer: BufferId,
    place: Range<usize>,
) -> Vec<(WindowId, usize)> {
    let Some(text) = editor.buffer(buffer).map(Buffer::text) else {
        return Vec::new();
    };
    let first = text.offset_to_point(place.start).row;
    (editor.windows())
        .filter(|window| window.buffer() == buffer)
        .filter_map(|window| {
            let cursor = window.selections.primary().cursor;
            let row = text.offset_to_point(cursor).row.checked_sub(first)?;
            (row > 0 && cursor < place.end).then(|| (window.id(), row))
        })
        .collect()
}

/// Puts the point of `window`, which was on a row of the queue in `buffer`, whose rows are from
/// `start`, on its message's row, `at`, from 0, or at the end if the message is gone, so that a
/// key never acts on another.
fn stay_on_row(
    editor: &mut Editor,
    buffer: BufferId,
    start: usize,
    window: WindowId,
    at: Option<usize>,
) {
    let Some(text) = editor.buffer(buffer).map(Buffer::text) else {
        return;
    };
    let offset = match at {
        Some(at) => text.line_start(text.offset_to_point(start).row + 1 + at),
        None => text.len(),
    };
    if let Some(shown) = editor.window_by_id(window) {
        let (mut selections, scroll) = (shown.selections.clone(), shown.scroll());
        selections.move_primary(offset);
        editor.restore_positions_in(window, selections, scroll);
    }
}

impl Composing {
    /// Puts `message`, which an oso before did not send, first in the queue, where it waits for the person.
    pub(in crate::app::sessions::hosting::native) fn offer(&mut self, message: impl Into<Message>) {
        self.queue.failed(Some(message.into()));
    }

    /// Puts `message` first in the queue, to go once the turn is over.
    pub(in crate::app::sessions::hosting::native) fn ahead(&mut self, message: Message) -> Sent {
        self.queue.ahead(message)
    }

    /// The messages sent into a turn and `dropped` unread, by their ids and as sent, as one.
    pub(in crate::app::sessions::hosting::native) fn dropped(
        &mut self,
        dropped: &[(String, String)],
    ) -> Message {
        self.steered.dropped(dropped)
    }
}

impl App {
    /// Refuses a restart while a native session's queue holds messages, which it would lose
    /// (ADR 0165, step 2, the author's choice): the composer's own text is the carry's to
    /// refuse.
    pub(in crate::app) fn refuse_unsent_queues(&self) -> Result<(), String> {
        let waiting =
            (self.hosting.natives.map.values()).find(|native| !native.composing.queue.is_empty());
        let Some(native) = waiting else {
            return Ok(());
        };
        let name = self.editor.buffer(native.buffer).map_or("", Buffer::name);
        let count = native.composing.queued();
        Err(format!(
            "cannot hand over {name}: {count} queued message(s) not sent; send or drop them"
        ))
    }

    /// Draws native session `key`'s queue as grey rows at its transcript's end, when they
    /// changed, and says how many wait in its modeline.
    pub(in crate::app::sessions::hosting::native) fn draw_queue(&mut self, key: SessionKey) {
        // Another agent's message waits after the person's (ADR 0370), and oso's wake last (ADR 0302).
        let below = [self.letter_row(key), self.wake_row(key)];
        let on_rows = self.point_on_queue(key);
        self.note_placeholder();
        let keys = (self.hosting.natives.placeholder())
            .map(|placeholder| placeholder.queue.clone())
            .unwrap_or_default();
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let width = native.rows.width();
        native.composing.looked = Some((width, on_rows));
        let mut rows = queue_rows(&native.composing.queue, &keys, on_rows, width);
        for row in below.into_iter().flatten() {
            if rows.is_empty() {
                rows.push_str("Queued\n");
            }
            rows.push_str(&row);
        }
        if rows == native.tail.text(Part::Queue).0 {
            self.write_native_note(key);
            return;
        }
        let place = native.part_place(Part::Queue);
        let start = place.start;
        let on = windows_on_rows(&self.editor, native.buffer, place);
        let runs = vec![(rows.len(), Some(Face::Dim.highlight()))];
        if put_tail(&mut self.editor, native, Part::Queue, rows, runs) {
            let now: Vec<u64> = (native.composing.queue.waiting())
                .map(|queued| queued.id)
                .collect();
            let drawn = std::mem::replace(&mut native.composing.drawn, now);
            for (window, row) in on {
                let id = row.checked_sub(1).and_then(|at| drawn.get(at));
                let at = native
                    .composing
                    .drawn
                    .iter()
                    .position(|now| Some(now) == id);
                stay_on_row(&mut self.editor, native.buffer, start, window, at);
            }
        }
        self.write_native_note(key);
    }

    /// After each event: each queue is drawn again whose heading would name other keys, as point
    /// came onto its rows or left them, or that was drawn for another width or other keys. O(the
    /// sessions with a queue).
    pub(in crate::app::sessions::hosting::native) fn sync_queue_looks(&mut self) {
        let waiting: Vec<SessionKey> = (self.hosting.natives.map.iter())
            .filter(|(_, native)| !native.composing.queue.is_empty())
            .map(|(key, _)| *key)
            .collect();
        for key in waiting {
            let on_rows = self.point_on_queue(key);
            let Some(native) = self.hosting.natives.map.get(&key) else {
                continue;
            };
            if native.composing.looked != Some((native.rows.width(), on_rows)) {
                self.draw_queue(key);
            }
        }
    }

    /// Whether the selected window shows native session `key`'s transcript with point on its
    /// queue's heading or a queued message's row, where the keys on a queued row work.
    fn point_on_queue(&self, key: SessionKey) -> bool {
        let (window, _) = self.editor.current();
        let on = self.hosting.natives.map.get(&key);
        on.is_some_and(|native| window.buffer() == native.buffer)
            && self
                .queued_at(key, window.selections.primary().cursor)
                .is_some()
    }

    /// After each event: each native session that is idle, with messages waiting the rules let
    /// go, is written its queue's first.
    pub(in crate::app::sessions::hosting::native) fn send_waiting_queues(&mut self) {
        let waiting: Vec<SessionKey> = (self.hosting.natives.map.iter())
            .filter(|(_, native)| !native.composing.queue.is_empty())
            .map(|(key, _)| *key)
            .collect();
        for key in waiting {
            let Some(turn) = self.turn(key) else {
                continue;
            };
            self.log_queue(key, turn);
            let Some(native) = self.hosting.natives.map.get_mut(&key) else {
                continue;
            };
            let Some(text) = native.composing.queue.idle(turn) else {
                continue;
            };
            // Refused, it goes back first and the queue waits: the person drops it.
            let on_claude = native.driver == Driver::Claude;
            if on_claude && native.commands.refused(&text).is_some() {
                native.composing.queue.failed(Some(text));
                super::queue_log::not_written(key, true, "was refused as a /clear");
                self.editor.message(
                    "The first queued message would /clear, which oso does not follow: d on its row drops it",
                );
                self.draw_queue(key);
                continue;
            }
            let buffer = native.buffer;
            self.editor.refill_wraps();
            if !self.deliver(key, &text) {
                self.not_sent(key, Some(text));
            } else if let Some(native) = self.hosting.natives.map.get_mut(&key) {
                native.turn.sent_on();
            }
            self.draw_queue(key);
            if self
                .editor
                .windows()
                .any(|window| window.buffer() == buffer)
            {
                self.request_redraw();
            }
        }
    }

    /// Puts `text` first in native session `key`'s queue, to go once its turn is over; or why it was
    /// not taken.
    pub(in crate::app::sessions::hosting::native) fn queue_ahead(
        &mut self,
        key: SessionKey,
        text: String,
    ) -> Result<(), &'static str> {
        let native = (self.hosting.natives.map.get_mut(&key)).ok_or("That session is gone")?;
        if let Sent::Refused(why) = native.composing.queue.ahead(text.into()) {
            return Err(super::not_queued(why));
        }
        self.draw_queue(key);
        Ok(())
    }

    /// The queued message whose row is at `offset` of native session `key`'s transcript; the
    /// queue's heading names the first.
    pub(super) fn queued_at(&self, key: SessionKey, offset: usize) -> Option<u64> {
        let native = self.hosting.natives.map.get(&key)?;
        let place = native.part_place(Part::Queue);
        if !place.contains(&offset) {
            return None;
        }
        let start = place.start;
        let text = self.editor.buffer(native.buffer)?.text();
        let line = text.offset_to_point(offset).row - text.offset_to_point(start).row;
        let at = line.saturating_sub(1);
        (native.composing.queue.waiting())
            .nth(at)
            .map(|queued| queued.id)
    }

    /// Whether `offset` of native session `key`'s transcript is on the row of another agent's message,
    /// which stands after the queued messages' rows.
    pub(super) fn on_letter_row(&self, key: SessionKey, offset: usize) -> bool {
        self.letter_row(key).is_some() && self.on_row_below(key, offset, 0)
    }

    /// As [`App::on_letter_row`], on the wake's row, which stands after that.
    pub(super) fn on_wake_row(&self, key: SessionKey, offset: usize) -> bool {
        let before = usize::from(self.letter_row(key).is_some());
        self.wake_row(key).is_some() && self.on_row_below(key, offset, before)
    }

    /// Whether `offset` is on the row `at`, from 0, of those below the queued messages'.
    fn on_row_below(&self, key: SessionKey, offset: usize, at: usize) -> bool {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return false;
        };
        let place = native.part_place(Part::Queue);
        if !place.contains(&offset) {
            return false;
        }
        let Some(text) = self.editor.buffer(native.buffer).map(Buffer::text) else {
            return false;
        };
        let line = text.offset_to_point(offset).row - text.offset_to_point(place.start).row;
        line == native.composing.queue().waiting().len() + 1 + at
    }

    /// `C-c C-q`: point to the queue's row `at`, from 0, in the transcript.
    pub(super) fn queue_go(&mut self, key: SessionKey, at: usize) {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        if native.composing.queue.is_empty() {
            return self.editor.message("Nothing is queued");
        }
        let (transcript, start) = (native.buffer, native.part_place(Part::Queue).start);
        if self.editor.current().0.buffer() != transcript {
            self.composer_go(key, false);
        }
        if self.editor.current().0.buffer() != transcript {
            return;
        }
        let Some(row) = self.editor.buffer(transcript).map(|buffer| {
            let text = buffer.text();
            text.line_start(text.offset_to_point(start).row + 1 + at)
        }) else {
            return;
        };
        self.editor.current_mut().0.selections.move_primary(row);
    }

    /// `RET` on a queued row: its message goes back into the composer, above what is there.
    pub(super) fn queued_take_back(&mut self, key: SessionKey, id: u64) {
        let empty = self.composer_empty(key);
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let Some(message) = native.composing.queue.take_back(id) else {
            return;
        };
        self.outputs_went(key, &message.outputs, true);
        let mut taken = message.into_typed();
        if !empty {
            taken.push_str("\n\n");
        }
        if let Some(composer) = self.composer(key) {
            let edit = Replacement {
                range: 0..0,
                text: &taken,
            };
            let _ = self.editor.apply_edits(composer, &[edit]);
        }
        self.draw_queue(key);
        self.composer_go(key, true);
    }

    /// `e`, `d`, `M-<up>` and `M-<down>` on queued message `id`.
    pub(super) fn queued_act(&mut self, key: SessionKey, id: u64, action: NativeAction) {
        let empty = self.composer_empty(key);
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let queue = &mut native.composing.queue;
        match action {
            NativeAction::EditQueued if !empty => self
                .editor
                .message("The composer holds a message: send or clear it first"),
            NativeAction::EditQueued => {
                let Some(text) = queue.edit(id) else {
                    return;
                };
                self.set_composer_text(key, &text);
                self.draw_queue(key);
                self.composer_go(key, true);
            }
            NativeAction::DropQueued => {
                let dropped = queue.take_back(id);
                let outputs = dropped.map(|message| message.outputs).unwrap_or_default();
                self.outputs_went(key, &outputs, true);
                self.draw_queue(key);
            }
            NativeAction::MoveQueued(count) => {
                let way = if count < 0 { Move::Up } else { Move::Down };
                let mut place = None;
                for _ in 0..count.unsigned_abs() {
                    match queue.shift(id, way) {
                        Some(at) => place = Some(at),
                        None => break,
                    }
                }
                self.draw_queue(key);
                // Point stays on the message moved.
                if let Some(at) = place {
                    self.queue_go(key, at);
                }
            }
            _ => {}
        }
    }
}
