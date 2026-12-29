//! A native session's earlier turns (ADR 0165, step 5, the author's Q5-1 to Q5-10): at a
//! native start whose rows hold none of its conversation, a resume in a new instance, after
//! `oso-restart` or a fork, the start thread reads them from Claude Code's transcript and hands
//! them on before its stream; here they are drawn as rows, as live turns are, after a note
//! that says they are as the transcript records them and what was left out before them.
//!
//! Must not depend on: key presses or how a frame is drawn; the start thread reads the file.
//!
//! - Rows that hold the conversation read what follows their newest messages, when it may
//!   have gone on elsewhere since: after a stop, or the TUI's turns once a session comes back
//!   from it (part 5b); not after an interrupt's or a mode's resume, which oso made at once.
//! - The notes said while they are read, such as "Resumed.", wait and are drawn after them,
//!   so that the rows read in the order things happened. A start that does not run draws
//!   them at once.
//! - The rows they add are drawn in slices (ADR 0207, "Resumed turns drawn in slices, as
//!   amended"): the note before them and the newest, [`SLICE_BYTES`] of them read and drawn, in
//!   the event that brings them; after each event, one more slice, of the sessions a window
//!   shows first, each session's put before what is drawn of them in one change of its buffer. A row
//!   that waits takes no bytes; one that changes meanwhile, as its turn opens or a result lands
//!   on it, is drawn at once, and its slice draws it again as it was. So no event draws more than
//!   a slice, or one reply, and for the few events they take the older turns are not there yet.
//! - A whole reply among them is highlighted as a live one is (part 2g), the newest first: a
//!   slice's after those that wait.
//! - A transcript that is missing or does not read leaves the session starting as it would
//!   have, and one note says why.

#[cfg(unix)]
pub(super) mod above;

use std::ops::Range;

use oso_core::editor::Editor;

use super::note::clock;
use super::{App, Native, draw};
use crate::sessions::identity::SessionId;
use crate::sessions::native::past::{Past, PastAsk, Since};
use crate::sessions::native::render::Rendered;
use crate::sessions::native::rows::{Kind, Row};
use crate::sessions::start::NativeOrder;
use crate::sessions::worker::SessionKey;

impl App {
    /// What native session `key`'s start reads of conversation `id`: all of it when its rows
    /// hold none of it; what follows their newest messages when it may have gone on elsewhere
    /// since (part 5b); else nothing. Then the notes said meanwhile wait for what is read.
    pub(super) fn native_wants_past(&mut self, key: SessionKey, id: &SessionId) -> Option<PastAsk> {
        // A stopped one's read, if under way, gives way to this (part 5c).
        self.native_stopped_past_over(key);
        // opencode's earlier turns are in no transcript that oso reads.
        if self.hosting.table.on_opencode(key) {
            return None;
        }
        let from = self.hosting.table.started_by(id);
        let native = self.hosting.natives.map.get_mut(&key)?;
        let after = match native.rows.holds_conversation() {
            false => Vec::new(),
            true if native.may_have_gone_on => {
                Some(native.rows.kept_ids()).filter(|ids| !ids.is_empty())?
            }
            true => return None,
        };
        native.notes_after_past.get_or_insert_with(Vec::new);
        native.rows.note_started_by(from);
        Some(PastAsk {
            id: id.clone(),
            after,
        })
    }

    /// Has the notes of native session `key`, `id`, which resumes on opencode, wait for its earlier turns,
    /// if its rows hold none of them: opencode then sends them itself (ADR 0341, step 7.2).
    pub(super) fn opencode_wants_past(&mut self, key: SessionKey, id: &SessionId) {
        let from = self.hosting.table.started_by(id);
        if let Some(native) = self.hosting.natives.map.get_mut(&key)
            && !native.rows.holds_conversation()
        {
            native.notes_after_past.get_or_insert_with(Vec::new);
            native.rows.note_started_by(from);
        }
    }

    /// Native fork `key`'s `order`, which reads the earlier turns of the conversation `from`,
    /// named `name`, that it copies, and says it was forked after them (Q5-5).
    pub(in crate::app::sessions::hosting) fn native_fork_order(
        &mut self,
        key: SessionKey,
        from: &SessionId,
        name: &str,
        order: NativeOrder,
    ) -> NativeOrder {
        let past = self.native_wants_past(key, from);
        self.native_note_row(key, &format!("Forked from {name}."));
        NativeOrder { past, ..order }
    }

