//! A tool call's input, read into what a native session shows of it (ADR 0165): the path, the
//! command or the pattern the call works on, by the tool's name; for a tool not known here,
//! its input as JSON, cut. Nothing past this file, `card` and `request`, which read what a
//! permission card and a request's block show of it, and `todo`, which reads a `TaskUpdate`'s task (part 3e), reads a tool's input
//! as JSON.
//!
//! Must not depend on: `rows` or `render`; plain functions over a parsed value.
//!
//! - An input longer than [`MAX_INPUT`] as JSON, measured by a writer that stops at the limit,
//!   is still read for its fields, each cut, and says it was cut: a long command padded to
//!   hide its end still shows how it starts.

use serde_json::Value;

use super::{MAX_NAME, capped};
use crate::sessions::driver::event::ask::{json, pretty};
use crate::sessions::driver::event::call::{
    Called, Kind, MAX_DETAIL, MAX_FIELD, MAX_INPUT, MAX_PATH, MAX_SENT, Sent, Server, TodoCall,
    ToolInput,
};
use crate::sessions::driver::event::command::Command;
use crate::sessions::driver::hidden;

/// Call `id` of the tool `name`: its kind, and the MCP server's tool it is, if it is one's.
pub fn called(id: String, name: String) -> Called {
    let parts = (name.strip_prefix("mcp__"))
        .and_then(|rest| rest.split_once("__"))
        .filter(|(server, tool)| *server != "oso" || osos(tool));
    Called {
        id,
        server: parts.map(|(server, tool)| Server {
            name: server.to_owned(),
            tool: tool.to_owned(),
        }),
        kind: kind(&name),
        name,
    }
}

/// Whether `tool`, what a name has after `mcp__oso__`, can be a tool of oso's channel. None of
/// oso's begins with `_` or holds `__`: then the server's own name goes on, as `oso__x` does.
fn osos(tool: &str) -> bool {
    !tool.starts_with('_') && !tool.contains("__")
}

/// What the tool `name` does; [`Kind::Other`] for a name not known here.
pub fn kind(name: &str) -> Kind {
    match name {
        "Read" => Kind::Read,
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => Kind::Edit,
        "Bash" => Kind::Run,
        "Grep" | "Glob" => Kind::Search,
        "WebFetch" | "WebSearch" => Kind::Fetch,
        // `Task` is an older CLI's name of the same.
        "Agent" | "Task" => Kind::Agent,
        "AskUserQuestion" => Kind::Question,
        "ExitPlanMode" => Kind::Plan,
        "TodoWrite" | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" => Kind::Todo,
        // The name `--mcp-config` gives oso's channel.
        name if name.strip_prefix("mcp__oso__").is_some_and(osos) => Kind::Channel,
        _ => Kind::Other,
    }
}

/// How a call of `name` with the input `value` changes the to-do list, told by its name even
/// with no input.
fn todo(name: &str, value: Option<&Value>) -> Option<TodoCall> {
    match name {
        "TaskCreate" => Some(TodoCall::Create),
        "TaskUpdate" => Some(TodoCall::Update(super::todo::update(value).map(Box::new))),
        "TodoWrite" => Some(TodoCall::Write),
        _ => None,
    }
}

/// What the input `value` of a call of `name` works on.
pub fn decode(name: &str, value: Option<&Value>) -> ToolInput {
    let todo = todo(name, value);
    let Some(value) = value else {
        return ToolInput {
            todo,
            ..ToolInput::default()
        };
    };
    let cut = !fits(value, MAX_INPUT);
    let value = &*hidden::shown(name, value);
    let field = |key: &str, max: usize| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(|text| capped(text, max).0.to_owned())
    };
    let mut input = ToolInput {
        cut,
        todo,
        ..ToolInput::default()
    };
    match name {
        "Read" | "Edit" | "MultiEdit" | "Write" => input.path = field("file_path", MAX_PATH),
        "NotebookEdit" => input.path = field("notebook_path", MAX_PATH),
        "Bash" => {
            input.text = field("command", MAX_FIELD);
            let command = value.get("command").and_then(Value::as_str);
            input.command = command.map(|command| Box::new(Command::new(command, None)));
        }
        "Grep" => {
            input.matches_text = true;
            input.text = field("pattern", MAX_FIELD);
            input.path = field("path", MAX_PATH);
        }
        "Glob" => {
            input.text = field("pattern", MAX_FIELD);
            input.path = field("path", MAX_PATH);
        }
        "WebFetch" => input.text = field("url", MAX_FIELD),
        "WebSearch" => input.text = field("query", MAX_FIELD),
        "Skill" => input.text = field("skill", MAX_NAME).or_else(|| field("command", MAX_NAME)),
        "Agent" | "Task" => {
            input.agent = field("subagent_type", MAX_NAME);
            input.text = field("description", MAX_FIELD);
        }
        // Its first question; the card shows them all (step 2e-2).
        "AskUserQuestion" => {
            input.question = value
                .get("questions")
                .and_then(|questions| questions.get(0))
                .and_then(|question| question.get("question"))
                .and_then(Value::as_str)
                .map(|text| capped(text, MAX_FIELD).0.to_owned());
        }
        "TodoWrite" => {
            input.items = value.get("todos").and_then(Value::as_array).map(Vec::len);
        }
        // Its caption, or else its first file, on its line (ADR 0318).
        "SendUserFile" => {
            let sent = sent(value);
            input.text = (sent.caption.clone()).or_else(|| sent.files.first().cloned());
            input.sent = Some(Box::new(sent));
        }
        _ => {
            input.text = value
                .as_object()
                .and_then(|object| object.values().find_map(Value::as_str))
                .map(|text| capped(text, MAX_FIELD).0.to_owned());
            input.detail = (!value.is_null()).then(|| json_cut(value, MAX_DETAIL));
        }
    }
    // Shown as any tool's, and read for a wake too (ADR 0302).
    if name == "SendMessage" {
        input.to = field("to", MAX_NAME);
    }
    input
}

/// What the input `value` of a `SendUserFile` call sends: its paths, its caption and whether
/// it attaches them. An entry of `files` that is not a string is no file.
fn sent(value: &Value) -> Sent {
    let paths = (value.get("files").and_then(Value::as_array))
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    let mut sent = Sent::default();
    for path in paths {
        if sent.files.len() == MAX_SENT {
            sent.more += 1;
        } else {
            sent.files.push(capped(path, MAX_PATH).0.to_owned());
        }
    }
    sent.caption = (value.get("caption").and_then(Value::as_str))
        .filter(|caption| !caption.trim().is_empty())
        .map(|caption| capped(caption, MAX_FIELD).0.to_owned());
    sent.attach = value.get("display").and_then(Value::as_str) == Some("attach");
    sent
}

/// A writer that keeps nothing and fails once more than its bytes were written.
struct Counter(usize);

impl std::io::Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len())
            .ok_or(std::io::ErrorKind::FileTooLarge)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Whether `value` takes at most `max` bytes as JSON.
pub(super) fn fits(value: &Value, max: usize) -> bool {
    serde_json::to_writer(Counter(max), value).is_ok()
}

/// `value` as indented JSON, if that takes at most `max` bytes.
pub(super) fn indented(value: &Value, max: usize) -> Option<String> {
    let (text, cut) = pretty(value, max);
    (!cut).then_some(text)
}

/// `value` as JSON, cut to at most `max` bytes at a character, never written whole.
fn json_cut(value: &Value, max: usize) -> String {
    json(value, max, false).0
}
