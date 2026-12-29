//! A native worker's request as its space's orchestrator sees and answers it (ADR 0186): what
//! it is listed, what `session_answer` judges, and its answer carried out as the person's key
//! carries one out. The rules are `sessions::native::stand_in`'s and `sessions::tools::answer`'s.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - The request's input stays here: the session tools' files read only what these give them.

use std::time::Instant;

use serde_json::Value;

use super::answer::{Answer, By};
use crate::app::App;
use crate::sessions::driver::event::ask::Acts;
use crate::sessions::driver::event::call::Kind;
use crate::sessions::native::asks::{Answerer, Ask, RequestId};
use crate::sessions::native::stand_in::{self, Held, Judged};
use crate::sessions::tools::answer::{self, Verdict};
use crate::sessions::worker::SessionKey;

/// A native session's request shown to the person, as `session_answer` judges it (ADR 0186).
#[derive(Debug)]
pub(in crate::app) struct RequestShown {
    pub(in crate::app) id: RequestId,
    pub(in crate::app) tool: String,
    /// Whose it is whatever the rules say: questions, a plan or a call Claude Code marks stay
    /// the person's.
    pub(in crate::app) held: Held,
    /// Whether the orchestrator may allow it, or why only the person may.
    pub(in crate::app) verdict: Result<(), stand_in::PersonOnly>,
    /// What it works on, as the call's row has it; none where the listing withholds its input.
    pub(in crate::app) summary: Option<String>,
}

impl App {
    /// Native session `key`'s request shown to the person, if one is, as its space's
    /// orchestrator is listed it at `now`, of the session in `directory` (ADR 0186). Only the
    /// session tools' listing for that orchestrator calls this.
    pub(in crate::app) fn native_request_listed(
        &self,
        key: SessionKey,
        directory: &std::path::Path,
        now: Instant,
    ) -> Option<Value> {
        let ask = self.hosting.natives.permissions.asks.shown(key)?;
        let shown_s = (ask.shown).map_or(0, |shown| now.saturating_duration_since(shown).as_secs());
        let rules = self.configuration.stand_in();
        Some(stand_in::listing(
            ask.id,
            judged(ask),
            shown_s,
            directory,
            rules,
        ))
    }

    /// Native session `key`'s request shown to the person, if one is, as `session_answer` judges
    /// it for the session in `directory` under the rules in force now (ADR 0186).
    pub(in crate::app) fn native_request_shown(
        &self,
        key: SessionKey,
        directory: &std::path::Path,
    ) -> Option<RequestShown> {
        let ask = self.hosting.natives.permissions.asks.shown(key)?;
        let rules = self.configuration.stand_in();
        let verdict = stand_in::eligible(judged(ask), directory, rules);
        // What the listing withholds, the reply does too, and more.
        let summary = stand_in::shows_summary(verdict).then(|| summary(ask.acts.as_deref()));
        Some(RequestShown {
            id: ask.id,
            tool: ask.call.tool_name.clone(),
            held: held(ask),
            verdict,
            summary,
        })
    }

    /// Who answered native session `key`'s request `id` lately, if anyone did (ADR 0186).
    pub(in crate::app) fn native_request_answered(
        &self,
        key: SessionKey,
        id: RequestId,
    ) -> Option<Answerer> {
        self.hosting.natives.permissions.asks.answered_by(key, id)
    }

    /// Whether the person is answering native session `key`'s request now: their `C-u y`
    /// question about it, or a note for it, is open (ADR 0186).
    pub(in crate::app) fn native_person_answering(&self, key: SessionKey) -> bool {
        let permissions = &self.hosting.natives.permissions;
        (permissions.writing.as_ref()).is_some_and(|(writing, _)| writing.session() == key)
            || self.unread_question_for(key)
    }

    /// The space's orchestrator `name` answers native session `key`'s request `id` as `verdict`
    /// says, with a deny's `reason`: an allow is the one allow, with no updated permissions;
    /// the call's row says who. Whether that request was the one shown.
    pub(in crate::app) fn stand_in_answers(
        &mut self,
        key: SessionKey,
        id: RequestId,
        verdict: Verdict,
        (name, reason): (&str, Option<&str>),
    ) -> bool {
        let asks = &self.hosting.natives.permissions.asks;
        if asks
            .shown(key)
            .is_none_or(|ask| ask.id != id || the_persons(ask))
        {
            return false;
        }
        let answer = match verdict {
            Verdict::Allow => Answer::Allow(By::Stand(name.to_owned())),
            Verdict::Deny => Answer::Deny(
                answer::denial(name, reason),
                answer::denied_row(name),
                By::Stand(name.to_owned()),
            ),
        };
        self.answer_request(key, answer);
        true
    }
}

