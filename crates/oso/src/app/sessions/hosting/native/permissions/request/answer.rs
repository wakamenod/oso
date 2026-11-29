//! A question's choices and its answer input in the app (ADR 0182, "Questions"): going to them puts
//! the choices in the line's buffer and the answer input, `*answer: NAME*`, in the composer's place,
//! over a draft too, which keeps its window's place and comes back as the input is left or the
//! question goes. Their texts are `sessions::native::request::{choices, questions}`'s.
//!
//! Must not depend on: key presses or how a frame is drawn; the answer input's commands ask, and
//! `choose` carries out.
//!
//! - The answer input is a draft of the person's, withheld from agents, with no highlighting, that
//!   wraps. While it does not show it is docked under the line, as the composer is while the input
//!   has its place: neither shows anywhere, and no list of buffers names them.
//! - The choices are written in the line's buffer, as many option rows as the window that carries
//!   the docks leaves the block 4 rows, scrolled around the mark.
//! - Point on the choices goes to the answer input: they are only shown.
//! - What the answer input held goes into the session's history of own answers as a question is
//!   answered or goes, unless it holds a secret; the next question starts with it empty.

use oso_core::buffer::{Buffer, BufferId, Mode, Replacement};
use oso_core::editor::Editor;
use oso_core::selection::SelectionSet;
use oso_core::syntax::Highlights;
use oso_core::window::{DockSlot, Scroll};

use super::{Waiting, runs};
use crate::app::App;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::app::sessions::withheld_draft;
use crate::sessions::native::request::choices::{Choices, Says, choices};
use crate::sessions::native::request::questions::{History, MAX_KEPT_TEXT};
use crate::sessions::worker::SessionKey;

/// The slot of the line's buffer the answer input is docked in while it does not show, where nothing
/// shows it, as the line's buffer shows in no window of the tree.
const PARKED: DockSlot = DockSlot::Strip;

/// What the choices are drawn as: for which state, width and room, and the first option shown.
#[derive(Debug, Default)]
pub(super) struct ChoicesDrawn {
    /// The first option that shows, kept as the mark moves.
    top: usize,
    /// What it was drawn for, and as.
    drawn: Option<((Says, usize, usize), Choices)>,
    /// What they say changed since, whatever they were drawn for.
    stale: bool,
}

impl ChoicesDrawn {
    /// What they say changed: they are drawn again.
    pub(super) fn changed(&mut self) {
        self.stale = true;
    }

    /// The rows written, and the width they were written at.
    pub(super) fn written(&self) -> Option<(usize, usize)> {
        self.drawn
            .as_ref()
            .map(|((_, width, _), choices)| (*width, choices.rows))
    }

    /// The choices' text as drawn, for end-to-end flows.
    #[cfg(feature = "dev")]
    pub(super) fn text(&self) -> Option<String> {
        self.drawn
            .as_ref()
            .map(|(_, choices)| choices.shown.text.clone())
    }

    /// Whether the choices are drawn dim, as an answer would be refused, if they are drawn.
    pub(super) fn dim(&self) -> Option<bool> {
        self.drawn.as_ref().map(|((says, _, _), _)| !says.answers)
    }

    /// Whether the choices are drawn wide enough to take an answer.
    pub(super) fn takes(&self) -> bool {
        self.drawn
            .as_ref()
            .is_some_and(|(_, choices)| choices.takes)
    }

    /// The option that shows on the choices' `row`, from 0, the title's among them.
    pub(super) fn option_at(&self, row: usize) -> Option<usize> {
        let (_, choices) = self.drawn.as_ref()?;
        let title = choices.rows.checked_sub(choices.shows)?;
        let at = row.checked_sub(title)?;
        (at < choices.shows).then_some(choices.top + at)
    }
}

