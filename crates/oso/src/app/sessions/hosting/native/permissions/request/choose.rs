//! The keys of a question's answer input carried out (ADR 0182, "Questions"): `C-n` and `C-p` move
//! the mark, and the transcript shows that option's rows; `RET` takes the marked option once it and
//! the question were read, or gives those `TAB` marked; `C-c C-c` gives the input's text once the
//! question was read; `C-g` clears it, then leaves; `C-c C-k` declines; `M-p` and `M-n` walk the own
//! answers given before.
//!
//! Must not depend on: key presses or how a frame is drawn; the commands ask, and this carries out.
//!
//! - Every answer passes `gate`, and is of the question that is shown then: what point is on is not
//!   looked at.
//! - What a question's block shows is read where the mark's option's rows and the question's were:
//!   the choices' rows show only the first line of each.
//! - An own answer is refused while it holds a secret, and over [`MAX_OWN`] bytes.

use oso_core::buffer::{BufferId, Replacement};
use oso_core::editor::NativeAction;
use oso_core::motion::move_lines;

use super::gate::Gives;
use super::keys::At;
use crate::app::App;
use crate::app::sessions::hosting::native::permissions::card::{Answer, BY_THE_PERSON, By};
use crate::channel::protocol::permission;
use crate::sessions::native::request::questions::{Mark, Step, Walked};
use crate::sessions::worker::SessionKey;

/// The most bytes of an own answer, as of a plan's edit: what the bridge carries whole.
pub(super) const MAX_OWN: usize = 64 << 10;

/// What the CLI is told as the person declines the questions.
const DECLINED: &str = "The person declined to answer in oso.";

/// Where a walk of a session's own answers is: how far back, and what the input held before it.
#[derive(Debug, Clone)]
pub(super) struct Walk {
    back: usize,
    before: String,
    /// The input's revision as the walk put its text in: one changed since ends the walk.
    revision: u64,
}

/// What an answer input that a yank made secret says, as a composer that holds one does.
const SECRET: &str = "The answer holds secret text, which is not sent: C-x k drops it";

/// Why an own answer of `len` bytes, of a buffer that is `secret` or not, is not given, if it is
/// not: asked before its text is copied.
pub(super) fn own_refused(len: usize, secret: bool) -> Option<&'static str> {
    if secret {
        return Some(SECRET);
    }
    (len > MAX_OWN).then_some(LONG)
}

/// Whether an own answer, `text`, is within [`MAX_OWN`] as JSON too, as it goes: four of them and
/// their questions stay within a line the sessions' socket carries, escaped again.
pub(super) fn fits(text: &str) -> bool {
    permission::within(&serde_json::Value::from(text), MAX_OWN)
}

/// What an own answer too long to give says.
const LONG: &str = "The answer is over 64 KiB: write a shorter one";

impl App {
    /// A key of session `key`'s answer input, `answer`: `action`. Whether it was one of the input's.
    pub(in crate::app::sessions::hosting::native) fn answer_key(
        &mut self,
        key: SessionKey,
        answer: BufferId,
        action: NativeAction,
    ) -> bool {
        let its = matches!(
            action,
            NativeAction::Choice(_)
                | NativeAction::Mark
                | NativeAction::Take
                | NativeAction::Pick(_)
                | NativeAction::Send
                | NativeAction::Cancel
                | NativeAction::Deny
                | NativeAction::History(_)
                | NativeAction::Transcript
                | NativeAction::Compose
                | NativeAction::ReadOn(_)
        );
        if !its {
            return false;
        }
        let shown = self.hosting.natives.permissions.asks.shown(key);
        if shown.is_none_or(|ask| ask.asking().is_none()) {
            if matches!(action, NativeAction::Transcript | NativeAction::Compose) {
                self.answer_back(key);
                self.composer_go(key, action == NativeAction::Compose);
            } else {
                self.editor.message("No question waits for you here");
            }
            return true;
        }
        match action {
            NativeAction::Choice(by) => self.choice(key, answer, by),
            NativeAction::Mark => self.mark_marked(key, answer),
            NativeAction::Take => self.take_marked(key, answer),
            NativeAction::Pick(number) => self.pick_option(key, answer, number),
            NativeAction::Send => self.give_own(key, answer),
            NativeAction::Cancel => self.clear_or_leave(key, answer),
            NativeAction::Deny => {
                if self.question_admits(key, answer, Gives::Take).is_some() {
                    let denied =
                        Answer::Deny(DECLINED.to_owned(), BY_THE_PERSON.to_owned(), By::Person);
                    self.answer_card(key, denied);
                }
            }
            NativeAction::History(count) => self.walk_answers(key, answer, count),
            NativeAction::Transcript => self.leave_answer(key, false),
            NativeAction::Compose => self.leave_answer(key, true),
            NativeAction::ReadOn(pages) => self.read_on(key, pages),
            _ => {}
        }
        self.request_redraw();
        true
    }

