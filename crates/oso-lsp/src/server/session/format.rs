//! A document's formatting on the session thread (ADR 0192, step 5): asked only of a server that
//! formats, with the indentation the UI gives, and its answer placed in the text it was asked
//! about.
//!
//! Must not depend on: the process or the pipes; the run sends, and the reporter hands over.
//!
//! - The answer is placed whole or not at all, against the revision asked about: a document
//!   whose text changed while the server answered refuses it, as its ranges were the server's
//!   for the text before.
//! - `*LSP*` gets the count only: an edit's text may quote what the server read.

use serde_json::Value;

use crate::position;
use crate::protocol;

use super::super::{Answer, Answered, Ask, AskKind, OpenEdit};
use super::Session;
use super::run::Run;

/// Why a format whose document changed while the server answered is not placed.
const CHANGED: &str = "the buffer changed while formatting";

impl Session {
    /// Why `ask` fails at once, without a request: a format of a server that does not format, or
    /// not the document's language.
    pub(super) fn format_refused(&self, run: &Run, ask: &Ask) -> Option<&'static str> {
        if ask.kind != AskKind::Format {
            return None;
        }
        if !run.formatting.offers {
            return Some("it does not format");
        }
        (self.start.needs)
            .is_some_and(|needs| {
                !needs.formats && self.documents.is_in(ask.document, needs.language)
            })
            .then_some("it does not format this language")
    }

    /// What `result`, the format `ask` asked, request `id`, gave: its edits placed in the text
    /// asked about.
    pub(super) fn formatted(
        &mut self,
        run: &Run,
        (id, ask): (i64, Ask),
        result: &Value,
        took: u128,
    ) {
        // A stale answer is refused before its edits are read.
        if self.documents.as_sent(ask.document, ask.revision).is_none() {
            return self.fail(ask, CHANGED.to_owned());
        }
        let edits = match protocol::formatted(result) {
            Ok(Some(edits)) => edits,
            Ok(None) => {
                self.reporter
                    .log(format!("request {id} gave no formatting in {took} ms"));
                return self.reporter.answer(Answer {
                    serial: ask.serial,
                    document: ask.document,
                    kind: ask.kind,
                    revision: ask.revision,
                    outcome: Ok(Answered::NotFormatted),
                });
            }
            Err(why) => return self.fail(ask, why.to_owned()),
        };
        let Some((_, text)) = self.documents.as_sent(ask.document, ask.revision) else {
            return self.fail(ask, CHANGED.to_owned());
        };
        let edits: Vec<_> = (edits.into_iter())
            .map(|(start, end, new)| (position::to_range(text, start, end, run.encoding), new))
            .collect();
        let count = match edits.len() {
            1 => "1 edit".to_owned(),
            count => format!("{count} edits"),
        };
        self.reporter
            .log(format!("request {id} formatted with {count} in {took} ms"));
        self.reporter.answer(Answer {
            serial: ask.serial,
            document: ask.document,
            kind: ask.kind,
            revision: ask.revision,
            outcome: Ok(Answered::Formatted(OpenEdit {
                document: ask.document,
                revision: ask.revision,
                edits,
            })),
        });
    }
}
