//! Classes of libraries on the session thread (ADR 0356, step 7; ADR 0359, step 6): a definition
//! whose places are in no file but in a class is answered with that class's text, which the server
//! is asked for first, under the same ask, so that its end, its wait and a cancel are the ask's;
//! and the asks about such a class.
//!
//! Must not depend on: the process or the pipes; the run sends, and the reporter hands over.
//!
//! - The UI knows a class by its number. Its URI stays here: only one this server's session gave
//!   is ever sent back, and none is read as a path or logged.
//! - A server that answers about a class only while that is open to it has it open for as long as
//!   an ask about it waits, so none outlives its buffer. It is none of the documents: it goes by
//!   the server's own URI, never a file's, its text never changes, and no diagnostics are asked for.

use std::collections::VecDeque;

use oso_core::rope::Rope;
use serde_json::{Value, json};

use crate::limits::{CLASS_BYTES_MAX, CLASSES_MAX};
use crate::position;
use crate::protocol::{self, ClassText, Located};

use super::super::{Answer, Answered, Ask, AskKind, Class};
use super::run::Run;
use super::{Asked, Session};

/// A class an answer led to.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    number: u64,
    uri: String,
    /// As the server spelled it.
    language: String,
}

/// The classes the session's answers led to, the latest used last.
#[derive(Debug, Default)]
pub(super) struct Classes {
    kept: VecDeque<Kept>,
    /// The last number given.
    last: u64,
}

impl Classes {
    /// The number of the class at `uri`, the one it has or the next. The class used longest ago
    /// goes past [`CLASSES_MAX`].
    fn number(&mut self, uri: String, language: &str) -> u64 {
        let found = self.kept.iter().position(|kept| kept.uri == uri);
        let number = if let Some(kept) = found.and_then(|at| self.kept.remove(at)) {
            kept.number
        } else {
            self.last += 1;
            self.last
        };
        self.kept.push_back(Kept {
            number,
            uri,
            language: language.to_owned(),
        });
        if self.kept.len() > CLASSES_MAX {
            self.kept.pop_front();
        }
        number
    }

    fn of(&self, number: u64) -> Option<&Kept> {
        self.kept.iter().find(|kept| kept.number == number)
    }
}

impl Session {
    /// An ask about the class `number` of a library, whose text is `text`.
    pub(super) fn ask_class(
        &mut self,
        run: &mut Run,
        (ask, number, text): (Ask, u64, Rope),
    ) -> Result<(), String> {
        let asks = matches!(
            ask.kind,
            AskKind::Definition | AskKind::References | AskKind::Implementation | AskKind::Hover
        );
        let why = if !asks {
            "a library's class is only read"
        } else if let Some(class) = self.classes.of(number).cloned() {
            self.open_class(run, ask.document, (&class, &text))?;
            return self.ask_about(run, ask, None, Some((class.uri, text)));
        } else {
            "it no longer knows this class: go to it again"
        };
        self.fail(ask, why.to_owned());
        Ok(())
    }

    /// Opens `class` with `text` to the server, for an ask about it by `document`, if the server
    /// answers only so. `Err` says why it stops the server.
    fn open_class(
        &self,
        run: &mut Run,
        document: u64,
        (class, text): (&Kept, &Rope),
    ) -> Result<(), String> {
        let asks_open = self.start.shows_classes.is_some_and(ClassText::asks_open);
        let running = run.ready && run.stopping.is_none();
        let open = run.classes_open.iter().any(|(_, uri)| *uri == class.uri);
        if !asks_open || !running || open {
            return Ok(());
        }
        run.classes_open.push((document, class.uri.clone()));
        run.send(&protocol::notification(
            "textDocument/didOpen",
            json!({"textDocument": {
                "uri": class.uri,
                "languageId": class.language,
                "version": 1,
                "text": text.to_string(),
            }}),
        ))
    }

    /// Closes the classes about which no ask waits any more, however it ended. `Err` says why it
    /// stops the server.
    pub(super) fn close_classes(run: &mut Run) -> Result<(), String> {
        if run.stopping.is_some() {
            return Ok(());
        }
        let mut at = 0;
        while let Some(&(document, _)) = run.classes_open.get(at) {
            let mut pending = run.pending.values();
            if pending
                .any(|(asked, _)| matches!(asked, Asked::Ask(ask) if ask.document == document))
            {
                at += 1;
                continue;
            }
            let (_, uri) = run.classes_open.remove(at);
            run.send(&protocol::notification(
                "textDocument/didClose",
                json!({"textDocument": {"uri": uri}}),
            ))?;
        }
        Ok(())
    }

    /// Asks for the text of the class at `place`, in the server's `way`, which answers the
    /// definition `ask`.
    pub(super) fn ask_class_text(
        &mut self,
        run: &mut Run,
        ask: Ask,
        (way, place): (ClassText, Located),
    ) {
        let declared = &run.actions.acting.commands;
        if (way.command()).is_some_and(|name| !declared.iter().any(|own| own == name)) {
            self.fail(ask, "this version gives no text of a class".to_owned());
            return;
        }
        let (method, params) = way.request(&place.uri);
        self.reporter.log(format!(
            "asked {} for a class (request {})",
            way.command().unwrap_or(method),
            run.next_id
        ));
        run.classes.insert(run.next_id, place);
        if let Err(why) = run.request(Asked::Ask(ask), method, params, self.waits.definition) {
            self.fail(ask, why);
        }
    }

    /// The text `result` of the class at `place`, which answers `ask` as request `id`.
    pub(super) fn class_text(
        &mut self,
        run: &Run,
        (id, ask): (i64, Ask),
        place: Located,
        result: &Value,
        took: u128,
    ) {
        let way = self.start.shows_classes;
        let (text, language) = way.map_or(("", ""), |way| way.read(result));
        self.reporter.log(format!(
            "request {id} answered with a class of {} bytes in {took} ms",
            text.len()
        ));
        let why = match text.len() {
            0 => "it has no text of that class".to_owned(),
            len if len > CLASS_BYTES_MAX => format!(
                "that class's text is {} KB, and oso shows at most {} KB",
                len.div_ceil(1024),
                CLASS_BYTES_MAX / 1024
            ),
            _ => {
                // As a file's line ends are read; no position is in or after a line's end.
                let text = text.replace("\r\n", "\n");
                let rope = Rope::from(text.as_str());
                let at = position::to_range(&rope, place.start, place.end, run.encoding);
                let class = Class {
                    name: protocol::class_name(&place.uri),
                    number: self.classes.number(place.uri, language),
                    text,
                    language: language.to_owned(),
                    offset: at.start,
                };
                self.reporter.answer(Answer {
                    serial: ask.serial,
                    document: ask.document,
                    kind: ask.kind,
                    revision: ask.revision,
                    outcome: Ok(Answered::Class(class)),
                });
                return;
            }
        };
        self.fail(ask, why);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_class_keeps_its_number_until_it_is_the_one_used_longest_ago() {
        let mut classes = Classes::default();
        let first = classes.number("jdt://contents/a".into(), "java");
        let second = classes.number("jdt://contents/b".into(), "java");
        assert_ne!(first, second);
        assert_eq!(classes.number("jdt://contents/a".into(), "java"), first);
        for n in 1..CLASSES_MAX {
            classes.number(format!("jdt://contents/{n}"), "java");
        }
        assert_eq!(classes.of(second), None);
        assert_eq!(classes.of(first).unwrap().uri, "jdt://contents/a");
        assert_ne!(
            classes.number("jdt://contents/b".into(), "java"),
            second,
            "never given again"
        );
    }
}