    /// `C-n` and `C-p`: the mark `by` options on, back if negative, and the transcript shows its rows;
    /// in an answer of several lines, a line, and to the options from its first.
    fn choice(&mut self, key: SessionKey, answer: BufferId, by: isize) {
        let on_input = self.question_mark(key) == Some(Mark::Input);
        if on_input && self.moves_in_answer(answer, by) {
            return;
        }
        let asks = &mut self.hosting.natives.permissions.asks;
        let Some(asking) = asks.shown_mut(key).and_then(|ask| ask.asking_mut()) else {
            return;
        };
        let moved = asking.step(|questions| match questions.move_mark(by) {
            true => Step::Toggled,
            false => Step::Nothing,
        });
        if moved == Step::Nothing {
            let way = if by < 0 {
                "first option"
            } else {
                "answer input"
            };
            return self.editor.message(format!("At the {way}"));
        }
        self.choices_changed(key);
        self.show_marked(key);
    }

    /// Point moves `by` lines in the answer input, if it holds several and point is not at the line it
    /// would go past. Whether it moved.
    fn moves_in_answer(&mut self, answer: BufferId, by: isize) -> bool {
        if self.editor.window().buffer() != answer {
            return false;
        }
        let widths = self.editor.cell_widths();
        let (window, buffer) = self.editor.current_mut();
        let display = buffer.display();
        // Rows as `move_lines` moves by: a long line that wraps is several.
        let rows = display.row_count();
        let row = display
            .offset_to_display_point(window.selections.primary().cursor)
            .row;
        let past = match by < 0 {
            true => row == 0,
            false => row + 1 >= rows,
        };
        if rows < 2 || past {
            return false;
        }
        let _ = window
            .selections
            .update(|selection| move_lines(&display, selection, by, widths));
        self.editor.follow_cursor();
        true
    }

    /// A press on the choices' row of option `index`: the mark goes there, and nothing is answered.
    pub(super) fn mark_option(&mut self, key: SessionKey, index: usize) {
        let asks = &mut self.hosting.natives.permissions.asks;
        let Some(asking) = asks.shown_mut(key).and_then(|ask| ask.asking_mut()) else {
            return;
        };
        let at = match asking.questions().mark() {
            Mark::Option(at) => at,
            Mark::Input => asking.questions().current().map_or(0, |a| a.options.len()),
        };
        let by = isize::try_from(index).unwrap_or(0) - isize::try_from(at).unwrap_or(0);
        asking.step(|questions| {
            questions.move_mark(by);
            Step::Toggled
        });
        self.choices_changed(key);
        self.show_marked(key);
    }

    /// Where session `key`'s question's mark is, if a question is shown.
    fn question_mark(&self, key: SessionKey) -> Option<Mark> {
        let shown = self.hosting.natives.permissions.asks.shown(key)?;
        Some(shown.asking()?.questions().mark())
    }

    /// The transcript shows the rows of the option session `key`'s mark is on, unless they are in view.
    fn show_marked(&mut self, key: SessionKey) {
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some(asking) = shown.and_then(|ask| ask.asking()) else {
            return;
        };
        let request = asking.request();
        let (Mark::Option(at), Some(places)) = (asking.questions().mark(), request.block.asked())
        else {
            return;
        };
        let Some(rows) = places.options.get(at).cloned() else {
            return;
        };
        if !request.reading.in_view(rows.clone()) {
            self.show_in_block(key, At::Body(rows.start));
        }
    }

    /// The choices are drawn again, as the mark or what is marked changed.
    pub(super) fn choices_changed(&mut self, key: SessionKey) {
        if let Some(answering) = self.hosting.natives.permissions.requests.answering(key) {
            answering.choices.changed();
        }
        self.draw_line(key);
    }

    /// Whether session `key`'s question and the options `of` were read, as of a key pressed now: the
    /// echo area says what was not.
    fn read_for_answer(&mut self, key: SessionKey, of: &[usize], at: std::time::Instant) -> bool {
        self.look_at_request(key, at);
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some(request) = shown.and_then(|ask| ask.request()) else {
            return false;
        };
        let Some(places) = request.block.asked() else {
            return false;
        };
        let reading = &request.reading;
        if !reading.read(places.question.clone()) {
            self.show_in_block(key, At::Title);
            self.editor
                .message("Not answered: read the question first, here it is");
            return false;
        }
        let unread = (of.iter())
            .find(|&&at| (places.options.get(at)).is_none_or(|rows| !reading.read(rows.clone())));
        if let Some(&at) = unread {
            if let Some(rows) = places.options.get(at) {
                self.show_in_block(key, At::Body(rows.start));
            }
            self.editor.message(format!(
                "Not answered: option {} was not read yet, here it is",
                at + 1
            ));
            return false;
        }
        true
    }