/// `ask` as the rules judge it.
fn judged(ask: &Ask) -> Judged<'_> {
    Judged {
        call: &ask.call,
        kind: ask.kind,
        acts: ask.acts.as_deref(),
        held: held(ask),
    }
}

/// Whose `ask` is whatever the rules say: questions and plans are the person's, judged by their
/// tool's kind and not by the form they show in (ADR 0186, "What stays with the person"), and so is a
/// call Claude Code marks as needing the person (ADR 0195, Q5 (a)). The rules judge the tool's name
/// again, by themselves.
fn held(ask: &Ask) -> Held {
    match (ask.kind, ask.person_only) {
        (Kind::Question | Kind::Plan, _) => Held::Asks,
        (_, true) => Held::Marked,
        (_, false) => Held::Rules,
    }
}

/// Whether `ask` stays the person's whatever the rules say.
fn the_persons(ask: &Ask) -> bool {
    held(ask) != Held::Rules
}

/// What a call that acts on `acts` works on, as its row says it, on one line and cut: its path and
/// its command or pattern.
fn summary(acts: Option<&Acts>) -> String {
    let parts: Vec<String> = (acts.into_iter())
        .flat_map(|acts| [&acts.input.path, &acts.input.text])
        .flatten()
        .map(|part| crate::git::printable(&part.replace(['\n', '\r'], " "), 200))
        .collect();
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use serde_json::json;

    use super::the_persons;
    use crate::channel::protocol::permission::Call;
    use crate::sessions::driver::claude::wire::tools::kind;
    use crate::sessions::driver::event::ask::Plan;
    use crate::sessions::native::asks::{Ask, Form, Made, Process, RequestId};
    use crate::sessions::native::plan::Approving;
    use crate::sessions::native::request::questions::{self, Asking};
    use crate::sessions::native::request::{Block, Request, is_call};

    fn ask(tool: &str, asked: Form) -> Ask {
        Ask {
            id: RequestId::default(),
            request_id: "q1".into(),
            from: Process(1),
            key: 1,
            call: Call {
                tool_name: tool.into(),
                tool_use_id: "t1".into(),
                input: None,
            },
            acts: None,
            row: Default::default(),
            input: json!({}),
            kind: kind(tool),
            person_only: false,
            once: true,
            task: None,
            came: Instant::now(),
            held: None,
            made: Made::Nothing,
            asked: Some(asked),
            shown: Some(Instant::now()),
        }
    }

    /// Questions stay the person's in the conversation: the orchestrator is listed no
    /// verdict for them, and `session_answer` answers them neither way; a call is judged by the rules.
    #[test]
    fn questions_and_plans_stay_the_persons_whatever_form_they_show_in() {
        let input = json!({"questions": [{"question": "Which?", "options": [{"label": "A"}]}]});
        let (picks, block) = questions::read(Some(&input)).unwrap();
        let asking = Asking::new(picks, block);
        let question = ask("AskUserQuestion", Form::Questions(Box::new(asking)));
        assert!(the_persons(&question), "a question in the conversation");
        let plan = Plan {
            text: "Do it.".into(),
            cut: false,
            others: Vec::new(),
        };
        let plan = Form::Plan(Box::new(Approving::new(&plan, 80)));
        assert!(the_persons(&ask("ExitPlanMode", plan)));
        let block = Block::call("Bash", Some(&json!({"command": "ls"})), Instant::now());
        let call = ask("Bash", Form::Request(Box::new(Request::new(block.clone()))));
        assert!(!the_persons(&call), "a call is the rules'");
        // One the CLI marks as needing the person is the person's (ADR 0195, Q5 (a)).
        let mut marked = ask("Bash", Form::Request(Box::new(Request::new(block))));
        marked.person_only = true;
        assert!(the_persons(&marked));
    }

    /// Whose a request is goes by its kind, and the rules judge its name again: they say the same of
    /// every name.
    #[test]
    fn a_tools_kind_and_its_name_say_the_same_of_whose_its_request_is() {
        for tool in [
            "AskUserQuestion",
            "ExitPlanMode",
            "EnterPlanMode",
            "exitplanmode",
            "mcp__x__ExitPlanMode",
            "mcp__x__AskUserQuestion",
            "Bash",
            "Edit",
            "Read",
            "TodoWrite",
            "Unheard",
            "",
        ] {
            let block = Block::call("Bash", None, Instant::now());
            let asked = ask(tool, Form::Request(Box::new(Request::new(block))));
            assert_eq!(the_persons(&asked), !is_call(tool), "{tool:?}");
        }
    }
}
