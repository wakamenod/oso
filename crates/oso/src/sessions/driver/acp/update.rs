//! `session/update`: what changed of an ACP session, during a turn or outside one (ADR 0341).
//!
//! Must not depend on: threads or the UI; plain functions over a parsed value.
//!
//! - An update says nothing of a turn's start or end: a prompt and its answer are those.
//! - An update of a kind not known here, or whose fields cannot be read, is [`Update::Other`].

use serde_json::{Map, Value};

use super::fields::{Change, List, MAX_FIELD, Raw, Text, change, id, list, raw, string, text};
use super::options::{self, Command, ConfigOption};
use super::tools::{self, Block, ToolCall};
use super::{MAX_NAME, name};

/// The most blocks of a compaction's summary read.
pub const MAX_BLOCKS: usize = 64;

/// A `session/update`.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub session: String,
    pub update: Update,
    /// What the agent adds to the update outside the protocol; a tool call has its own.
    pub meta: Option<Raw>,
}

/// What changed.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    /// `agent_message_chunk`: more of a reply.
    Reply(Chunk),
    /// `agent_thought_chunk`: more of its thinking.
    Thought(Chunk),
    /// `user_message_chunk`: a message of the person's, as a session loaded sends them again.
    Person(Chunk),
    /// `tool_call`: a call starts.
    Tool(Box<ToolCall>),
    /// `tool_call_update`: what changed of one.
    ToolChanged(Box<ToolCall>),
    /// `available_commands_update`: all the slash commands.
    Commands(List<Command>),
    /// `config_option_update`: all the options.
    Options(List<ConfigOption>),
    /// `session_info_update`: the session's title.
    Info {
        title: Change<Text>,
    },
    /// `usage_update`: how much of the context window is used, and what the session cost.
    Usage {
        used: u64,
        size: u64,
        cost: Option<Cost>,
    },
    /// `compaction_update`: where a compaction is.
    Compaction(Compaction),
    /// `compaction_summary_chunk`: more of the summary of the compaction `id`.
    Summary {
        id: String,
        block: Block,
    },
    Other(String),
}

/// Part of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    /// The message it is part of, if it says so in an id that can be used.
    pub message: Option<String>,
    pub block: Block,
}

/// What a session cost so far.
#[derive(Clone, Debug, PartialEq)]
pub struct Cost {
    /// Finite and not negative.
    pub amount: f64,
    pub currency: String,
}

/// A compaction of the conversation, or what changed of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compaction {
    pub id: String,
    pub stage: Stage,
    /// Its summary whole, in place of what came of it before.
    pub summary: Change<List<Block>>,
    pub error: Change<Text>,
}

/// Where a compaction is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Running,
    Completed,
    Failed,
    Cancelled,
    Other(String),
}

/// The parameters of a `session/update`; `None` when it names no session or holds no update.
pub(super) fn notice(params: &Map<String, Value>) -> Option<Notice> {
    let object = params.get("update")?.as_object()?;
    Some(Notice {
        session: id(params, "sessionId")?,
        update: update(object),
        meta: raw(object, "_meta"),
    })
}

/// What an update says.
pub(in crate::sessions::driver) fn update(object: &Map<String, Value>) -> Update {
    let kind = string(object, "sessionUpdate").unwrap_or_default();
    let known = match kind {
        "agent_message_chunk" => chunk(object).map(Update::Reply),
        "agent_thought_chunk" => chunk(object).map(Update::Thought),
        "user_message_chunk" => chunk(object).map(Update::Person),
        "tool_call" => tools::call(object).map(|call| Update::Tool(Box::new(call))),
        "tool_call_update" => tools::call(object).map(|call| Update::ToolChanged(Box::new(call))),
        "available_commands_update" => options::commands(object).map(Update::Commands),
        "config_option_update" => options::read(object).map(Update::Options),
        "session_info_update" => Some(Update::Info {
            title: change(object, "title", || text(object, "title", MAX_FIELD)),
        }),
        "usage_update" => usage(object),
        "compaction_update" => compaction(object).map(Update::Compaction),
        "compaction_summary_chunk" => id(object, "compactionId")
            .zip(content(object))
            .map(|(id, block)| Update::Summary { id, block }),
        _ => None,
    };
    known.unwrap_or_else(|| Update::Other(name(kind)))
}

fn content(object: &Map<String, Value>) -> Option<Block> {
    object.get("content")?.as_object().map(tools::block)
}

fn chunk(object: &Map<String, Value>) -> Option<Chunk> {
    Some(Chunk {
        message: id(object, "messageId"),
        block: content(object)?,
    })
}

fn usage(object: &Map<String, Value>) -> Option<Update> {
    let count = |key: &str| object.get(key).and_then(Value::as_u64);
    let cost = object.get("cost").and_then(Value::as_object);
    Some(Update::Usage {
        used: count("used")?,
        size: count("size")?,
        cost: cost.and_then(|cost| {
            Some(Cost {
                amount: (cost.get("amount")?.as_f64())
                    .filter(|amount| amount.is_finite() && *amount >= 0.0)?,
                currency: name(string(cost, "currency")?),
            })
        }),
    })
}

fn compaction(object: &Map<String, Value>) -> Option<Compaction> {
    Some(Compaction {
        id: id(object, "compactionId")?,
        stage: match string(object, "status")? {
            "in_progress" => Stage::Running,
            "completed" => Stage::Completed,
            "failed" => Stage::Failed,
            "cancelled" => Stage::Cancelled,
            other => Stage::Other(name(other)),
        },
        summary: change(object, "summary", || {
            list(object, "summary", MAX_BLOCKS, |block| {
                Some(tools::block(block))
            })
        }),
        error: change(object, "error", || text(object, "error", 4 * MAX_NAME)),
    })
}