    /// `TAB`: marks or unmarks the option the mark is on of a question that takes several, once it was
    /// read.
    fn mark_marked(&mut self, key: SessionKey, answer: BufferId) {
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some(questions) = shown.and_then(|ask| ask.asking()).map(|a| a.questions()) else {
            return;
        };
        let Mark::Option(at) = questions.mark() else {
            return self.editor.message("TAB marks an option: C-p goes to them");
        };
        if questions.current().is_none_or(|asked| !asked.multi) {
            return self
                .editor
                .message("This question takes one option: RET takes it");
        }
        let Some(pressed) = self.question_admits(key, answer, Gives::Take) else {
            return;
        };
        if !self.read_for_answer(key, &[at], pressed.at) {
            return;
        }
        let asks = &mut self.hosting.natives.permissions.asks;
        if let Some(asking) = asks.shown_mut(key).and_then(|ask| ask.asking_mut()) {
            asking.step(|questions| questions.toggle());
        }
        self.choices_changed(key);
    }

    /// `RET`: takes the option the mark is on, or gives those marked, once they and the question were
    /// read; on the input, a line break.
    fn take_marked(&mut self, key: SessionKey, answer: BufferId) {
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some(questions) = shown.and_then(|ask| ask.asking()).map(|a| a.questions()) else {
            return;
        };
        let Mark::Option(at) = questions.mark() else {
            return self.answer_line_break(answer);
        };
        let multi = questions.current().is_some_and(|asked| asked.multi);
        let marked: Vec<usize> = match multi {
            true => (0..questions.current().map_or(0, |a| a.options.len()))
                .filter(|&option| questions.marked(option))
                .collect(),
            false => vec![at],
        };
        if marked.is_empty() {
            return self
                .editor
                .message("None is marked: TAB marks an option, or RET on one alone takes it");
        }
        let Some(pressed) = self.question_admits(key, answer, Gives::Take) else {
            return;
        };
        if !self.read_for_answer(key, &marked, pressed.at) {
            return;
        }
        self.step_question(key, |questions| questions.take());
    }

    /// A digit with nothing typed in the answer input: option `number`, from 1, is picked, as the mark
    /// on it and `RET` would take it, or `TAB` mark it in a question that takes several (ADR 0315).
    fn pick_option(&mut self, key: SessionKey, answer: BufferId, number: usize) {
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some(questions) = shown.and_then(|ask| ask.asking()).map(|a| a.questions()) else {
            return;
        };
        let Some(asked) = questions.current() else {
            return;
        };
        let multi = asked.multi;
        if !(1..=asked.options.len()).contains(&number) {
            return self.editor.message(format!("No option {number} here"));
        }
        self.mark_option(key, number - 1);
        match multi {
            true => self.mark_marked(key, answer),
            false => self.take_marked(key, answer),
        }
    }

    /// `RET` on the answer input: a line break there.
    fn answer_line_break(&mut self, answer: BufferId) {
        if self.editor.window().buffer() != answer {
            return;
        }
        if let Err(why) = self.editor.newline("\n", 1, false, MAX_OWN) {
            self.editor.message(why.to_string());
        }
    }

    /// `C-c C-c`: gives the input's text, the person's own words, once the question was read; none
    /// while the mark is on an option.
    fn give_own(&mut self, key: SessionKey, answer: BufferId) {
        if self.question_mark(key) != Some(Mark::Input) {
            return self
                .editor
                .message("C-c C-c gives your own words: type them, or C-n to the input");
        }
        let Some(buffer) = self.editor.buffer(answer) else {
            return;
        };
        if let Some(why) = own_refused(buffer.text().len(), buffer.is_secret()) {
            return self.editor.message(why);
        }
        let text = buffer.text().to_string();
        if text.trim().is_empty() {
            return self
                .editor
                .message("Nothing written: type your answer first");
        }
        // As JSON too, as it goes: four of them and their questions stay within a line the
        // sessions' socket carries, escaped.
        if !fits(&text) {
            return self.editor.message(LONG);
        }
        let Some(pressed) = self.question_admits(key, answer, Gives::Own) else {
            return;
        };
        if !self.read_for_answer(key, &[], pressed.at) {
            return;
        }
        self.step_question(key, |questions| questions.give(&text));
    }

