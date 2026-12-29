//! The bodies of a native session's stream lines (ADR 0165): a message's blocks as it streams
//! and whole, the person's and the tools' results, a turn's result and the rate limit.
//!
//! Must not depend on: `rows` or `render`; plain functions over a parsed line.

use serde_json::{Map, Value};

use super::end::end;
use super::images::images;
use super::tools::{called, decode};
use super::{LocalCommand, RateLimit, capped, name, string, text};
use crate::carry::host_blob::MAX_RESULT;
use crate::sessions::driver::event::call::{Hunk, MAX_DIFF_BYTES, MAX_DIFF_LINES, ToolResult};
use crate::sessions::driver::event::incoming::Incoming;
use crate::sessions::driver::event::turn::{Fault, How, MAX_WINDOWS, TurnEnded};
use crate::sessions::driver::event::{Block, BlockKind, MAX_TEXT, Message, Part, Partial, Usage};

/// The model a synthetic message names: a local command's reply, which used no model.
const SYNTHETIC: &str = "<synthetic>";

pub(super) fn partial(object: &Map<String, Value>) -> Option<Partial> {
    let event = object.get("event")?.as_object()?;
    let index = || event.get("index").and_then(Value::as_u64);
    let part = match string(event, "type").as_str() {
        "content_block_start" => {
            let block = event.get("content_block")?.as_object()?;
            let block = match string(block, "type").as_str() {
                "text" => BlockKind::Text,
                "thinking" | "redacted_thinking" => BlockKind::Thinking,
                "tool_use" | "server_tool_use" => {
                    BlockKind::ToolUse(called(string(block, "id"), string(block, "name")))
                }
                _ => BlockKind::Other,
            };
            Part::Start {
                index: index()?,
                block,
            }
        }
        "content_block_delta" => {
            let delta = event.get("delta")?.as_object()?;
            let key = match string(delta, "type").as_str() {
                "text_delta" => "text",
                "thinking_delta" => "thinking",
                "input_json_delta" => "partial_json",
                _ => {
                    return Some(Partial {
                        message_id: message_id(object),
                        parent: parent(object),
                        part: Part::Other,
                    });
                }
            };
            Part::Delta {
                index: index()?,
                text: text(delta, key, MAX_TEXT).0,
            }
        }
        "content_block_stop" => Part::Stop { index: index()? },
        "message_start" => Part::Message,
        _ => Part::Other,
    };
    Some(Partial {
        message_id: message_id(object),
        parent: parent(object),
        part,
    })
}

fn message_id(object: &Map<String, Value>) -> String {
    string(object, "api_message_id")
}

/// A line's id in the conversation, if it gives one.
fn uuid(object: &Map<String, Value>) -> Option<String> {
    Some(string(object, "uuid")).filter(|id| !id.is_empty())
}

fn parent(object: &Map<String, Value>) -> Option<String> {
    Some(string(object, "parent_tool_use_id")).filter(|id| !id.is_empty())
}

pub(super) fn assistant(object: &Map<String, Value>) -> Option<Message> {
    let message = object.get("message")?.as_object()?;
    let millis = object.get("thinking_duration_ms").and_then(Value::as_u64);
    let blocks = message
        .get("content")?
        .as_array()?
        .iter()
        .filter_map(Value::as_object)
        .take(1024)
        .map(|block| match string(block, "type").as_str() {
            "text" => Block::Text(text(block, "text", MAX_TEXT).0),
            "thinking" => Block::Thinking {
                text: text(block, "thinking", MAX_TEXT).0,
                millis,
            },
            "redacted_thinking" => Block::Thinking {
                text: String::new(),
                millis,
            },
            "tool_use" | "server_tool_use" => Block::ToolUse {
                call: called(string(block, "id"), string(block, "name")),
                input: Box::new(decode(&string(block, "name"), block.get("input"))),
            },
            _ => Block::Other,
        })
        .collect();
    Some(Message {
        id: string(message, "id"),
        uuid: uuid(object),
        parent: parent(object),
        blocks,
        usage: usage(message),
    })
}

/// What `message` took of its model; `None` for a synthetic one, such as a local command's reply.
fn usage(message: &Map<String, Value>) -> Option<Usage> {
    let model = super::whole(message, "model");
    (model != SYNTHETIC).then(|| Usage {
        model,
        context_tokens: context(message.get("usage")),
    })
}

/// The tokens a request read, of its `usage`: what the context holds, as `/context` counts it
/// (measured, part 3a); `None` when it gives none of the three counts.
fn context(usage: Option<&Value>) -> Option<u64> {
    let usage = usage?.as_object()?;
    let counts = [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ];
    let counts = counts.map(|key| usage.get(key).and_then(Value::as_u64));
    counts
        .iter()
        .any(Option::is_some)
        .then(|| counts.into_iter().flatten().fold(0, u64::saturating_add))
}

