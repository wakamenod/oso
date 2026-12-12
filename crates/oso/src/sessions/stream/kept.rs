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

use std::collections::VecDeque;

use crate::carry::native_carried::MAX_ASKS;
use crate::sessions::native::wire::control::INITIALIZE;
use crate::sessions::native::wire::{Block, Event, permission};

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
    /// The last `can_use_tool` lines, by their request ids, the oldest first.
    asks: VecDeque<(String, String)>,
}

impl Kept {
    /// The line that asked request `id`, if it is one of the last kept.
    pub fn ask(&self, id: &str) -> Option<&str> {
        (self.asks.iter()).find_map(|(asked, line)| (asked == id).then_some(line.as_str()))
    }

    /// Notes `line`, which reads as `event`.
    pub(super) fn note(&mut self, line: &[u8], event: &Event) {
        let text = || String::from_utf8(line.to_vec()).ok();
        match event {
            Event::Init(_) => self.init = text().or(self.init.take()),
            Event::Answer(answer) if answer.id == Some(INITIALIZE) => {
                self.control = text().or(self.control.take());
            }
            Event::Assistant(assistant) if assistant.parent.is_none() => {
                let called = assistant.blocks.iter().rev().find_map(|block| match block {
                    Block::ToolUse { id, name, .. } if name == "TodoWrite" => Some(id),
                    _ => None,
                });
                if let (Some(id), Some(text)) = (called, text()) {
                    self.call = Some((id.clone(), text));
                }
            }
            Event::Request(request) => {
                if let (permission::Request::Asked(asked), Some(text)) = (&**request, text()) {
                    self.asks.retain(|(id, _)| *id != asked.request_id);
                    if self.asks.len() == MAX_ASKS {
                        self.asks.pop_front();
                    }
                    self.asks.push_back((asked.request_id.clone(), text));
                }
            }
            Event::User(user) if user.parent.is_none() && user.todo.is_some() => {
                let [result] = &user.results[..] else {
                    return;
                };
                let answers = (self.call.as_ref()).is_some_and(|(id, _)| *id == result.tool_use_id);
                if let (true, Some(done)) = (answers && !result.error, text())
                    && let Some((_, call)) = self.call.take()
                {
                    self.todo = Some(format!("{call}\n{done}"));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Kept;
    use crate::sessions::native::wire::parse;

    fn note(kept: &mut Kept, line: &str) {
        kept.note(line.as_bytes(), &parse(line.as_bytes()));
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
}
