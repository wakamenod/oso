//! `session/request_permission`: a tool call that asks before it runs, and oso's answer (ADR
//! 0341, section 5).
//!
//! Must not depend on: threads or the UI; plain functions over a parsed value.
//!
//! - An answer names one of the options the agent gave. oso writes only one that allows once or
//!   rejects once. An option that allows always is read, for the driver to know of it, and no
//!   function here can choose it, as it would save a lasting rule out of the person's sight.
//! - An option is chosen by its kind. When another option has the same id, that id could mean
//!   either, so it is never sent.
//! - No answer carries the person's words: the protocol has no place for them.

use serde_json::{Map, Value, json};

use super::fields::{List, Text, id, list, string, text};
use super::tools::{self, ToolCall};
use super::{Id, MAX_NAME, name, result_line};

/// The most options of a request read.
pub const MAX_ANSWERS: usize = 16;

/// A request for permission.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub id: Id,
    pub session: String,
    /// The call that would run.
    pub call: ToolCall,
    pub answers: List<Answer>,
}

/// An option of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub id: String,
    pub kind: AnswerKind,
    pub name: Text,
}

/// What an option does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnswerKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
    Other(String),
}

impl Ask {
    /// The line that lets the call run this once; `None` when no option says just that.
    pub fn allow(&self) -> Option<String> {
        self.select(&AnswerKind::AllowOnce)
    }

    /// The line that refuses the call; a request with no option for it is cancelled.
    pub fn reject(&self) -> String {
        (self.select(&AnswerKind::RejectOnce)).unwrap_or_else(|| self.cancelled())
    }

    /// The line that says the turn was cancelled, which every request open then must get.
    pub fn cancelled(&self) -> String {
        result_line(&self.id, &json!({ "outcome": { "outcome": "cancelled" } }))
    }

    fn select(&self, kind: &AnswerKind) -> Option<String> {
        // One not read could have any id.
        if self.answers.unread > 0 {
            return None;
        }
        let answers = &self.answers.read;
        let alone = |id: &str| answers.iter().filter(|other| other.id == id).count() == 1;
        let answer = (answers.iter()).find(|answer| answer.kind == *kind && alone(&answer.id))?;
        Some(result_line(
            &self.id,
            &json!({ "outcome": { "outcome": "selected", "optionId": answer.id } }),
        ))
    }
}

/// A request's parameters; `None` when it names no session or no call that can be used.
pub(super) fn read(request: &Id, params: &Map<String, Value>) -> Option<Ask> {
    Some(Ask {
        id: request.clone(),
        session: id(params, "sessionId")?,
        call: tools::call(params.get("toolCall")?.as_object()?)?,
        answers: list(params, "options", MAX_ANSWERS, |answer| {
            Some(Answer {
                id: id(answer, "optionId")?,
                kind: match string(answer, "kind").unwrap_or_default() {
                    "allow_once" => AnswerKind::AllowOnce,
                    "allow_always" => AnswerKind::AllowAlways,
                    "reject_once" => AnswerKind::RejectOnce,
                    "reject_always" => AnswerKind::RejectAlways,
                    other => AnswerKind::Other(name(other)),
                },
                name: text(answer, "name", MAX_NAME).unwrap_or_default(),
            })
        })?,
    })
}
