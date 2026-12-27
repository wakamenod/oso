//! The keys of a call's questions' float carried out (ADR 0310, "Keys"): `C-n` and `C-p` move the
//! mark across every option and `Other` row, `M-n` and `M-p` jump between questions, `RET` and
//! `SPC` take or toggle the option at the mark, open `Other`'s prompt or send, a digit picks an
//! option of the question at the mark, `C-c C-c` sends every answer, `C-c C-k` declines, `C-v` and
//! `M-v` scroll, and `q` and `C-g` hide the float.
//!
//! Must not depend on: key presses or how a frame is drawn; the commands ask, and this carries out.
//!
//! - Picks are free, but a digit picks nothing before a frame showed the float, or from a macro. One
//!   that changes the picks is no wait for the send after it (the author, 2026-12-25).
//!   The send is the one gated act, and where a pick sends, in a call of one single-choice
//!   question, the pick is: one refused there picks nothing (`gate`).
//! - `RET`, `SPC` and a digit take nothing that is out of the float's view: they bring it back into
//!   view, the mark on it, and the next one takes it (ADR 0353).
//! - The send waits until every question has an answer and was read.
//! - The transcript shows the rows of the option at the mark, as the mark moves.
//! - `Other`'s words are read in a prompt of their own, whose history `M-p` walks; one a yank made
//!   secret is refused, and so are words over [`MAX_OWN`] bytes.

use oso_core::buffer::BufferId;
use oso_core::editor::NativeAction;
use oso_core::minibuffer::Kind;

use super::gate::Gives;
use crate::app::App;
use crate::app::sessions::hosting::native::permissions::answer::{
    Answer, BY_THE_PERSON, By, Writing,
};
use crate::channel::protocol::permission;
use crate::commands::agent_sessions::OWN_TEXT;
use crate::sessions::driver::Driver;
use crate::sessions::native::request::float::named;
use crate::sessions::native::request::picks::{Picks, Spot, Step};
use crate::sessions::worker::SessionKey;

/// The most bytes of an own answer, as of a plan's edit: what the bridge carries whole.
const MAX_OWN: usize = 64 << 10;

/// What the CLI is told as the person declines the questions.
const DECLINED: &str = "The person declined to answer in oso.";

/// On the row of questions declined on opencode, whose turn a decline ends.
const ENDED: &str = "Declined: opencode ended its turn.";

/// The history of own answers, which `M-p` walks in `Other`'s prompt.
const OWN_HISTORY: &str = "native-question-answer";

/// What an own answer too long to keep says.
const LONG: &str = "The answer is over 64 KiB: write a shorter one";

/// What a key says that took nothing, as what it would take was out of view.
const OUT_OF_VIEW: &str = "Not taken: it was out of view";

/// Whether an own answer, `text`, is within [`MAX_OWN`] as JSON too, as it goes: four of them and
/// their questions stay within a line the sessions' socket carries, escaped again.
fn fits(text: &str) -> bool {
    text.len() <= MAX_OWN && permission::within(&serde_json::Value::from(text), MAX_OWN)
}

/// The answer that `picks` make, once each question has one.
fn answers(picks: &Picks) -> Option<Answer> {
    Some(Answer::Answers(picks.answered()?, picks.given()?))
}

impl App {
    /// A key of session `key`'s questions' float, `buffer`: `action`. Whether it was one of the
    /// float's.
    pub(in crate::app::sessions::hosting::native) fn questions_key(
        &mut self,
        key: SessionKey,
        buffer: BufferId,
        action: NativeAction,
    ) -> bool {
        let its = matches!(
            action,
            NativeAction::Choice(_)
                | NativeAction::Question(_)
                | NativeAction::Take
                | NativeAction::Pick(_)
                | NativeAction::Send
                | NativeAction::Deny
                | NativeAction::Transcript
                | NativeAction::ReadOn(_)
        );
        if !its {
            return false;
        }
        if !self.asks_question(key) {
            self.hide_questions(key);
            self.editor.message("No question waits for you here");
            return true;
        }
        match action {
            NativeAction::Choice(by) => self.move_mark(key, by, false),
            NativeAction::Question(by) => self.move_mark(key, by, true),
            NativeAction::Take => self.take_at_mark(key, buffer),
            NativeAction::Pick(number) => self.pick_number(key, buffer, number),
            NativeAction::Send => self.send_questions(key, buffer),
            NativeAction::Deny => {
                if self.question_admits(key, buffer, Gives::Send).is_some() {
                    let row = match self.hosting.natives.driver(key) {
                        Some(Driver::Opencode) => ENDED,
                        _ => BY_THE_PERSON,
                    };
                    let denied = Answer::Deny(DECLINED.to_owned(), row.to_owned(), By::Person);
                    self.answer_request(key, denied);
                }
            }
            NativeAction::Transcript => self.hide_questions(key),
            NativeAction::ReadOn(pages) => self.scroll_questions(pages),
            _ => {}
        }
        self.request_redraw();
        true
    }

