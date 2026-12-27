//! A document's inlay hints on the session thread (ADR 0369): asked only of a server that gives
//! them, about the lines the UI names, and its answer placed in the text it was asked about.
//!
//! Must not depend on: the process or the pipes; the run sends, and the reporter hands over.
//!
//! - An answer about a text the server no longer has as its last is dropped before it is read.
//! - `*LSP*` gets the count only: a label may quote what the server read.

use oso_core::display_map::Hint;
use serde_json::Value;

use crate::position;
use crate::protocol;

use super::super::{Answer, Answered, Ask, AskContext, AskKind};
use super::Session;
use super::run::Run;

/// Why the hints of a document that changed while the server answered are not placed.
const CHANGED: &str = "the buffer changed while it looked for inlay hints";

impl Session {
    /// Why `ask` fails at once, without a request: hints of a server that gives none, or of a
    /// language only a server of some versions reads, which nobody has tried.
    pub(super) fn hints_refused(&self, run: &Run, ask: &Ask) -> Option<&'static str> {
        if ask.kind != AskKind::Hints {
            return None;
        }
        if !run.hinting.offers {
            return Some("it gives no inlay hints");
        }
        (self.start.needs)
            .is_some_and(|needs| self.documents.is_in(ask.document, needs.language))
            .then_some("it gives no inlay hints for this language")
    }

    /// What `result`, the hints `ask` asked for, request `id`, gave: placed in the text asked
    /// about, in the order of their offsets, those at one place in the server's order.
    pub(super) fn hinted(&mut self, run: &Run, (id, ask): (i64, Ask), result: &Value, took: u128) {
        let AskContext::Range { start, end } = ask.context else {
            return self.fail(ask, "inlay hints are of a range".to_owned());
        };
        let Some((_, text)) = self.documents.as_sent(ask.document, ask.revision) else {
            return self.fail(ask, CHANGED.to_owned());
        };
        let place = |offset| position::from_offset(text, offset, run.encoding);
        let given = match protocol::given(result, (place(start), place(end))) {
            Ok(given) => given,
            Err(why) => return self.fail(ask, why.to_owned()),
        };
        let mut hints: Vec<Hint> = (given.into_iter())
            .map(|hint| Hint {
                offset: position::to_offset(text, hint.at, run.encoding),
                text: hint.text,
            })
            .collect();
        hints.sort_by_key(|hint| hint.offset);
        let count = match hints.len() {
            1 => "1 inlay hint".to_owned(),
            count => format!("{count} inlay hints"),
        };
        self.reporter
            .log(format!("request {id} answered with {count} in {took} ms"));
        self.reporter.answer(Answer {
            serial: ask.serial,
            document: ask.document,
            kind: ask.kind,
            revision: ask.revision,
            outcome: Ok(Answered::Hints(hints)),
        });
    }
}
