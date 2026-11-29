//! A native session's card in the app (ADR 0165, step 2e-2, the author's (a) on Q1
//! to Q4): `*card: NAME*`, docked between the session's transcript and its composer while
//! questions or a plan of the session wait for the person, and gone once answered. Another call is
//! `request`'s (ADR 0182), and both are answered here. The card's text is
//! `sessions::native::card`'s; this docks it at its window's width, moves point to it, carries
//! out its keys and answers the session's bridge.
//!
//! Must not depend on: key presses or how a frame is drawn; the card's commands ask, and this
//! carries out.
//!
//! - The card is the only place its call is asked (Q1 (a)): elsewhere the session's `needs
//!   input` leads there, as a terminal's dialog does.
//! - Point moves to it as it appears, while the person is in that session's transcript or its
//!   empty composer and in the middle of nothing, or after [`QUIET`] with no key once that
//!   holds (`focus`, ADR 0180).
//! - Its answers (`y`, `n`, `N`, a digit, `o`, `RET`, and a plan's `a`, `A`, `e`) count only
//!   after [`QUIET`] with no key and since the card became the selected buffer, however point
//!   came; never from a macro, and never while the card's window shows less than all of it
//!   (`gate`). Other keys, as `C-c C-o` or `C-x o` to leave it, are any buffer's.
//! - Some of them answer from the session's empty composer too (`composer`, ADR 0180).
//! - It is drawn again when its window's width changes, as its rows are broken at it.
//! - A plan's card approves with a mode after it, or edits the plan first: `plan` (part 3d).

mod composer;
mod focus;
mod front;
mod gate;
mod pages;
mod plan;
mod size;

pub(in crate::app) use front::RequestWaits;
pub(super) use plan::Plans;

/// The width what is docked is drawn at while no window shows its session.
pub(super) const UNSHOWN_WIDTH: usize = size::UNSHOWN.0;

use std::time::Instant;

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{Approval, NativeAction};
use oso_core::syntax::Highlights;
use oso_core::window::DockSlot;

use crate::app::App;
use crate::channel::protocol::permission;
use crate::commands::agent_sessions::{CARD_NOTE, CARD_OWN};
use crate::git::printable;
use crate::sessions::native::asks::Answerer;
use crate::sessions::native::card::{self, Card, Questions, Shown, Step};
use crate::sessions::native::rows::Answered;
use crate::sessions::state::Target;
use crate::sessions::worker::SessionKey;

/// How many times a card is drawn again at most as the docks settle on its rows.
const SETTLES: usize = 4;
/// What a denial without a note says on its call's row.
pub(super) const BY_THE_PERSON: &str = "by the person";

/// What the person writes in the minibuffer for a request, as its `N` or `o` asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::sessions::hosting::native) enum Writing {
    Note(SessionKey),
    Own(SessionKey),
}

impl Writing {
    /// Whose request it is for.
    pub(super) fn session(self) -> SessionKey {
        match self {
            Self::Note(key) | Self::Own(key) => key,
        }
    }
}

/// Who allows a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum By {
    Person,
    /// The space's orchestrator of this name, which the person let answer the tool (ADR 0186).
    Stand(String),
}

/// What a request's answer comes to.
pub(super) enum Answer {
    Allow(By),
    /// Each question, whole, with its answer.
    Answers(Vec<Answered>),
    /// A plan approved: the person's edit of it, if any, and the mode after it (part 3d).
    Plan(Option<String>, Approval),
    /// What the CLI is told, what the call's row says, and who denied it.
    Deny(String, String, By),
}

/// What an answered call's row says of its answer.
#[derive(Debug, PartialEq, Eq)]
enum Mark {
    Denied(String),
    /// Who allowed it, as its row says: "allowed by NAME" (ADR 0186).
    Allowed(String),
    /// A plan's: whether the person edited it, and the mode after it (part 3d).
    Approved(bool, Approval),
    /// Questions', all that was asked and answered (ADR 0182, "Answered").
    Answered(Vec<Answered>),
}