/// A question's choices and answer input, while it is asked.
#[derive(Debug, Default)]
pub(super) struct Answering {
    /// Its choices, as drawn, while its answer input has the composer's place.
    pub(super) choices: ChoicesDrawn,
    /// A walk of the session's own answers, in the answer input.
    pub(super) walk: Option<super::choose::Walk>,
    /// The answer input's revision as last looked at: a change is the person typing.
    typed: Option<u64>,
    /// Where the composer's window was in the draft as the answer input took its place.
    draft: Option<Place>,
}

/// Where a draft was in its window: its cursors and its view.
pub(super) type Place = (SelectionSet, Scroll);

/// Shows `answer` in the composer's place under `transcript`, in the composer's own window, and docks
/// `composer` under `line`, where it shows nowhere. Where the window was in the draft, which
/// [`take`] puts back.
pub(super) fn give(
    editor: &mut Editor,
    (transcript, line): (BufferId, BufferId),
    composer: Option<BufferId>,
    answer: BufferId,
) -> Option<Place> {
    let window = editor.dock_window(transcript, DockSlot::Composer);
    let place = (window.and_then(|id| editor.window_by_id(id)))
        .filter(|window| Some(window.buffer()) == composer)
        .map(|window| (window.selections.clone(), window.scroll()));
    editor.set_dock(line, PARKED, None);
    editor.set_dock(transcript, DockSlot::Composer, Some(answer));
    if let Some(composer) = composer {
        editor.set_dock(line, DockSlot::Composer, Some(composer));
    }
    place
}

/// Docks `composer` in its place under `transcript` again, in the window that showed `answer`, at
/// `place`, where [`give`] found it in the draft, and docks `answer` under `line`.
pub(super) fn take(
    editor: &mut Editor,
    (transcript, line): (BufferId, BufferId),
    composer: Option<BufferId>,
    answer: BufferId,
    place: Option<Place>,
) {
    match composer {
        Some(composer) => {
            editor.set_dock(line, DockSlot::Composer, None);
            editor.set_dock(transcript, DockSlot::Composer, Some(composer));
        }
        None => editor.set_dock(transcript, DockSlot::Composer, None),
    }
    editor.set_dock(line, PARKED, Some(answer));
    // Laid out again at the answer's rows, the window may have followed the cursor elsewhere.
    let window = editor.dock_window(transcript, DockSlot::Composer);
    if let (Some(id), Some((selections, scroll))) = (window, place) {
        editor.restore_positions_in(id, selections, scroll);
    }
}

/// Whether `answer` shows in the composer's place under `transcript`.
pub(super) fn shown(editor: &Editor, transcript: BufferId, answer: BufferId) -> bool {
    let window = editor.dock_window(transcript, DockSlot::Composer);
    window
        .and_then(|id| editor.window_by_id(id))
        .map(|w| w.buffer())
        == Some(answer)
}

/// Keeps what the answer input `buffer` holds in `history`, unless a yank made it secret or it is
/// longer than a history keeps, which is measured before it is copied. Whether it did.
pub(super) fn keep(history: &mut History, buffer: &Buffer) -> bool {
    let text = buffer.text();
    if buffer.is_secret() || text.len() > MAX_KEPT_TEXT {
        return false;
    }
    history.keep(&text.to_string(), false)
}

impl App {
    /// Session `key`'s answer input, made the first time and docked under its line.
    pub(super) fn answer_buffer(&mut self, key: SessionKey) -> Option<BufferId> {
        let line = self.line_buffer(key)?;
        let native = self.hosting.natives.map.get(&key)?;
        if let Some(id) = native.answer.filter(|&id| self.editor.buffer(id).is_some()) {
            return Some(id);
        }
        let name = self.hosting.table.get(key).map_or("", |s| s.name.as_str());
        let id = withheld_draft(
            &mut self.editor,
            &format!("*answer: {name}*"),
            Mode::Answer,
            "",
        );
        self.editor.set_wraps(id, true);
        self.editor.set_dock(line, PARKED, Some(id));
        self.hosting.natives.map.get_mut(&key)?.answer = Some(id);
        Some(id)
    }