/// Each model's context window, of a `result`'s `modelUsage`.
fn windows(usage: Option<&Value>) -> Vec<(String, u64)> {
    let Some(usage) = usage.and_then(Value::as_object) else {
        return Vec::new();
    };
    usage
        .iter()
        .filter_map(|(model, used)| {
            let window = used.get("contextWindow").and_then(Value::as_u64)?;
            Some((super::name(model), window))
        })
        .take(MAX_WINDOWS)
        .collect()
}

/// What a `user` line gave the agent. Where it says it came from is [`super::remote::origin`]'s.
pub(super) fn user(object: &Map<String, Value>) -> Option<Incoming> {
    let message = object.get("message")?.as_object()?;
    let is = |key| object.get(key).and_then(Value::as_bool).unwrap_or(false);
    let mut user = Incoming {
        parent: parent(object),
        uuid: uuid(object),
        taken: is("isReplay"),
        synthetic: is("isSynthetic") || is("isMeta"),
        ..Incoming::default()
    };
    match message.get("content")? {
        Value::String(content) => user.text = Some(capped(content, MAX_TEXT).0.to_owned()),
        Value::Array(blocks) => {
            let patch = patch(object.get("tool_use_result"));
            let mut texts = Vec::new();
            for block in blocks.iter().filter_map(Value::as_object).take(1024) {
                match string(block, "type").as_str() {
                    "text" => texts.push(text(block, "text", MAX_TEXT).0),
                    "tool_result" => {
                        let (text, cut) = result_text(block.get("content"));
                        let tool_use_id = string(block, "tool_use_id");
                        let parts = block.get("content").and_then(Value::as_array);
                        let images = images(parts.into_iter().flatten(), &tool_use_id);
                        let error = block.get("is_error").and_then(Value::as_bool);
                        let error = error.unwrap_or(false);
                        user.results.push(ToolResult {
                            end: end(object, &tool_use_id, error.then_some(text.as_str())),
                            tool_use_id,
                            error,
                            lines: text.lines().count(),
                            text,
                            cut,
                            patch: Vec::new(),
                            changed: (0, 0),
                            images,
                        });
                    }
                    _ => {}
                }
            }
            let found = images(blocks.iter().take(1024), user.uuid.as_deref().unwrap_or(""));
            user.images = (!found.is_empty()).then(|| Box::new(found));
            if let [only] = user.results.as_mut_slice() {
                only.changed = counts(&patch);
                only.patch = patch;
                user.todo = super::todo::done(object.get("tool_use_result"));
            }
            if !texts.is_empty() {
                user.text = Some(joined(texts.iter().map(String::as_str)).0);
            }
        }
        _ => return None,
    }
    // A message, not tool results, from another session.
    if user.results.is_empty() {
        user.peer = super::peer::of(object.get("origin"), user.text.as_deref());
    }
    Some(user)
}

/// A tool result's text: a string, or its `text` parts joined.
fn result_text(content: Option<&Value>) -> (String, bool) {
    match content {
        Some(Value::String(text)) => {
            let (text, cut) = capped(text, MAX_TEXT);
            (text.to_owned(), cut)
        }
        Some(Value::Array(parts)) => joined(
            parts
                .iter()
                .filter_map(|part| part.get("text").and_then(Value::as_str)),
        ),
        _ => (String::new(), false),
    }
}

/// `texts` joined by newlines, cut to [`MAX_TEXT`], and whether it was cut. It stops adding
/// once past the limit.
fn joined<'a>(texts: impl Iterator<Item = &'a str>) -> (String, bool) {
    let mut joined = String::new();
    for text in texts {
        if !joined.is_empty() {
            joined.push('\n');
        }
        let (part, _) = capped(text, MAX_TEXT + 1 - joined.len().min(MAX_TEXT));
        joined.push_str(part);
        if joined.len() > MAX_TEXT {
            break;
        }
    }
    let (kept, cut) = capped(&joined, MAX_TEXT);
    let kept = kept.len();
    joined.truncate(kept);
    (joined, cut)
}

/// The hunks' added and removed lines.
pub fn counts(patch: &[Hunk]) -> (usize, usize) {
    patch
        .iter()
        .flat_map(|hunk| &hunk.lines)
        .fold((0, 0), |(added, removed), line| {
            match line.as_bytes().first() {
                Some(b'+') => (added + 1, removed),
                Some(b'-') => (added, removed + 1),
                _ => (added, removed),
            }
        })
}