    /// Session `key`'s picks, to change.
    pub(super) fn picks_mut(&mut self, key: SessionKey) -> Option<&mut Picks> {
        let asks = &mut self.hosting.natives.permissions.asks;
        Some(asks.shown_mut(key)?.asking_mut()?.picks_mut())
    }

    /// Session `key`'s picks.
    fn picks(&self, key: SessionKey) -> Option<&Picks> {
        Some(
            self.hosting
                .natives
                .permissions
                .asks
                .shown(key)?
                .asking()?
                .picks(),
        )
    }

    /// `C-n` and `C-p`, or with `questions` `M-n` and `M-p`: the mark `by` rows or questions on,
    /// back if negative.
    fn move_mark(&mut self, key: SessionKey, by: isize, questions: bool) {
        let Some(picks) = self.picks_mut(key) else {
            return;
        };
        let moved = match questions {
            true => picks.jump(by),
            false => picks.move_spot(by),
        };
        if !moved {
            let edge = match (questions, by < 0) {
                (true, true) => "At the first question",
                (true, false) => "At the last question",
                (false, true) => "At the first option",
                (false, false) => "At the last row",
            };
            return self.editor.message(edge);
        }
        match questions {
            true => self.draw_question(key),
            false => self.draw_questions(key),
        }
    }

    /// The picks of session `key` changed: the float is written again.
    fn picks_changed(&mut self, key: SessionKey) {
        if let Some(floated) = self.hosting.natives.permissions.requests.floated(key) {
            floated.write_again();
        }
        self.draw_questions(key);
    }

    /// `RET` or `SPC` at session `key`'s mark: an option taken or toggled, `Other`'s prompt, or the
    /// send. In a call of one single-choice question, an option's pick sends, as one gated act. With the
    /// mark out of view it comes back into view, and that is all.
    fn take_at_mark(&mut self, key: SessionKey, buffer: BufferId) {
        let Some(mut trial) = self.picks(key).cloned() else {
            return;
        };
        if self.question_out_of_view(key, trial.spot()) {
            return self.bring_back(key, trial.spot());
        }
        match trial.take() {
            Step::Sends => self.pick_and_send(key, buffer, trial),
            Step::Other(question) => self.ask_own(key, question),
            Step::Send => self.send_questions(key, buffer),
            Step::Taken | Step::Toggled => self.keep_picks(key, trial),
            Step::NoOption(_) | Step::Nothing => {}
        }
    }

    /// A digit, `number` from 1, in session `key`'s float: that option of the question at the mark,
    /// as `RET` on it. Nothing before a frame showed the float, nor from a macro. One out of view comes
    /// into view, the mark on it, and is not picked.
    fn pick_number(&mut self, key: SessionKey, buffer: BufferId, number: usize) {
        let Some(mut trial) = self.picks(key).cloned() else {
            return;
        };
        match trial.pick(number) {
            Step::NoOption(number) => self.editor.message(format!("No option {number}")),
            Step::Nothing => self.editor.message("Go to a question first: C-n moves"),
            _ if self.question_out_of_view(key, trial.spot()) => {
                if self.question_admits(key, buffer, Gives::Pick).is_some() {
                    self.bring_back(key, trial.spot());
                }
            }
            Step::Sends => self.pick_and_send(key, buffer, trial),
            _ => {
                if self.question_admits(key, buffer, Gives::Pick).is_some() {
                    self.keep_picks(key, trial);
                }
            }
        }
    }

    /// The mark of session `key`'s questions goes to `spot`, which was out of the float's view, and that
    /// comes into view: the key took nothing, as the person did not see what it would take.
    fn bring_back(&mut self, key: SessionKey, spot: Spot) {
        if let Some(picks) = self.picks_mut(key) {
            picks.mark(spot);
        }
        self.draw_questions(key);
        self.editor.message(OUT_OF_VIEW);
    }