    /// The session whose answer input `buffer` is.
    pub(in crate::app::sessions::hosting::native) fn answer_session(
        &self,
        buffer: BufferId,
    ) -> Option<SessionKey> {
        (self.hosting.natives.map.iter())
            .find_map(|(key, native)| (native.answer == Some(buffer)).then_some(*key))
    }

    /// Whether session `key`'s answer input has the composer's place.
    pub(super) fn answer_input_shown(&self, key: SessionKey) -> bool {
        let native = self.hosting.natives.map.get(&key);
        native.is_some_and(|native| {
            (native.answer).is_some_and(|answer| shown(&self.editor, native.buffer, answer))
        })
    }

    /// `C-c C-j`, or point on the line, with a question shown: the choices take the line's place and
    /// the answer input the composer's, and point goes to the input. Whether it went: not while no
    /// window carries the docks.
    pub(super) fn go_to_answer_input(&mut self, key: SessionKey) -> bool {
        let shown = self.hosting.natives.permissions.asks.shown(key);
        if shown.is_none_or(|ask| ask.asking().is_none()) {
            return false;
        }
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return false;
        };
        let transcript = native.buffer;
        if carrier(&self.editor, transcript, DockSlot::Card).is_none() {
            return false;
        }
        let (Some(line), Some(answer)) = (self.line_buffer(key), self.answer_buffer(key)) else {
            return false;
        };
        if !self.answer_input_shown(key) {
            // A call's line may have had it.
            self.composer_back(key);
            let composer = self
                .hosting
                .natives
                .map
                .get(&key)
                .and_then(|n| n.composing.buffer);
            let place = give(&mut self.editor, (transcript, line), composer, answer);
            if let Some(answering) = self.hosting.natives.permissions.requests.answering(key) {
                answering.draft = place;
            }
        }
        self.draw_line(key);
        let Some(window) = self.editor.dock_window(transcript, DockSlot::Composer) else {
            return false;
        };
        self.editor.select_window(window);
        self.note_current_card();
        self.request_redraw();
        true
    }

    /// The composer has its place again from session `key`'s answer input, its draft where it was,
    /// and the line says its keys: point is where it was.
    pub(super) fn answer_back(&mut self, key: SessionKey) {
        if !self.answer_input_shown(key) {
            return;
        }
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        let (transcript, composer) = (native.buffer, native.composing.buffer);
        let (Some(line), Some(answer)) = (native.line, native.answer) else {
            return;
        };
        let selected = self.editor.tiled().0.id();
        let place = (self.hosting.natives.permissions.requests.answering(key))
            .and_then(|answering| answering.draft.take());
        take(
            &mut self.editor,
            (transcript, line),
            composer,
            answer,
            place,
        );
        // The composer's window is the one that showed the input: point that was there is in it.
        if self.editor.window_by_id(selected).is_some() {
            self.editor.select_window(selected);
        }
        if let Some(waiting) = self.hosting.natives.permissions.requests.waiting(key) {
            waiting.drawn.line = None;
            if let Some(answering) = &mut waiting.answering {
                answering.choices = ChoicesDrawn::default();
            }
        }
        self.draw_line(key);
        self.request_redraw();
    }

    /// `C-c C-o`, `C-g` on an empty input, or the question shown elsewhere: point leaves session
    /// `key`'s answer input for its composer or its transcript, which the question waits under.
    pub(super) fn leave_answer(&mut self, key: SessionKey, to_composer: bool) {
        self.answer_back(key);
        self.composer_go(key, to_composer);
        self.note_current_card();
    }

    /// What session `key`'s answer input holds goes into its history of own answers, unless it holds
    /// a secret, and the input is emptied: as its question is answered, `C-g` clears it, or its
    /// request is `closing`. One a yank made secret is as a composer that holds one: oso puts nothing
    /// in it and empties it never while its request waits, `C-x k` drops it, and as its request goes
    /// it is made anew. Whether it was emptied.
    pub(super) fn answer_input_done(&mut self, key: SessionKey, closing: bool) -> bool {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return false;
        };
        let Some(id) = native.answer else {
            return false;
        };
        let Some(buffer) = self.editor.buffer(id) else {
            return false;
        };
        let secret = buffer.is_secret();
        keep(&mut native.answers, buffer);
        if let Some(answering) = self.hosting.natives.permissions.requests.answering(key) {
            answering.walk = None;
        }
        match (secret, closing) {
            (true, true) => self.answer_input_anew(key),
            (true, false) => return false,
            (false, _) => self.clear_answer_input(key),
        }
        true
    }

    /// Empties session `key`'s answer input, with its undo, as oso emptied it: no exit counts it.
    pub(super) fn clear_answer_input(&mut self, key: SessionKey) {
        let id = (self.hosting.natives.map.get(&key)).and_then(|native| native.answer);
        let Some((id, buffer)) = id.and_then(|id| Some((id, self.editor.buffer(id)?))) else {
            return;
        };
        let len = buffer.text().len();
        if len > 0 {
            let edit = Replacement {
                range: 0..len,
                text: "",
            };
            let _ = self.editor.apply_edits(id, &[edit]);
        }
        if let Some(buffer) = self.editor.buffer_mut(id) {
            let now = buffer.content_id();
            buffer.mark_saved(now);
        }
    }

    /// Session `key`'s answer input, which a yank made secret, goes, and a new one takes its place:
    /// what is typed there next is no secret's.
    fn answer_input_anew(&mut self, key: SessionKey) {
        let Some(old) = self.hosting.natives.map.get(&key).and_then(|n| n.answer) else {
            return;
        };
        let answering = self.answer_input_shown(key);
        let was_in = self.editor.tiled().0.buffer() == old;
        self.answer_back(key);
        if let Some(line) = self.hosting.natives.map.get(&key).and_then(|n| n.line) {
            self.editor.set_dock(line, PARKED, None);
        }
        self.clear_answer_input(key);
        self.editor.kill_buffer(old);
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.answer = None;
        }
        let _ = self.answer_buffer(key);
        if answering && was_in {
            self.go_to_answer_input(key);
        }
    }

    /// After each event, with a question shown: point on its line goes to its answer input, which is
    /// where its choices are taken; a press on an option's row moves the mark there, and answers
    /// nothing.
    pub(super) fn line_goes_to_answer(&mut self, key: SessionKey) {
        let shown = self.hosting.natives.permissions.asks.shown(key);
        if shown.is_none_or(|ask| ask.asking().is_none()) {
            return;
        }
        let (window, _) = self.editor.tiled();
        let line = self.hosting.natives.map.get(&key).and_then(|n| n.line);
        if line != Some(window.buffer()) {
            return;
        }
        let row = (self.editor.buffer(window.buffer())).map(|buffer| {
            buffer
                .text()
                .offset_to_point(window.selections.primary().cursor)
                .row
        });
        let clicked = (self.hosting.natives.permissions.requests.answering(key))
            .and_then(|answering| answering.choices.option_at(row?));
        let answering = self.answer_input_shown(key);
        if !self.go_to_answer_input(key) {
            return;
        }
        if let (true, Some(option)) = (answering, clicked) {
            self.mark_option(key, option);
        }
    }

    /// After each event, with a question shown: text the person typed in its answer input puts the
    /// mark there; one put back by a walk of the history, or emptied by oso, is noted too.
    pub(super) fn note_answer_typed(&mut self, key: SessionKey) {
        let answer = self
            .hosting
            .natives
            .map
            .get(&key)
            .and_then(|native| native.answer);
        let Some(buffer) = answer.and_then(|id| self.editor.buffer(id)) else {
            return;
        };
        let (revision, empty) = (buffer.revision(), buffer.text().is_empty());
        let Some(answering) = self.hosting.natives.permissions.requests.answering(key) else {
            return;
        };
        let before = answering.typed.replace(revision);
        if before.is_some_and(|before| before != revision) && !empty {
            self.typed_in_answer(key);
        }
        // Whether it holds text is in what the choices are drawn for: drawn again only if that
        // changed, not at each key.
        if before != Some(revision) {
            self.draw_line(key);
        }
    }

    /// Writes session `key`'s choices in its line's buffer, if they say another thing than as drawn
    /// last.
    pub(super) fn draw_choices(&mut self, key: SessionKey, line: BufferId) {
        let says = self.choices_say(key);
        let width = self.line_width(key);
        let room = self.choices_room(key);
        let permissions = &mut self.hosting.natives.permissions;
        let Some(asking) = permissions.asks.shown(key).and_then(|ask| ask.asking()) else {
            return;
        };
        let answering = permissions.requests.answering(key);
        let Some(drawn_choices) = answering.map(|answering| &mut answering.choices) else {
            return;
        };
        let before = drawn_choices.drawn.as_ref().map(|(at, _)| *at);
        // Out of sight it keeps the width and the room it had.
        let width = (width.or(before.map(|(_, width, _)| width)))
            .unwrap_or(super::super::card::UNSHOWN_WIDTH);
        let room = room.or(before.map(|(_, _, room)| room)).unwrap_or(1);
        let at = (says, width, room);
        if !drawn_choices.stale && before == Some(at) {
            return;
        }
        let shown = choices(asking.questions(), says, drawn_choices.top, width, room);
        drawn_choices.stale = false;
        drawn_choices.top = shown.top;
        let same = (drawn_choices.drawn.as_ref()).is_some_and(|(_, before)| *before == shown);
        let lit = (self.editor.buffer(line)).is_some_and(|b| b.highlights().is_some());
        let kept = &drawn_choices.drawn.insert((at, shown)).1;
        if same && lit {
            return;
        }
        let text = &kept.shown;
        self.editor.set_internal_text(line, &text.text);
        let mut highlights = Highlights::new(text.text.len());
        highlights.replace(0..text.text.len(), runs(text));
        let _ = self.editor.set_internal_highlights(line, highlights);
        self.request_redraw();
    }

    /// What session `key`'s choices say now: whether the next key would be taken, and whether the
    /// answer input holds text.
    fn choices_say(&self, key: SessionKey) -> Says {
        let native = self.hosting.natives.map.get(&key);
        let answer = native.and_then(|native| native.answer);
        let text = (answer.and_then(|id| self.editor.buffer(id)))
            .is_some_and(|buffer| !buffer.text().is_empty());
        let answers = answer.is_some_and(|answer| {
            let pressed =
                super::gate::Pressed::next(self.person_typed_at(), std::time::Instant::now());
            (self.question_refusal(key, answer, pressed, super::gate::Gives::Take)).is_none()
        });
        Says { answers, text }
    }

    /// The rows session `key`'s choices may take of the window that carries its docks, the block
    /// keeping 4: `None` while no window carries them.
    fn choices_room(&self, key: SessionKey) -> Option<usize> {
        let native = self.hosting.natives.map.get(&key)?;
        let (id, regions) = carrier(&self.editor, native.buffer, DockSlot::Card)?;
        let rows = (self.hosting.natives.permissions.requests.of(key))
            .and_then(Waiting::choices)
            .and_then(ChoicesDrawn::written)
            .map_or(0, |(_, rows)| rows);
        let room = super::super::card::room_of(&self.editor, native.buffer, (id, regions), rows);
        Some(room.max(1))
    }
}

#[cfg(test)]
#[path = "answer_tests.rs"]
mod tests;
