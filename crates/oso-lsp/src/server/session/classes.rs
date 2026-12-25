//! Classes of libraries on the session thread (ADR 0356, step 7): a definition whose places are
//! in no file but in a class is answered with that class's text, which the server is asked for
//! first, under the same ask, so that its end, its wait and a cancel are the ask's; and the asks
//! about such a class.
//!
//! Must not depend on: the process or the pipes; the run sends, and the reporter hands over.
//!
//! - The UI knows a class by its number. Its URI stays here: only one this server's session gave
//!   is ever sent back, and none is read as a path or logged.

use std::collections::VecDeque;

use oso_core::rope::Rope;
use serde_json::{Value, json};

use crate::limits::{CLASS_BYTES_MAX, CLASSES_MAX};
use crate::position;
use crate::protocol::{self, Located};

use super::super::{Answer, Answered, Ask, AskKind, Class};
use super::run::Run;
use super::{Asked, Session};

/// The request for a class's text.
const CONTENTS: &str = "java/classFileContents";

/// The URIs of the classes the session's answers led to, by their numbers, the latest used last.
#[derive(Debug, Default)]
pub(super) struct Classes {
    kept: VecDeque<(u64, String)>,
    /// The last number given.
    last: u64,
}

impl Classes {
    /// The number of the class at `uri`, the one it has or the next. The class used longest ago
    /// goes past [`CLASSES_MAX`].
    fn number(&mut self, uri: String) -> u64 {
        let found = self.kept.iter().position(|(_, kept)| *kept == uri);
        let entry = found
            .and_then(|at| self.kept.remove(at))
            .unwrap_or_else(|| {
                self.last += 1;
                (self.last, uri)
            });
        let number = entry.0;
        self.kept.push_back(entry);
        if self.kept.len() > CLASSES_MAX {
            self.kept.pop_front();
        }
        number
    }

    fn uri(&self, number: u64) -> Option<&str> {
        let kept = self.kept.iter().find(|(kept, _)| *kept == number);
        kept.map(|(_, uri)| uri.as_str())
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
        } else if let Some(uri) = self.classes.uri(number) {
            let uri = uri.to_owned();
            return self.ask_about(run, ask, None, Some((uri, text)));
        } else {
            "it no longer knows this class: go to it again"
        };
        self.fail(ask, why.to_owned());
        Ok(())
    }

    /// Asks for the text of the class at `place`, which answers the definition `ask`.
    pub(super) fn ask_class_text(&mut self, run: &mut Run, ask: Ask, place: Located) {
        self.reporter
            .log(format!("asked {CONTENTS} (request {})", run.next_id));
        let params = json!({"uri": place.uri});
        run.classes.insert(run.next_id, place);
        if let Err(why) = run.request(Asked::Ask(ask), CONTENTS, params, self.waits.definition) {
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
        let text = result.as_str().unwrap_or_default().to_owned();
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
                    number: self.classes.number(place.uri),
                    text,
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
        let first = classes.number("jdt://contents/a".into());
        let second = classes.number("jdt://contents/b".into());
        assert_ne!(first, second);
        assert_eq!(classes.number("jdt://contents/a".into()), first);
        for n in 1..CLASSES_MAX {
            classes.number(format!("jdt://contents/{n}"));
        }
        assert_eq!(classes.uri(second), None);
        assert_eq!(classes.uri(first), Some("jdt://contents/a"));
        assert_ne!(
            classes.number("jdt://contents/b".into()),
            second,
            "never given again"
        );
    }
}
