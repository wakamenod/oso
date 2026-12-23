//! What a native session's reader keeps of the CLI's own lines for `oso-restart` (ADR 0281,
//! section 2): the lines the new instance reads again, as they were written, to make the
//! session as the stream made it here.
//!
//! Must not depend on: the UI thread; the reader notes each line here before it hands it on.
//!
//! - The last `system/init` line, and the answer to `initialize`.
//! - The last `TodoWrite` call of the main thread, and its result once it came: the to-do
//!   strip is read again from the two (question 1, (a)). `TaskCreate` and `TaskUpdate` build a
//!   list over many calls and are not kept.
//! - Each `can_use_tool` line, by its request id, the last [`MAX_ASKS`]: the app carries those
//!   still open, from which the new instance makes their cards again (section 2).
//! - On a stream through a host (ADR 0312, step 3b), each line kept by its number in the host's
//!   log too, which the reader pins there, at most [`KEPT_LINES`] at once.

use std::collections::VecDeque;

use oso_session_host::limits::MAX_PINS;

use crate::carry::native_carried::MAX_ASKS;
use crate::sessions::driver::Driver;
use crate::sessions::driver::event::Block;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::ask::Request;
use crate::sessions::driver::event::call::TodoCall;

/// The most lines kept at once: the init, the answer to `initialize`, the to-do call waiting
/// for its result, the call and result kept, and the asks.
pub(super) const KEPT_LINES: usize = 5 + MAX_ASKS;
// A host pins every line kept.
const _: () = assert!(KEPT_LINES <= MAX_PINS);

/// The CLI's lines the reader kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// The last `system/init` line.
    pub init: Option<String>,
    /// The CLI's answer to `initialize`.
    pub control: Option<String>,
    /// The last `TodoWrite` call's line and its result's, one a line, once the result came.
    pub todo: Option<String>,
    /// The last `TodoWrite` call, by its id, until its result comes.
    call: Option<(String, String)>,
    /// The last `can_use_tool` lines, by their request ids, the oldest first, with their
    /// numbers in a host's log.
    asks: VecDeque<(String, String, Option<u64>)>,
    /// The numbers in a host's log of the lines above, on a stream through one.
    seqs: Seqs,
}

/// The numbers of the kept lines in a host's log: the lines it pins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Seqs {
    init: Option<u64>,
    control: Option<u64>,
    /// The call's and its result's.
    todo: [Option<u64>; 2],
    call: Option<u64>,
}

impl Kept {
    /// The line that asked request `id`, if it is one of the last kept.
    pub fn ask(&self, id: &str) -> Option<&str> {
        (self.asks.iter()).find_map(|(asked, line, _)| (asked == id).then_some(line.as_str()))
    }

    /// How many bytes its lines take, those no restart carries among them.
    pub fn len(&self) -> usize {
        let lines = [&self.init, &self.control, &self.todo];
        (lines.into_iter().flatten().map(String::len))
            .chain(self.asks.iter().map(|(_, line, _)| line.len()))
            .sum()
    }

    /// The numbers in a host's log of every line kept, at most [`KEPT_LINES`].
    #[cfg_attr(not(unix), allow(dead_code, reason = "hosts run on Unix only"))]
    pub(super) fn pins(&self) -> Vec<u64> {
        let Seqs {
            init,
            control,
            todo: [called, done],
            call,
        } = self.seqs;
        let asks = self.asks.iter().map(|(_, _, seq)| *seq);
        let mut pins: Vec<u64> = ([init, control, called, done, call].into_iter())
            .chain(asks)
            .flatten()
            .collect();
        pins.sort_unstable();
        pins.dedup();
        pins
    }