    /// Notes whether native session `key`'s conversation may have gone on elsewhere since its
    /// rows, which its next start then reads the turns after (part 5b).
    pub(in crate::app::sessions::hosting) fn native_may_have_gone_on(
        &mut self,
        key: SessionKey,
        gone_on: bool,
    ) {
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.may_have_gone_on = gone_on;
        }
    }

    /// Adds a row of oso's saying `text` to native session `key`'s transcript, and asks for a
    /// frame when the row is in sight.
    pub(in crate::app::sessions::hosting) fn native_note_row(
        &mut self,
        key: SessionKey,
        text: &str,
    ) {
        // After its earlier turns, while they are read (step 5).
        if self.native_note_waits(key, text) {
            return;
        }
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let change = native.rows.note(text);
        let buffer = native.buffer;
        draw(&mut self.editor, native, [change]);
        if (self.editor.windows()).any(|window| window.buffer() == buffer) {
            self.request_redraw();
        }
    }

    /// Whether native session `key` waits for its earlier turns: then `text`, a note of oso's,
    /// waits with them.
    pub(super) fn native_note_waits(&mut self, key: SessionKey, text: &str) -> bool {
        let waiting = (self.hosting.natives.map.get_mut(&key))
            .and_then(|native| native.notes_after_past.as_mut());
        let Some(waiting) = waiting else {
            return false;
        };
        waiting.push(text.to_owned());
        true
    }

    /// The start thread read native session `key`'s earlier turns: drawn, after the note on
    /// what they are and before the notes on what did not read and the notes that waited.
    /// Nothing if it waits for none.
    pub(super) fn native_past(&mut self, key: SessionKey, mut past: Past) {
        self.keep_native_pictures(key, super::pictures::of_past(&mut past.said));
        let sent = super::sent_files::of_past(&past.said);
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let Some(waiting) = native.notes_after_past.take() else {
            return;
        };
        native.composing.commands_past_is_in();
        // Read: what follows is the stream's. Not read, it is asked again at the next start.
        if past.missing.is_none() {
            native.may_have_gone_on = false;
        }
        past.tell(&mut native.ran);
        let from = native.rows.rows().len();
        let before = past.before();
        if let Some(before) = &before {
            native.rows.note(before);
        }
        let notes = past.after();
        // Whether the conversation's first message is among them.
        let first = !past.cut && !matches!(past.since, Since::After { .. });
        native.rows.set_clock(clock(&self.editor));
        let changes = native.rows.past_at(past.said, &past.at, first);
        for note in notes.iter().chain(&waiting) {
            native.rows.note(note);
        }
        // A result that landed on an earlier call's row (part 5b) is drawn where that row is.
        let earlier: Vec<_> = (changes.into_iter())
            .filter(|change| change.row() < from)
            .collect();
        self.editor.refill_wraps();
        draw(&mut self.editor, native, earlier);
        // The note before them is drawn with the newest, and the rest in slices.
        let head = usize::from(before.is_some());
        draw_newest(&mut self.editor, native, from, head, Some(SLICE_BYTES));
        let buffer = native.buffer;
        if (self.editor.windows()).any(|window| window.buffer() == buffer) {
            self.request_redraw();
        }
        // Their sent files' kept copies, as the rows hold the calls now (ADR 0318).
        self.read_sent_files(key, sent, false);
    }

    /// After each event: a slice of the earlier turns that wait to be drawn, of the sessions a
    /// window shows first, then of the others; while any wait, a frame is asked for, after
    /// which the next event comes.
    pub(super) fn sync_native_earlier(&mut self) {
        let natives = &mut self.hosting.natives;
        let mut sessions: Vec<&mut Native> = (natives.map.values_mut())
            .chain(natives.aside.values_mut())
            .filter(|native| !native.earlier.is_empty())
            .collect();
        if sessions.is_empty() {
            return;
        }
        let editor = &mut self.editor;
        sessions.sort_by_key(|native| {
            let buffer = native.buffer;
            !editor.windows().any(|window| window.buffer() == buffer)
        });
        // The rows in view wrap within a budget an event.
        editor.refill_wraps();
        let mut slice = SLICE_BYTES;
        for native in &mut sessions {
            if slice == 0 {
                break;
            }
            draw_slice(editor, native, &mut slice);
        }
        if sessions.iter().any(|native| !native.earlier.is_empty())
            || sessions.iter().any(|native| {
                let buffer = native.buffer;
                editor.windows().any(|window| window.buffer() == buffer)
            })
        {
            self.request_redraw();
        }
    }

    /// Native session `key`'s start did not run: the notes that waited for its earlier turns
    /// are drawn now.
    pub(super) fn native_past_given_up(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let Some(waiting) = native.notes_after_past.take() else {
            return;
        };
        native.composing.commands_past_is_in();
        // Nothing was read: a turn a carried process runs has no rows to leave open.
        native.rows.turn_goes_on(false);
        let from = native.rows.rows().len();
        for note in &waiting {
            native.rows.note(note);
        }
        draw_added(&mut self.editor, native, from);
    }
}