    /// The picks of session `key` become `picks`.
    fn keep_picks(&mut self, key: SessionKey, picks: Picks) {
        if let Some(kept) = self.picks_mut(key) {
            *kept = picks;
        }
        self.picks_changed(key);
    }

    /// A pick that sends, of a call of one single-choice question: `picks` are kept and sent, if
    /// the gate admits the key and the question was read; else nothing is picked.
    fn pick_and_send(&mut self, key: SessionKey, buffer: BufferId, picks: Picks) {
        if !self.questions_read(key) {
            return;
        }
        if self.question_admits(key, buffer, Gives::Send).is_none() {
            return;
        }
        if let Some(answers) = answers(&picks) {
            self.answer_request(key, answers);
        }
    }

    /// `C-c C-c`, or `RET` on `Send`: every answer goes in the call's one reply, once each question
    /// has one and was read, if the gate admits the key.
    fn send_questions(&mut self, key: SessionKey, buffer: BufferId) {
        let Some(picks) = self.picks(key) else {
            return;
        };
        if let Some(question) = picks.unanswered() {
            let name = picks.asked().get(question).map(named).unwrap_or_default();
            if let Some(picks) = self.picks_mut(key) {
                picks.go_to(question);
            }
            self.draw_question(key);
            return self
                .editor
                .message(format!("Not sent: \"{name}\" has no answer yet"));
        }
        if !self.questions_read(key) {
            return;
        }
        if self.question_admits(key, buffer, Gives::Send).is_none() {
            return;
        }
        if let Some(answers) = self.picks(key).and_then(answers) {
            self.answer_request(key, answers);
        }
    }

    /// Whether each of session `key`'s questions was read in the float; else it shows the first
    /// that was not, and the echo area says so.
    fn questions_read(&mut self, key: SessionKey) -> bool {
        let count = self.picks(key).map_or(0, |picks| picks.asked().len());
        let waiting = self.hosting.natives.permissions.requests.of(key);
        let unread = waiting
            .and_then(|w| w.floated.as_ref())
            .map(|f| f.unread(count));
        let Some(Some(question)) = unread else {
            return unread.is_some();
        };
        if let Some(picks) = self.picks_mut(key) {
            picks.go_to(question);
        }
        self.draw_question(key);
        self.editor
            .message("Not sent: scroll to read every question first");
        false
    }

    /// `RET` on `Other` of session `key`'s `question`: a prompt reads the person's own words for
    /// it, holding those given before.
    fn ask_own(&mut self, key: SessionKey, question: usize) {
        let Some(picks) = self.picks(key) else {
            return;
        };
        let Some(asked) = picks.asked().get(question) else {
            return;
        };
        let label = format!("Your answer to \"{}\": ", named(asked));
        let own = picks.own(question).map(str::to_owned);
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some(of) = shown.map(|ask| ask.call.tool_use_id.clone()) else {
            return;
        };
        let kind = Kind::Text {
            history: Some(OWN_HISTORY),
        };
        let opened = (self.dispatcher).read_for_host(&mut self.editor, OWN_TEXT, |editor| {
            editor.open_prompt(label, kind)
        });
        let Some(prompt) = opened else {
            return self.editor.message("Cannot ask for your answer now");
        };
        if let Some(own) = own {
            self.editor.fill_prompt(prompt, own);
        }
        self.hosting.natives.permissions.writing = Some((Writing::Own(key, question), of));
        self.request_redraw();
    }

    /// The person's own words, `text`, for session `key`'s `question`: they stand in for a
    /// single-choice question's pick and follow a multi one's picks, and blank ones take its own
    /// answer away.
    pub(in crate::app::sessions::hosting::native::permissions) fn own_written(
        &mut self,
        key: SessionKey,
        question: usize,
        text: &str,
    ) {
        if !fits(text) {
            return self.editor.message(LONG);
        }
        let Some(picks) = self.picks_mut(key) else {
            return;
        };
        if !picks.set_own(question, text) {
            return;
        }
        let one = picks.sends_on_pick();
        self.picks_changed(key);
        if one {
            self.editor.message("C-c C-c sends your answer");
        }
    }
}