/// Where an answer to a request may come from now, and since when: the card, its session's empty
/// composer (ADR 0180), its plan's edit (part 3d) or a call's line (ADR 0182), whichever is the
/// selected buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::sessions::hosting::native) struct Current {
    pub(super) key: SessionKey,
    pub(super) place: BufferId,
    pub(super) since: Instant,
    /// The card's, or the line's, window showed all of it when this was last looked at.
    pub(super) whole: bool,
}

impl App {
    /// After each sync: each request found that is not shown is: a call by its block and its line
    /// (ADR 0182), questions and a plan on the card, docked
    /// under its session's transcript; a shown card whose window's size changed is drawn at
    /// the new one.
    pub(in crate::app::sessions::hosting::native) fn show_asked(&mut self) {
        let now = Instant::now();
        let shown: Vec<(SessionKey, bool, Target)> =
            (self.hosting.natives.permissions.asks.unshown())
                .map(|ask| {
                    ask.shown = Some(now);
                    log::debug!(
                        "native sessions: shown {} ms after its request",
                        now.saturating_duration_since(ask.came).as_millis()
                    );
                    let target = super::waits_for(&ask.call.tool_name);
                    (ask.key, ask.request().is_some(), target)
                })
                .collect();
        for &(key, call, target) in &shown {
            self.tell_tracker(key, target);
            if call {
                self.show_request(key);
            } else {
                self.draw_card(key);
                (self.hosting.natives.permissions.focus_pending).push((key, now));
            }
            // A new one in the place in front: its wait starts again.
            self.wait_on_card_again(key);
        }
        // Where the docks gave a row back as a card was drawn, it is drawn once more.
        let mut drawn_again = 0;
        while drawn_again < SETTLES {
            let sized: Vec<SessionKey> = (self.hosting.natives.permissions.drawn.iter())
                .filter(|&&(key, size)| self.card_size(key).is_some_and(|now| now != size))
                .map(|&(key, _)| key)
                .collect();
            if sized.is_empty() {
                break;
            }
            drawn_again += 1;
            for &key in &sized {
                self.draw_card(key);
                self.wait_on_card_again(key);
            }
        }
        if drawn_again == SETTLES {
            log::debug!("native sessions: a card's size had not settled");
        }
        for &(key, ..) in shown.iter().filter(|(_, call, _)| !call) {
            self.focus_card_at_once(key);
        }
        self.note_cards_on_screen();
        // A frame only for a card just drawn.
        if !shown.is_empty() || drawn_again > 0 {
            self.request_redraw();
        }
    }

    /// Writes session `key`'s card as its request's question has it, and docks it.
    fn draw_card(&mut self, key: SessionKey) {
        let drawn = &self.hosting.natives.permissions.drawn;
        let before = drawn
            .iter()
            .find_map(|&(of, size)| (of == key).then_some(size));
        let size = (self.card_size(key).or(before)).unwrap_or(size::UNSHOWN);
        let permissions = &mut self.hosting.natives.permissions;
        let Some(shown) = (permissions.asks.shown_mut(key))
            .and_then(|ask| ask.question_mut())
            .map(|question| question.shown(size.0, size.1))
        else {
            return;
        };
        permissions.drawn.retain(|&(drawn, _)| drawn != key);
        permissions.drawn.push((key, size));
        let Some(id) = self.card_buffer(key) else {
            return;
        };
        self.write_card(id, &shown);
        if let Some(native) = self.hosting.natives.map.get(&key) {
            self.editor
                .set_dock(native.buffer, DockSlot::Card, Some(id));
        }
    }