/// The bytes of earlier turns read and drawn in an event, past which a slice of them ends; a
/// slice draws one row at least, a reply of at most `wire`'s 1 MiB.
pub(super) const SLICE_BYTES: usize = 256 << 10;

/// What a row costs at least, for its place in the change.
const ROW_COST: usize = 256;

/// A session's rows of earlier turns not drawn yet: each takes no bytes in its buffer until a
/// slice draws it, the newest first.
#[derive(Debug, Default)]
pub(super) struct Earlier {
    /// Runs of rows that wait, the oldest first; the last one's newest rows are drawn next.
    waiting: Vec<Range<usize>>,
    /// The rows among them put in above live ones, whose slices leave every place on the text it is on.
    above: Range<usize>,
    /// What the tables of its earlier turns took to draw, about in cells, as `widths` bounds.
    cells: usize,
}

impl Earlier {
    /// Whether no row waits.
    pub(super) fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Whether row `row` waits to be drawn.
    pub(super) fn waits(&self, row: usize) -> bool {
        self.waiting.iter().any(|rows| rows.contains(&row))
    }
}

/// What drawing `row` as `rendered` costs a slice: what it reads and what it draws.
fn cost(row: &Row, rendered: &Rendered) -> usize {
    let read = match &row.kind {
        Kind::Reply { text, .. } if !row.hidden => text.len(),
        _ => 0,
    };
    read.max(rendered.text.len()) + ROW_COST
}

/// Draws `native`'s rows from `from` on, each added at the end since it was last drawn, in
/// one change of its buffer.
pub(super) fn draw_added(editor: &mut Editor, native: &mut Native, from: usize) {
    draw_newest(editor, native, from, 0, None);
}

/// Draws `native`'s rows from `from` on, a session's earlier turns added at the end since it
/// was last drawn, in one change of its buffer: the first `head` of them, the note before them,
/// and the newest within a slice; the others take no bytes and wait for [`draw_slice`].
pub(super) fn draw_newest(
    editor: &mut Editor,
    native: &mut Native,
    from: usize,
    head: usize,
    slice: Option<usize>,
) {
    let len = native.rows.rows().len();
    if from >= len
        || native
            .placed
            .range(super::RowChange::Added(from), |_, _| 0)
            .is_none()
    {
        return;
    }
    let head = (from + head).min(len);
    // What tables take is counted from the newest of a read, unless an earlier one's wait.
    if native.earlier.is_empty() {
        native.earlier.cells = 0;
    }
    let mut left = slice;
    let mut split = len;
    let mut drawn = Vec::new();
    // The newest first, so that the tables in view are drawn for the width (`widths`).
    while split > head && left.is_none_or(|left| left > 0) {
        split -= 1;
        let (rendered, width) = render_earlier(native, split);
        left = left.map(|left| left.saturating_sub(cost(&native.rows.rows()[split], &rendered)));
        drawn.push((split, rendered, width));
    }
    for at in (from..head).rev() {
        let (rendered, width) = render_earlier(native, at);
        drawn.push((at, rendered, width));
    }
    drawn.sort_unstable_by_key(|(at, ..)| *at);
    let start = native.placed.end();
    let lengths = put_rendered(editor, native, start..start, &drawn, false);
    let mut placed = (drawn.iter().map(|(at, ..)| *at)).zip(lengths).peekable();
    let mut at = start;
    for row in from..len {
        let length = placed
            .next_if(|(drawn, _)| *drawn == row)
            .map_or(0, |(_, l)| l);
        native.placed.put(row, at..at, length);
        at += length;
    }
    for (at, rendered, _) in &drawn {
        super::room::set_titles_of(editor, native, *at, &rendered.titles);
        super::room::set_below_headings(editor, native, *at, &rendered.headings);
        super::pictures::set_row_blocks(editor, native, *at);
    }
    if head < split {
        native.earlier.waiting.push(head..split);
    }
    super::sending::sync(editor, native);
    debug_assert_eq!(
        editor.buffer(native.buffer).map(|b| b.text().len()),
        Some(native.placed.end() + native.tail.len())
    );
}

