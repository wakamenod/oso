//! The answers to a native session's request in the app (ADR 0165, step 2e-2 and part 3d; ADR 0182):
//! each request found is shown by `request`, in its session's conversation, and what the person, or the
//! space's orchestrator, answers is told to the session on its standard input (ADR 0195). And what is a
//! plan's alone: its approvals and its edit (`plan`), and what of it is left to read (`plan::read`).
//!
//! Must not depend on: key presses or how a frame is drawn; `request`'s keys ask, and this carries out.
//!
//! - An answer goes only to a request of its form ([`fits`]): an allow to a call, an approval to a plan,
//!   answers to questions. So none but an approval, which says the mode after it, ever answers a plan.
//! - A plan is approved once all of it was read, by a call's rule, or asks first (`plan::read`, ADR 0182).

mod focus;
mod front;
mod plan;

pub(super) use focus::Early;
pub(in crate::app) use front::RequestWaits;
pub(super) use plan::Plans;

use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::editor::Approval;

use crate::app::App;
use crate::channel::protocol::permission;
use crate::commands::agent_sessions::REQUEST_NOTE;
use crate::git::printable;
use crate::sessions::driver::event::ask::{QuestionAnswer, Reply, With};
use crate::sessions::native::asks::{Answerer, Form, RequestId};
use crate::sessions::native::rows::Answered;
use crate::sessions::state::Target;
use crate::sessions::worker::SessionKey;

/// What a denial without a note says on its call's row.
pub(super) const BY_THE_PERSON: &str = "by the person";

/// What the person writes in the minibuffer for a request, as its `N` asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::sessions::hosting::native) enum Writing {
    Note(SessionKey),
    /// The person's own words for a question of a call's, by its index (ADR 0310).
    Own(SessionKey, usize),
}