    /// Session `key`'s card's buffer, made the first time.
    fn card_buffer(&mut self, key: SessionKey) -> Option<BufferId> {
        let native = self.hosting.natives.map.get(&key)?;
        if let Some(id) = native.card.filter(|&id| self.editor.buffer(id).is_some()) {
            return Some(id);
        }
        let name = self.hosting.table.get(key).map_or("", |s| s.name.as_str());
        let id = self
            .editor
            .add_internal_buffer(format!("*card: {name}*"), Mode::Card);
        if let Some(buffer) = self.editor.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        self.hosting.natives.map.get_mut(&key)?.card = Some(id);
        Some(id)
    }

    /// Puts `shown` in card `id`, with its faces.
    fn write_card(&mut self, id: BufferId, shown: &Shown) {
        self.editor.set_internal_text(id, &shown.text);
        // One list of runs, the line feeds between rows in no face.
        let mut runs = Vec::with_capacity(2 * shown.faces.len());
        let mut at = 0;
        for (range, face) in &shown.faces {
            if range.start > at {
                runs.push((range.start - at, None));
            }
            runs.push((range.len(), Some(face.highlight())));
            at = range.end;
        }
        if at < shown.text.len() {
            runs.push((shown.text.len() - at, None));
        }
        let mut highlights = Highlights::new(shown.text.len());
        highlights.replace(0..shown.text.len(), runs);
        let _ = self.editor.set_internal_highlights(id, highlights);
    }