    /// Notes `line`, which `driver` reads as `event`, line `seq` of a host's log on a stream through
    /// one.
    pub(super) fn note(&mut self, driver: Driver, line: &[u8], event: &Event, seq: Option<u64>) {
        let text = || String::from_utf8(line.to_vec()).ok();
        match event {
            Event::Ready { .. } => {
                if let Some(text) = text() {
                    self.init = Some(text);
                    self.seqs.init = seq;
                }
            }
            event if driver.answers_first(event) => {
                if let Some(text) = text() {
                    self.control = Some(text);
                    self.seqs.control = seq;
                }
            }
            Event::Message(assistant) if assistant.parent.is_none() => {
                let called = assistant.blocks.iter().rev().find_map(|block| match block {
                    Block::ToolUse { call, input } if input.todo == Some(TodoCall::Write) => {
                        Some(&call.id)
                    }
                    _ => None,
                });
                if let (Some(id), Some(text)) = (called, text()) {
                    self.call = Some((id.clone(), text));
                    self.seqs.call = seq;
                }
            }
            Event::Request(request) => {
                if let (Request::Asked(asked), Some(text)) = (&**request, text()) {
                    self.asks.retain(|(id, _, _)| *id != asked.request_id);
                    if self.asks.len() == MAX_ASKS {
                        self.asks.pop_front();
                    }
                    self.asks.push_back((asked.request_id.clone(), text, seq));
                }
            }
            Event::User { message, .. } if message.parent.is_none() && message.todo.is_some() => {
                let [result] = &message.results[..] else {
                    return;
                };
                let answers = (self.call.as_ref()).is_some_and(|(id, _)| *id == result.tool_use_id);
                if let (true, Some(done)) = (answers && !result.error, text())
                    && let Some((_, call)) = self.call.take()
                {
                    self.todo = Some(format!("{call}\n{done}"));
                    self.seqs.todo = [self.seqs.call.take(), seq];
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Kept;
    use crate::sessions::driver::Driver;
    use crate::sessions::driver::claude::wire::parse;

    fn note(kept: &mut Kept, line: &str) {
        kept.note(
            Driver::Claude,
            line.as_bytes(),
            &parse(line.as_bytes()),
            None,
        );
    }

    /// The reader keeps the last init, the answer to `initialize`, and the last to-do call
    /// with its result, as the CLI wrote them; nothing else (ADR 0281).
    #[test]
    fn the_reader_keeps_the_lines_the_new_instance_reads_again() {
        let mut kept = Kept::default();
        let init = |model: &str| {
            format!(
                r#"{{"type":"system","subtype":"init","cwd":"/w","session_id":"s","model":"{model}"}}"#
            )
        };
        note(&mut kept, &init("a"));
        note(&mut kept, &init("b"));
        assert_eq!(kept.init, Some(init("b")));
        let answer = r#"{"type":"control_response","response":{"subtype":"success","request_id":"oso-0","response":{}}}"#;
        note(&mut kept, answer);
        assert_eq!(kept.control.as_deref(), Some(answer));
        let other = r#"{"type":"control_response","response":{"subtype":"success","request_id":"oso-7","response":{}}}"#;
        note(&mut kept, other);
        assert_eq!(kept.control.as_deref(), Some(answer));

        let call = r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"TodoWrite","input":{"todos":[{"content":"Read","status":"in_progress","activeForm":"Reading"}]}}]}}"#;
        let done = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]},"tool_use_result":{"oldTodos":[],"newTodos":[{"content":"Read","status":"in_progress","activeForm":"Reading"}]}}"#;
        note(&mut kept, call);
        assert_eq!(kept.todo, None, "no result yet");
        note(&mut kept, done);
        assert_eq!(kept.todo, Some(format!("{call}\n{done}")));
        // Another tool's result is not the list's.
        let ls = r#"{"type":"assistant","message":{"id":"m2","content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"ls"}}]}}"#;
        note(&mut kept, ls);
        assert_eq!(kept.todo, Some(format!("{call}\n{done}")));
    }

    /// Through a host, each line kept is pinned by its number, and a line replaced is not.
    #[test]
    fn the_lines_kept_are_the_ones_pinned() {
        let mut kept = Kept::default();
        let at = |kept: &mut Kept, line: &str, seq: u64| {
            kept.note(
                Driver::Claude,
                line.as_bytes(),
                &parse(line.as_bytes()),
                Some(seq),
            );
        };
        let init = r#"{"type":"system","subtype":"init","cwd":"/w","session_id":"s","model":"a"}"#;
        at(&mut kept, init, 1);
        at(&mut kept, init, 4);
        let call = r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"TodoWrite","input":{"todos":[]}}]}}"#;
        at(&mut kept, call, 5);
        assert_eq!(kept.pins(), [4, 5]);
        let done = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]},"tool_use_result":{"oldTodos":[],"newTodos":[]}}"#;
        at(&mut kept, done, 6);
        assert_eq!(kept.pins(), [4, 5, 6]);
        let ask = r#"{"type":"control_request","request_id":"q1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"make"},"tool_use_id":"t9"}}"#;
        at(&mut kept, ask, 8);
        assert_eq!(kept.pins(), [4, 5, 6, 8]);
        // A stream through no host pins nothing.
        let mut plain = Kept::default();
        note(&mut plain, init);
        assert!(plain.pins().is_empty());
    }

    /// Each `can_use_tool` line is kept by its request id, the last ones only.
    #[test]
    fn the_reader_keeps_the_last_asks_lines() {
        let mut kept = Kept::default();
        let ask = |n: usize| {
            format!(
                r#"{{"type":"control_request","request_id":"q{n}","request":{{"subtype":"can_use_tool","tool_name":"Bash","input":{{"command":"make"}},"tool_use_id":"t{n}"}}}}"#
            )
        };
        for n in 0..=super::MAX_ASKS {
            note(&mut kept, &ask(n));
        }
        assert_eq!(kept.ask("q0"), None, "past the last ones");
        assert_eq!(kept.ask("q1"), Some(ask(1).as_str()));
        assert_eq!(kept.ask("q16"), Some(ask(16).as_str()));
    }

    /// The numbers of the lines kept after each line of the streams made for ADR 0341's step 2,
    /// where they changed: a restart reads these lines again, so which they are stays the same.
    #[test]
    fn the_lines_kept_of_the_made_streams_stay_the_same() {
        let mut said = Vec::new();
        for (name, lines) in [
            ("tools", include_str!("../native/fixtures/made/tools.jsonl")),
            (
                "requests",
                include_str!("../native/fixtures/made/requests.jsonl"),
            ),
            ("turns", include_str!("../native/fixtures/made/turns.jsonl")),
        ] {
            let mut kept = Kept::default();
            let mut before = kept.pins();
            for (seq, line) in (1..).zip(lines.lines()) {
                kept.note(
                    Driver::Claude,
                    line.as_bytes(),
                    &parse(line.as_bytes()),
                    Some(seq),
                );
                let pins = kept.pins();
                if pins != before {
                    said.push(format!("{name} {seq}: {pins:?}"));
                    before = pins;
                }
            }
        }
        insta::assert_snapshot!(said.join("\n"));
    }
}