/// Draws the newest rows of `native`'s earlier turns that wait, before what is drawn of them,
/// until `slice` bytes are read and drawn, one row at least: in one change of its buffer.
/// Whether any was.
pub(super) fn draw_slice(editor: &mut Editor, native: &mut Native, slice: &mut usize) -> bool {
    let Some(rows) = native
        .earlier
        .waiting
        .last()
        .cloned()
        .filter(|_| *slice > 0)
    else {
        return false;
    };
    if editor.buffer(native.buffer).is_none() || rows.end > native.rows.rows().len() {
        native.earlier = Earlier::default();
        return false;
    }
    let mut first = rows.end;
    let mut drawn = Vec::new();
    while first > rows.start && *slice > 0 {
        first -= 1;
        let (rendered, width) = render_earlier(native, first);
        *slice = slice.saturating_sub(cost(&native.rows.rows()[first], &rendered));
        drawn.push((first, rendered, width));
    }
    drawn.reverse();
    // A row drawn since, as its turn opened, is drawn again: as it was.
    let range = native.placed.start(first)..native.placed.start(rows.end);
    let lengths = put_rendered(editor, native, range.clone(), &drawn, true);
    native.placed.put_run(first, range, &lengths);
    for (at, rendered, _) in &drawn {
        super::room::set_titles_of(editor, native, *at, &rendered.titles);
        super::room::set_below_headings(editor, native, *at, &rendered.headings);
        super::pictures::set_row_blocks(editor, native, *at);
    }
    match native.earlier.waiting.last_mut() {
        Some(last) if first > last.start => last.end = first,
        _ => {
            native.earlier.waiting.pop();
        }
    }
    debug_assert_eq!(
        editor.buffer(native.buffer).map(|b| b.text().len()),
        Some(native.placed.end() + native.tail.len())
    );
    !drawn.is_empty()
}

/// Row `row` of `native`'s earlier turns as it is drawn, and the width it is drawn for: none for
/// a reply past what tables take to draw (`widths`).
fn render_earlier(native: &mut Native, row: usize) -> (Rendered, usize) {
    let at = &native.rows.rows()[row];
    let width = (native.widths).of_past(at, native.earlier.cells, native.rows.width());
    let rendered = native.rendered(at, width);
    native.earlier.cells += rendered.cells;
    (rendered, width)
}

/// Puts `drawn`, rows one after another each with its rendering and width, in `range` of
/// `native`'s buffer in one change, and keeps what each says; a slice's replies are asked to be
/// highlighted after those that wait, if `later`. The length of each.
fn put_rendered(
    editor: &mut Editor,
    native: &mut Native,
    range: Range<usize>,
    drawn: &[(usize, Rendered, usize)],
    later: bool,
) -> Vec<usize> {
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut lengths = Vec::with_capacity(drawn.len());
    for (at, rendered, width) in drawn {
        let at = *at;
        super::drawing::keep_places(native, at, rendered);
        (native.widths).drawn(at, rendered, false, *width);
        let row_runs = rendered.runs();
        // Each row's runs end at its last face: the rest of it is plain.
        let covered: usize = row_runs.iter().map(|(length, _)| length).sum();
        runs.extend(row_runs);
        if rendered.text.len() > covered {
            runs.push((rendered.text.len() - covered, None));
        }
        text.push_str(&rendered.text);
        lengths.push(rendered.text.len());
    }
    // The newest first, so that a slice's newest reply waits first among them.
    for (at, ..) in drawn.iter().rev() {
        match later {
            true => native.markdown.drawn_earlier(*at),
            false => native.markdown.drawn(*at),
        }
    }
    let above = later && (drawn.first()).is_some_and(|(at, ..)| native.earlier.above.contains(at));
    match above {
        true => editor.put_native_rows_above(native.buffer, range, &text, &runs),
        false => editor.replace_native_rows(native.buffer, range, &text, &runs),
    }
    lengths
}

#[cfg(test)]
mod measure_tests;
#[cfg(test)]
mod tests;