    /// Carries `step` out on session `key`'s questions: the next one's block and choices show, or
    /// every answer goes.
    fn step_question(
        &mut self,
        key: SessionKey,
        step: impl FnOnce(&mut crate::sessions::native::request::questions::Questions) -> Step,
    ) {
        let asks = &mut self.hosting.natives.permissions.asks;
        let Some(asking) = asks.shown_mut(key).and_then(|ask| ask.asking_mut()) else {
            return;
        };
        let step = asking.step(step);
        let answers = match step {
            Step::Done => asking.questions().answered(),
            _ => None,
        };
        match step {
            // Its request closing keeps what the input held.
            Step::Done => self.answer_card(key, Answer::Answers(answers.unwrap_or_default())),
            Step::Next => {
                self.answer_input_done(key, false);
                self.next_question(key);
            }
            Step::Toggled => self.choices_changed(key),
            Step::Unmarked => self.editor.message("None is marked"),
            Step::Blank => self.editor.message("Nothing written"),
            Step::Nothing => self.editor.message("No such option"),
        }
    }

    /// `C-g`: the input's text goes into the history and is cleared; empty, point leaves for the
    /// transcript.
    fn clear_or_leave(&mut self, key: SessionKey, answer: BufferId) {
        let empty = (self.editor.buffer(answer)).is_none_or(|buffer| buffer.text().is_empty());
        if empty {
            return self.leave_answer(key, false);
        }
        if !self.answer_input_done(key, false) {
            return self.editor.message(SECRET);
        }
        let asks = &mut self.hosting.natives.permissions.asks;
        if let Some(asking) = asks.shown_mut(key).and_then(|ask| ask.asking_mut()) {
            asking.step(|questions| {
                questions.mark_input();
                Step::Toggled
            });
        }
        self.choices_changed(key);
        self.editor
            .message("Cleared: M-p brings it back, C-g again goes to the transcript");
    }

    /// `M-p` and `M-n`: the own answer `count` back from the one shown, in the input, from session
    /// `key`'s history; past the newest, what the input held before.
    fn walk_answers(&mut self, key: SessionKey, answer: BufferId, count: isize) {
        let Some(buffer) = self.editor.buffer(answer) else {
            return;
        };
        // oso puts no text in one that holds a secret, as in a composer.
        if buffer.is_secret() {
            return self.editor.message(SECRET);
        }
        let revision = buffer.revision();
        // What the input holds is copied once, as a walk starts.
        let walking = (self.hosting.natives.permissions.requests.of(key))
            .and_then(|waiting| waiting.answering.as_ref()?.walk.as_ref())
            .is_some_and(|walk| walk.revision == revision);
        let text = match walking {
            true => String::new(),
            false => buffer.text().to_string(),
        };
        let requests = &mut self.hosting.natives.permissions.requests;
        let Some(answering) = requests.answering(key) else {
            return;
        };
        // A walk whose text the person changed is over.
        if (answering.walk.as_ref()).is_some_and(|walk| walk.revision != revision) {
            answering.walk = None;
        }
        let from = answering.walk.as_ref().map(|walk| walk.back);
        let Some(history) = self.hosting.natives.map.get(&key).map(|n| &n.answers) else {
            return;
        };
        let put = match history.walk(from, count) {
            Walked::Edge(why) => return self.editor.message(why),
            Walked::To(back) => {
                let Some(put) = history.back(back).map(str::to_owned) else {
                    return;
                };
                let Some(answering) = self.hosting.natives.permissions.requests.answering(key)
                else {
                    return;
                };
                let before = answering.walk.take().map_or(text, |walk| walk.before);
                answering.walk = Some(Walk {
                    back,
                    before,
                    revision: 0,
                });
                put
            }
            Walked::Before => {
                let Some(answering) = self.hosting.natives.permissions.requests.answering(key)
                else {
                    return;
                };
                answering.walk.take().map_or(text, |walk| walk.before)
            }
        };
        let len = self.editor.buffer(answer).map_or(0, |b| b.text().len());
        let edit = Replacement {
            range: 0..len,
            text: &put,
        };
        let _ = self.editor.apply_edits(answer, &[edit]);
        let revision = self.editor.buffer(answer).map(|b| b.revision());
        let walking = self.hosting.natives.permissions.requests.answering(key);
        if let (Some(walk), Some(revision)) = (walking.and_then(|a| a.walk.as_mut()), revision) {
            walk.revision = revision;
        }
        let asks = &mut self.hosting.natives.permissions.asks;
        if let Some(asking) = asks.shown_mut(key).and_then(|ask| ask.asking_mut()) {
            asking.step(|questions| {
                questions.mark_input();
                Step::Toggled
            });
        }
        self.choices_changed(key);
    }

    /// The person typed text in session `key`'s answer input, `answer`: the mark goes to it, and the
    /// options dim.
    pub(super) fn typed_in_answer(&mut self, key: SessionKey) {
        let asks = &mut self.hosting.natives.permissions.asks;
        let Some(asking) = asks.shown_mut(key).and_then(|ask| ask.asking_mut()) else {
            return;
        };
        let mut moved = false;
        asking.step(|questions| {
            moved = questions.mark_input();
            Step::Toggled
        });
        if moved {
            self.choices_changed(key);
        }
    }
}