    /// Session `key`'s card goes, as its call was answered or went: point, if it was there,
    /// goes to the composer.
    pub(in crate::app::sessions::hosting::native) fn close_card(&mut self, key: SessionKey) {
        let permissions = &mut self.hosting.natives.permissions;
        permissions
            .focus_pending
            .retain(|&(pending, _)| pending != key);
        permissions.drawn.retain(|&(drawn, _)| drawn != key);
        if (permissions.writing.as_ref()).is_some_and(|(writing, _)| writing.session() == key) {
            permissions.writing = None;
        }
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return self.plan_card_closed(key);
        };
        let (transcript, card) = (native.buffer, native.card);
        let was_in = card.is_some_and(|card| self.editor.window().buffer() == card);
        self.editor.set_dock(transcript, DockSlot::Card, None);
        if let Some(card) = card {
            self.editor.set_internal_text(card, "");
        }
        if was_in {
            self.composer_go(key, true);
        }
        self.plan_card_closed(key);
        self.request_redraw();
    }

    /// A key of session `key`'s card, pressed in buffer `from`: `action`. Whether it was one
    /// of the card's.
    pub(in crate::app::sessions::hosting::native) fn card_key(
        &mut self,
        key: SessionKey,
        from: BufferId,
        action: NativeAction,
    ) -> bool {
        // From the composer, only what its keys may ask (ADR 0180).
        if Some(from) != (self.hosting.natives.map.get(&key)).and_then(|native| native.card)
            && !composer::takes_action(action)
        {
            return false;
        }
        let answers = matches!(
            action,
            NativeAction::Allow
                | NativeAction::Deny
                | NativeAction::Note
                | NativeAction::Choose(_)
                | NativeAction::Other
                | NativeAction::Page(_)
                | NativeAction::Open
                | NativeAction::EditPlan
                | NativeAction::Approve(_)
        );
        if !answers {
            return false;
        }
        let Some((kind, multi)) = self.card_kind(key) else {
            self.editor.message("Nothing waits for you here");
            return true;
        };
        // A page is no answer.
        if let NativeAction::Page(pages) = action {
            self.turn_card(key, pages);
            return true;
        }
        if !self.card_admits_answer(key, from) {
            return true;
        }
        let questions = kind == Kind::Questions;
        match action {
            NativeAction::Allow if questions => {
                self.editor
                    .message("Choose an option, or o to answer in your words");
            }
            NativeAction::Allow if kind == Kind::Plan => {
                self.approve_plan_card(key, Approval::Manual)
            }
            NativeAction::Approve(approval) if kind == Kind::Plan => {
                self.approve_plan_card(key, approval);
            }
            NativeAction::Allow => {}
            NativeAction::Approve(_) => self.editor.message("This card holds no plan"),
            NativeAction::EditPlan if kind == Kind::Plan => self.edit_plan(key),
            NativeAction::EditPlan => self.editor.message("This card holds no plan"),
            NativeAction::Deny => {
                let why = match kind {
                    Kind::Questions => "The person declined to answer in oso.",
                    Kind::Plan => "The person wants you to keep planning, in oso.",
                };
                self.answer_card(
                    key,
                    Answer::Deny(why.to_owned(), BY_THE_PERSON.to_owned(), By::Person),
                );
            }
            NativeAction::Note => self.write_for_card(Writing::Note(key)),
            NativeAction::Other if questions => self.write_for_card(Writing::Own(key)),
            NativeAction::Other => self.editor.message("This card asks no question"),
            NativeAction::Choose(number) if questions && self.turned_to(key, number) => {}
            NativeAction::Choose(number) if questions => {
                self.step_questions(key, |questions| questions.choose(number));
            }
            NativeAction::Choose(_) => self.editor.message("This card has no options"),
            // A question that takes several is answered with those chosen; else the whole call.
            NativeAction::Open if multi => self.step_questions(key, Questions::confirm),
            NativeAction::Open if questions => {
                self.editor
                    .message("Type an option's number, or o to answer in your words");
            }
            _ => self.toggle_whole(key),
        }
        true
    }

    /// What kind of card session `key` shows, if it shows one, and whether its question takes
    /// several options.
    fn card_kind(&self, key: SessionKey) -> Option<(Kind, bool)> {
        let ask = self.hosting.natives.permissions.asks.shown(key)?;
        Some(match &ask.question()?.card {
            Card::Questions(questions) => (
                Kind::Questions,
                questions.current().is_some_and(|asked| asked.multi),
            ),
            Card::Plan { .. } => (Kind::Plan, false),
        })
    }

    /// Opens `writing`'s prompt, whose answer comes back as [`App::card_written`].
    pub(super) fn write_for_card(&mut self, writing: Writing) {
        let command = match writing {
            Writing::Note(_) => CARD_NOTE,
            Writing::Own(_) => CARD_OWN,
        };
        let shown = self
            .hosting
            .natives
            .permissions
            .asks
            .shown(writing.session());
        let Some(of) = shown.map(|ask| ask.call.tool_use_id.clone()) else {
            return;
        };
        if self.open_host_prompt(command).is_some() {
            self.hosting.natives.permissions.writing = Some((writing, of));
        }
    }

    /// The person wrote `text` for the request the last `N` or `o` asked about, if it waits still.
    pub(in crate::app) fn card_written(&mut self, text: &str) {
        let Some((writing, of)) = self.hosting.natives.permissions.writing.take() else {
            return self
                .editor
                .message("What this was written for no longer waits");
        };
        let shown = self
            .hosting
            .natives
            .permissions
            .asks
            .shown(writing.session());
        if shown.is_none_or(|ask| ask.call.tool_use_id != of) {
            return self
                .editor
                .message("What this was written for no longer waits");
        }
        match writing {
            Writing::Note(key) => {
                let note = printable(text, permission::MAX_MESSAGE / 2);
                let said = format!("The person denied this in oso, saying: {note}");
                self.answer_card(key, Answer::Deny(said, note, By::Person));
            }
            Writing::Own(key) => self.step_questions(key, |questions| questions.own(text)),
        }
    }

    /// Carries `step` out on session `key`'s questions: the card shows the next, or every
    /// answer goes.
    fn step_questions(&mut self, key: SessionKey, step: impl FnOnce(&mut Questions) -> Step) {
        let asks = &mut self.hosting.natives.permissions.asks;
        let Some(question) = asks.shown_mut(key).and_then(|ask| ask.question_mut()) else {
            return;
        };
        let Card::Questions(questions) = &mut question.card else {
            return;
        };
        let step = step(questions);
        let answers = match step {
            Step::Done => questions.answered(),
            _ => None,
        };
        question.stepped(step);
        match step {
            Step::Done => {
                self.answer_card(key, Answer::Answers(answers.unwrap_or_default()));
            }
            Step::Next | Step::Toggled => {
                self.draw_card(key);
                self.request_redraw();
            }
            Step::Nothing | Step::Unmarked | Step::Blank => self.editor.message("No such option"),
        }
    }

    /// Answers session `key`'s shown request as `answer` says: its bridge is told, its call's
    /// row says a denial, and what it shows goes.
    pub(super) fn answer_card(&mut self, key: SessionKey, answer: Answer) {
        let by = answerer(&answer);
        let Some(ask) = self.hosting.natives.permissions.asks.take_shown(key, by) else {
            return;
        };
        let (reply, mark, said) = replied(answer);
        self.agent_log(&format!(
            "a native session's {}: {said}",
            ask.call.tool_name
        ));
        let id = &ask.call.tool_use_id;
        // A plan approved with a mode is the person's choice of it (part 3b), once the bridge
        // took the answer.
        let chosen = match &mark {
            Some(Mark::Approved(_, after)) => plan::mode_after(*after),
            _ => None,
        };
        self.call_waits(key, id, false);
        if let (Some(mark), Some(native)) = (mark, self.hosting.natives.map.get_mut(&key)) {
            let change = match mark {
                Mark::Denied(row) => native.rows.denied(id, &row),
                Mark::Allowed(row) => native.rows.allowed(id, &row),
                Mark::Approved(edited, after) => native.rows.approved(id, edited, after),
                Mark::Answered(answered) => native.rows.answered(id, answered),
            };
            super::super::draw(&mut self.editor, native, change);
        }
        self.tell_tracker(key, Target::Working);
        let sent = ask.reply.send(Ok(reply)).is_ok();
        if let (true, Some(mode), Some(native)) =
            (sent, chosen, self.hosting.natives.map.get_mut(&key))
        {
            native.mode.chose(mode);
            self.native_note_changed(key);
        }
        match ask.request() {
            Some(_) => self.close_request(key),
            None => self.close_card(key),
        }
        // The session's next, at once: none of it is anyone else's to change meanwhile.
        self.show_asked();
    }

    /// `RET` on a plan's card: it shows the whole plan, or goes back. What it shows is made the
    /// first time.
    fn toggle_whole(&mut self, key: SessionKey) {
        let name = self
            .hosting
            .table
            .get(key)
            .map_or_else(String::new, |s| s.name.clone());
        let asks = &mut self.hosting.natives.permissions.asks;
        let Some(ask) = asks.shown_mut(key) else {
            return;
        };
        if let Some(question) = ask.question_mut() {
            if question.details.is_none() {
                let details = card::call::details(&name, &question.card);
                let shown: Vec<String> = details
                    .lines()
                    .map(|line| printable(line, details.len()))
                    .collect();
                question.details = Some(shown.join("\n"));
            }
            question.whole = !question.whole;
        }
        self.draw_card(key);
        self.request_redraw();
    }

    /// Whether `buffer` is a native session's card, and whose.
    pub(in crate::app::sessions::hosting::native) fn card_session(
        &self,
        buffer: BufferId,
    ) -> Option<SessionKey> {
        (self.hosting.natives.map.iter())
            .find_map(|(key, native)| (native.card == Some(buffer)).then_some(*key))
    }
}