/// The hunks of `tool_use_result.structuredPatch`, at most [`MAX_DIFF_LINES`] lines and
/// [`MAX_DIFF_BYTES`] bytes in all.
fn patch(result: Option<&Value>) -> Vec<Hunk> {
    let Some(hunks) = result
        .and_then(Value::as_object)
        .and_then(|result| result.get("structuredPatch"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut left = MAX_DIFF_LINES;
    let mut bytes = MAX_DIFF_BYTES;
    let mut patch = Vec::new();
    for hunk in hunks.iter().filter_map(Value::as_object) {
        let number = |key| hunk.get(key).and_then(Value::as_u64).unwrap_or(0);
        let mut lines = Vec::new();
        for line in hunk
            .get("lines")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let line = capped(line, MAX_TEXT / 64).0;
            if left == 0 || line.len() > bytes {
                left = 0;
                break;
            }
            left -= 1;
            bytes -= line.len();
            // One line each: a newline in a line would start a row of its own.
            lines.push(line.replace(['\n', '\r'], " "));
        }
        // An empty hunk shows nothing: it is not kept, and counts as a line, so that no number
        // of them is walked.
        if lines.is_empty() {
            left = left.saturating_sub(1);
            if left == 0 {
                break;
            }
            continue;
        }
        patch.push(Hunk {
            old_start: number("oldStart"),
            old_lines: number("oldLines"),
            new_start: number("newStart"),
            new_lines: number("newLines"),
            lines,
        });
        if left == 0 {
            break;
        }
    }
    patch
}

/// The end of a turn that a `result` says.
pub(super) fn turn_ended(object: &Map<String, Value>) -> TurnEnded {
    TurnEnded {
        uuid: (object.get("uuid").and_then(Value::as_str))
            .filter(|uuid| !uuid.is_empty() && uuid.len() <= MAX_RESULT)
            .map(str::to_owned),
        how: how(object),
        millis: object.get("duration_ms").and_then(Value::as_u64),
        cost_usd: object.get("total_cost_usd").and_then(Value::as_f64),
        denials: object
            .get("permission_denials")
            .and_then(Value::as_array)
            .map_or(0, |all| u32::try_from(all.len()).unwrap_or(u32::MAX)),
        by_denial: false,
        conversation: string(object, "session_id"),
        took: took(object),
        windows: windows(object.get("modelUsage")),
    }
}

/// The most ids of messages read of one line.
const MAX_TOOK: usize = 64;

/// The ids of the messages a turn's line says it took.
pub(super) fn took(object: &Map<String, Value>) -> Box<[String]> {
    ids(object, "user_message_uuids")
}

/// The ids of messages that `object` lists as `name`, but any too long to be one of oso's.
pub(super) fn ids(object: &Map<String, Value>, name: &str) -> Box<[String]> {
    let ids = object.get(name).and_then(Value::as_array);
    (ids.into_iter().flatten().take(MAX_TOOK))
        .filter_map(Value::as_str)
        .filter(|id| id.len() <= super::transcript::MAX_ID)
        .map(str::to_owned)
        .collect()
}

fn is_error(object: &Map<String, Value>) -> bool {
    (object.get("is_error").and_then(Value::as_bool)).unwrap_or(false)
}

/// The kind of a failed turn, whose `subtype` may be `success` all the same.
fn fault(subtype: String) -> Fault {
    match subtype.as_str() {
        "" | "success" | "error_during_execution" => Fault::Error,
        "error_max_turns" => Fault::TurnLimit,
        "error_max_budget_usd" => Fault::BudgetLimit,
        "error_max_structured_output_retries" => Fault::BadOutput,
        _ => Fault::Other(subtype),
    }
}

/// How the turn ended: interrupted where its reason, such as `aborted_streaming`, says so, whatever
/// else it says; else as `is_error` says. Its subtype alone, such as `error_during_execution`, makes
/// it no failure.
fn how(object: &Map<String, Value>) -> How {
    let reason = string(object, "terminal_reason");
    if reason.starts_with("aborted") {
        How::Interrupted
    } else if is_error(object) {
        let kind = fault(string(object, "subtype"));
        // `max_turns` says no more than the kind read from `error_max_turns`.
        let more = matches!(kind, Fault::Error | Fault::Other(_));
        How::Failed {
            why: Some(reason).filter(|why| more && !why.is_empty() && why != "completed"),
            kind,
        }
    } else {
        How::Done
    }
}

/// The command the CLI ran itself whose turn a `result` ends, if it was one's.
pub(super) fn local_command(object: &Map<String, Value>) -> Option<LocalCommand> {
    let command = string(object, "local_command");
    (!command.is_empty()).then(|| LocalCommand {
        name: command,
        // Cut first, so that a reply with no newline is not read to its end.
        reply: (object.get("result").and_then(Value::as_str))
            .map(name)
            .and_then(|reply| reply.lines().next().map(str::to_owned))
            .unwrap_or_default(),
        went: !is_error(object) && string(object, "subtype") == "success",
    })
}

pub(super) fn rate_limit(object: &Map<String, Value>) -> RateLimit {
    let Some(info) = object.get("rate_limit_info").and_then(Value::as_object) else {
        return RateLimit::default();
    };
    let kind = string(info, "rateLimitType");
    let utilization = info
        .get("unifiedWindows")
        .and_then(Value::as_object)
        .and_then(|windows| windows.get(&kind))
        .and_then(|window| window.get("utilization"))
        .and_then(Value::as_f64);
    RateLimit {
        status: string(info, "status"),
        resets_at: info.get("resetsAt").and_then(Value::as_u64),
        utilization,
        kind,
    }
}