impl Writing {
    /// Whose request it is for.
    pub(super) fn session(self) -> SessionKey {
        match self {
            Self::Note(key) | Self::Own(key, _) => key,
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
    /// Each question, whole, with its answer, as the call's row keeps them, and what the agent is told.
    Answers(Vec<Answered>, Vec<QuestionAnswer>),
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

/// Where an answer to a request may come from now, and since when: its line, its session's composer
/// (ADR 0308), its plan's edit (part 3d) or its questions' float (ADR 0310), whichever is the selected
/// buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::sessions::hosting::native) struct Current {
    pub(super) key: SessionKey,
    pub(super) place: BufferId,
    /// Since when an answer from the composer waits: point coming there, or what it is of changing.
    pub(super) since: Instant,
    /// Since when an answer from anywhere else waits, if it does: not once the person went there, but
    /// since what they had seen there changed, or since point came there by itself (ADR 0315).
    pub(super) waits: Option<Instant>,
    /// When a frame first showed it to the person since they went there, and when one last showed it
    /// whole.
    pub(super) seen: Option<Instant>,
    pub(super) drawn: Option<Instant>,
    /// The line's, or the float's, window showed all of it when this was last looked at.
    pub(super) whole: bool,
}

impl App {
    /// After each sync: each request found that is not shown is, by its block and its line (ADR 0182).
    pub(in crate::app::sessions::hosting::native) fn show_asked(&mut self) {
        let now = Instant::now();
        let shown: Vec<(SessionKey, Target)> = (self.hosting.natives.permissions.asks.unshown())
            .map(|ask| {
                ask.shown = Some(now);
                log::debug!(
                    "native sessions: shown {} ms after its request",
                    now.saturating_duration_since(ask.came).as_millis()
                );
                (ask.key, super::waits_for(ask.kind))
            })
            .collect();
        for &(key, target) in &shown {
            self.tell_tracker(key, target);
            self.show_request(key);
            // A new one in the place in front, which the person had seen another in: it waits.
            self.wait_on_request_again(key);
        }
        self.point_kept_for_none();
        if !shown.is_empty() {
            self.request_redraw();
        }
    }

    /// Opens `writing`'s prompt, whose answer comes back as [`App::request_written`].
    pub(super) fn write_for_request(&mut self, writing: Writing) {
        let command = match writing {
            Writing::Note(_) => REQUEST_NOTE,
            // Its prompt is opened as the float's `Other` is taken, labelled with the question.
            Writing::Own(..) => return,
        };
        let shown = self
            .hosting
            .natives
            .permissions
            .asks
            .shown(writing.session());
        let Some(of) = shown.map(|ask| ask.id) else {
            return;
        };
        if self.open_host_prompt(command).is_some() {
            self.hosting.natives.permissions.writing = Some((writing, of));
        }
    }

    /// The person wrote `text` for the request the last `N` asked about, if it waits still.
    pub(in crate::app) fn request_written(&mut self, text: &str) {
        let permissions = &mut self.hosting.natives.permissions;
        let writing = permissions.writing.take();
        let shown = (writing.as_ref())
            .and_then(|(writing, _)| permissions.asks.shown(writing.session()))
            .map(|ask| ask.id);
        let Some(writing) = still_waits(writing, shown) else {
            return self.keep_words("What this was written for no longer waits", text);
        };
        match writing {
            Writing::Note(key) => {
                if self.denied_on_opencode(key, text) {
                    return;
                }
                let note = printable(text, permission::MAX_MESSAGE / 2);
                let said = format!("The person denied this in oso, saying: {note}");
                self.answer_request(key, Answer::Deny(said, note, By::Person));
            }
            Writing::Own(key, question) => self.own_written(key, question, text),
        }
    }

    /// Answers session `key`'s shown request as `answer` says: the CLI is told on the session's
    /// standard input (ADR 0195), its call's row says a denial, and what it shows goes.
    pub(super) fn answer_request(&mut self, key: SessionKey, answer: Answer) {
        let by = answerer(&answer);
        let form =
            (self.hosting.natives.permissions.asks.shown(key)).and_then(|a| a.asked.as_ref());
        if !form.is_some_and(|form| fits(form, &answer)) {
            log::error!(
                "native sessions: an answer of another form than its request's was not given"
            );
            return;
        }
        let Some(mut ask) = self.hosting.natives.permissions.asks.take_shown(key, by) else {
            return;
        };
        if let Answer::Deny(_, _, by) = &answer {
            self.denied_plainly(key, matches!(by, By::Person));
        }
        let call = (ask.call.tool_name.clone(), std::mem::take(&mut ask.input));
        let (reply, mark, said) = replied(call, answer);
        self.agent_log(&format!(
            "a native session's {}: {said}",
            ask.call.tool_name
        ));
        let id = &ask.call.tool_use_id;
        // A plan approved with a mode is the person's choice of it (part 3b), once the answer
        // went to the writer.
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
        self.call_waits_again(key, id);
        self.tell_tracker(key, Target::Working);
        let sent = self.write_answer(key, ask.from, &ask.request_id, reply);
        if let (true, Some(mode), Some(native)) =
            (sent, chosen, self.hosting.natives.map.get_mut(&key))
        {
            native.mode.chose(mode);
            self.native_note_changed(key);
        }
        self.close_request(key, by == Answerer::Person);
        // The session's next, at once: none of it is anyone else's to change meanwhile.
        self.show_asked();
    }
}

/// Whether `answer` is one a request of `form` takes: a denial is any's, and each other is of one form's
/// alone. What an approval says beside the call (the edit, the mode after it) is never left out.
fn fits(form: &Form, answer: &Answer) -> bool {
    match form {
        Form::Request(_) => matches!(answer, Answer::Allow(_) | Answer::Deny(..)),
        Form::Questions(_) => matches!(answer, Answer::Answers(..) | Answer::Deny(..)),
        Form::Plan(_) => matches!(answer, Answer::Plan(..) | Answer::Deny(..)),
    }
}

/// What was written, if the request it was written for is the one its session shows, `shown`: one that
/// went meanwhile took its `writing` with it, or another is in front, of the same call or not.
fn still_waits(writing: Option<(Writing, RequestId)>, shown: Option<RequestId>) -> Option<Writing> {
    let (writing, of) = writing?;
    (shown == Some(of)).then_some(writing)
}

/// Who gave `answer`, as the queue keeps it.
fn answerer(answer: &Answer) -> Answerer {
    match answer {
        Answer::Allow(By::Stand(_)) | Answer::Deny(_, _, By::Stand(_)) => Answerer::StandIn,
        _ => Answerer::Person,
    }
}

/// What `answer` tells the agent of the call of `tool` with `input`, what the call's row says of it,
/// if anything, and what the agent log says. An allow, whoever gives it, is the one allow, with
/// nothing beside the call.
fn replied(
    (tool, input): (String, serde_json::Value),
    answer: Answer,
) -> (Reply, Option<Mark>, &'static str) {
    let allow = |with| Reply::Allow { tool, input, with };
    match answer {
        Answer::Allow(By::Person) => (allow(With::Nothing), None, "allowed"),
        Answer::Allow(By::Stand(name)) => (
            allow(With::Nothing),
            Some(Mark::Allowed(format!("allowed by {name}"))),
            "allowed by the space's orchestrator",
        ),
        Answer::Answers(answered, given) => {
            let reply = allow(With::Answers(given));
            (reply, Some(Mark::Answered(answered)), "answered")
        }
        Answer::Plan(edit, approval) => {
            let (with, mark, said) = plan::answered(edit, approval);
            let reply = with.map_or_else(|why| Reply::Deny(why.to_owned()), allow);
            (reply, Some(mark), said)
        }
        Answer::Deny(why, row, _) => (Reply::Deny(why), Some(Mark::Denied(row)), "denied"),
    }
}

#[cfg(test)]
mod tests {
    use super::{Answer, Approval, By, Mark, Writing, answerer, fits, replied, still_waits};
    use crate::sessions::driver::event::ask::{self, QuestionAnswer, Reply, With};
    use crate::sessions::native::asks::{Answerer, Form, RequestId};
    use crate::sessions::native::plan::Approving;
    use crate::sessions::native::request::picks::Picks;
    use crate::sessions::native::request::questions::{Asking, tests::asked};
    use crate::sessions::native::request::{Block, Request};
    use crate::sessions::native::rows::Answered;
    use crate::sessions::tools::answer::{denial, denied_row};
    use crate::sessions::worker::SessionKey;

    /// What is written for a request answers that one alone.
    #[test]
    fn a_note_goes_only_with_the_request_it_was_written_for() {
        let key: SessionKey = 1;
        let [first, next] = ["r1", "r2"].map(RequestId::parse);
        let note = || Some((Writing::Note(key), first.unwrap()));
        assert_eq!(still_waits(note(), first), Some(Writing::Note(key)));
        assert_eq!(still_waits(note(), next), None, "the next in front");
        assert_eq!(still_waits(note(), None), None, "none left");
        assert_eq!(still_waits(None, first), None, "it went meanwhile");
    }

    /// A call, its tool and its input.
    fn call() -> (String, serde_json::Value) {
        ("Bash".into(), serde_json::json!({ "command": "ls" }))
    }

    /// The allow of [`call`], `with` that.
    fn allow(with: With) -> Reply {
        let (tool, input) = call();
        Reply::Allow { tool, input, with }
    }

    /// No answer of another form's is ever given: a plan is never allowed as a call, with no mode and no
    /// edit said, by the person or the orchestrator, nor a call approved as a plan (ADR 0353).
    #[test]
    fn an_answer_goes_only_to_a_request_of_its_form() {
        let now = std::time::Instant::now();
        let which = vec![asked("Which?", &["a"], false)];
        let plan = ask::Plan {
            text: "Do it.".into(),
            cut: false,
            others: Vec::new(),
        };
        let call = Form::Request(Box::new(Request::new(Block::call("Bash", None, now))));
        let questions = Form::Questions(Box::new(Asking::new(
            Picks::new(which.clone()),
            Block::questions(&which).unwrap(),
        )));
        let plan = Form::Plan(Box::new(Approving::new(&plan, 80)));
        let allow = [
            Answer::Allow(By::Person),
            Answer::Allow(By::Stand("fix-login".into())),
        ];
        let approve = [Approval::Manual, Approval::AcceptEdits, Approval::Auto]
            .into_iter()
            .flat_map(|mode| {
                [None, Some("Edited.".to_owned())].map(|edit| Answer::Plan(edit, mode))
            });
        let approve: Vec<_> = approve.collect();
        let answers = [Answer::Answers(Vec::new(), Vec::new())];
        for (form, takes) in [(&call, 0), (&questions, 1), (&plan, 2)] {
            for (of, given) in [&allow[..], &answers, &approve].into_iter().enumerate() {
                assert!(
                    given
                        .iter()
                        .all(|answer| fits(form, answer) == (of == takes))
                );
            }
            assert!(fits(
                form,
                &Answer::Deny("no".into(), "by x".into(), By::Person)
            ));
        }
    }

    #[test]
    fn the_orchestrators_allow_is_exactly_the_one_allow_and_marks_its_row() {
        let (person, mark, _) = replied(call(), Answer::Allow(By::Person));
        assert_eq!(person, allow(With::Nothing));
        assert_eq!(mark, None);
        let (stand_in, mark, _) = replied(call(), Answer::Allow(By::Stand("fix-login".into())));
        // Nothing beside the call: nothing changes for later calls.
        assert_eq!(stand_in, allow(With::Nothing));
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
        let given = vec![QuestionAnswer {
            question: "Which part?".to_owned(),
            picked: vec!["Workspace".to_owned()],
            own: None,
        }];
        let answer = Answer::Answers(answered.clone(), given.clone());
        let (reply, mark, said) = replied(call(), answer);
        assert_eq!(reply, allow(With::Answers(given)));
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
        assert_eq!(
            answerer(&Answer::Answers(Vec::new(), Vec::new())),
            Answerer::Person
        );
    }

    #[test]
    fn the_orchestrators_deny_reason_reaches_the_bridge() {
        let why = denial("fix-login", Some("run the tests first"));
        let deny = Answer::Deny(why, denied_row("fix-login"), By::Stand("fix-login".into()));
        let (reply, mark, said) = replied(call(), deny);
        let Reply::Deny(message) = reply else {
            panic!("{reply:?}")
        };
        assert!(message.contains("run the tests first"), "{message}");
        assert!(message.contains("fix-login"), "{message}");
        assert_eq!(mark, Some(Mark::Denied("by fix-login".into())));
        assert_eq!(said, "denied");
    }
}

#[cfg(test)]
mod written_tests;