/// Who gave `answer`, as the queue keeps it.
fn answerer(answer: &Answer) -> Answerer {
    match answer {
        Answer::Allow(By::Stand(_)) | Answer::Deny(_, _, By::Stand(_)) => Answerer::StandIn,
        _ => Answerer::Person,
    }
}

/// What `answer` tells the bridge, what the call's row says of it, if anything, and what the
/// agent log says. An allow, whoever gives it, is the one allow with no `updatedPermissions`.
fn replied(answer: Answer) -> (serde_json::Value, Option<Mark>, &'static str) {
    match answer {
        Answer::Allow(By::Person) => (permission::allow(), None, "allowed"),
        Answer::Allow(By::Stand(name)) => (
            permission::allow(),
            Some(Mark::Allowed(format!("allowed by {name}"))),
            "allowed by the space's orchestrator",
        ),
        Answer::Answers(answered) => {
            let answers: Vec<(String, String)> = (answered.iter())
                .map(|asked| (asked.question.clone(), asked.answer.clone()))
                .collect();
            let reply = permission::allow_answering(&answers);
            (reply, Some(Mark::Answered(answered)), "answered")
        }
        Answer::Plan(edit, approval) => {
            let (reply, mark, said) = plan::answered(edit.as_deref(), approval);
            (reply, Some(mark), said)
        }
        Answer::Deny(why, row, _) => (permission::deny(&why), Some(Mark::Denied(row)), "denied"),
    }
}

/// What kind of card a key acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Questions,
    Plan,
}

#[cfg(test)]
mod tests {
    use super::{Answer, By, Mark, answerer, replied};
    use crate::channel::protocol::permission;
    use crate::sessions::native::asks::Answerer;
    use crate::sessions::native::rows::Answered;
    use crate::sessions::tools::answer::{denial, denied_row};

    #[test]
    fn the_orchestrators_allow_is_exactly_the_one_allow_and_marks_its_row() {
        let (person, mark, _) = replied(Answer::Allow(By::Person));
        assert_eq!(person, permission::allow());
        assert_eq!(mark, None);
        let (stand_in, mark, _) = replied(Answer::Allow(By::Stand("fix-login".into())));
        // No `updatedPermissions`, nor anything else: nothing changes for later calls.
        assert_eq!(stand_in, permission::allow());
        assert_eq!(stand_in, serde_json::json!({ "behavior": "allow" }));
        assert!(stand_in.get("updatedPermissions").is_none());
        assert_eq!(mark, Some(Mark::Allowed("allowed by fix-login".into())));
    }

    /// Answered questions tell the bridge each question's answer, and their row keeps all
    /// of what was asked and answered (ADR 0182, "Answered").
    #[test]
    fn answered_questions_tell_the_bridge_and_mark_their_row() {
        let answered = vec![Answered {
            header: "Scope".into(),
            question: "Which part?".into(),
            options: vec![("Workspace".into(), "Every crate".into())],
            answer: "Workspace".into(),
        }];
        let (reply, mark, said) = replied(Answer::Answers(answered.clone()));
        let pairs = [("Which part?".to_owned(), "Workspace".to_owned())];
        assert_eq!(reply, permission::allow_answering(&pairs));
        assert_eq!(mark, Some(Mark::Answered(answered)));
        assert_eq!(said, "answered");
    }

    #[test]
    fn an_answer_is_kept_as_whoever_gave_it() {
        let stand = || By::Stand("fix-login".into());
        assert_eq!(answerer(&Answer::Allow(By::Person)), Answerer::Person);
        assert_eq!(answerer(&Answer::Allow(stand())), Answerer::StandIn);
        let deny = |by| Answer::Deny("no".into(), "by x".into(), by);
        assert_eq!(answerer(&deny(By::Person)), Answerer::Person);
        assert_eq!(answerer(&deny(stand())), Answerer::StandIn);
        assert_eq!(answerer(&Answer::Answers(Vec::new())), Answerer::Person);
    }

    #[test]
    fn the_orchestrators_deny_reason_reaches_the_bridge() {
        let why = denial("fix-login", Some("run the tests first"));
        let (reply, mark, said) = replied(Answer::Deny(
            why,
            denied_row("fix-login"),
            By::Stand("fix-login".into()),
        ));
        assert_eq!(reply["behavior"], "deny");
        let message = reply["message"].as_str().unwrap();
        assert!(message.contains("run the tests first"), "{message}");
        assert!(message.contains("fix-login"), "{message}");
        assert_eq!(mark, Some(Mark::Denied("by fix-login".into())));
        assert_eq!(said, "denied");
    }
}
