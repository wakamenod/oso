//! The events every driver gives of its session, named for what the rows and the state need and
//! not for a backend's lines (ADR 0341, section 2): today an agent's message, whole or as it
//! streams, with its text and thinking, what it asks the person, how its turns end, and what the
//! session says of itself.
//!
//! Must not depend on: JSON, but for the one value `ask` says it hands back; threads or the UI;
//! a backend's lines, but for what [`Event`] says is Claude's; plain types.
//!
//! - [`Event`] is the one type a reader gives. What only Claude says is its [`Event::Claude`], or
//!   a field that says so beside what is common, as one line is one event.
//! - One line that holds a message is one [`Message`], whatever it holds: the message's id, its
//!   line's id and its blocks stay together, in their order (ADR 0341, "As built, step 2b").
//! - A driver whose backend numbers no blocks numbers them itself, as its reader may keep state.
//! - `call` holds what a tool call and its result say, `command` the command one runs and how it ended, `ask` what the person is asked, `images` the
//!   pictures messages bring, `incoming` what the agent was given, `turn` how a turn goes and ends, `session` that a
//!   session is ready and what an agent it started does, `options` what it can be set to.
//! - A message holds its [`Usage`], as one line is one event; a driver whose backend says it in a
//!   line of its own gives it in an event of its own.

pub mod ask;
pub mod call;
pub mod command;
pub mod images;
pub mod incoming;
pub mod options;
pub mod session;
pub mod turn;

use super::claude::wire::{Init, LocalCommand, Own, remote};
use call::{Called, Refused, ToolInput};
use incoming::Incoming;
use options::{Command, Options};
use session::{Child, Ready};
use turn::{Compacted, Status, TurnEnded};

/// The longest line read of an agent's, in bytes (ADR 0165, "Code"): as much as a session's host passes
/// on (ADR 0312).
pub const MAX_LINE: usize = 16 << 20;
/// The most of a message's text, a thinking block's or a tool result's kept, in bytes.
pub const MAX_TEXT: usize = 1 << 20;
/// The most of a name, an id, a model or a reason kept, in bytes.
pub const MAX_NAME: usize = 256;

/// What one line of a session's stream says.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The session is ready for a turn, and what only Claude says of it.
    Ready { ready: Ready, init: Init },
    /// What the agent is at, and the permission mode it gives, if it gives one (ADR 0165, part 3a).
    Status {
        status: Status,
        mode: Option<String>,
    },
    /// The conversation was compacted.
    Compacted(Compacted),
    /// A tool call was refused before it ran.
    Denied(Refused),
    /// All the session can be set to while it runs, and what is in force (ADR 0341, step 8.1).
    Options(Box<Options>),
    /// oso's own change of one is over, after the [`Event::Options`] it gave: why the backend refused it, if
    /// it did, in its words, which may be none.
    WasSet { refused: Option<String> },
    /// All the slash commands the backend lists, where it says them so.
    Commands(Vec<Command>),
    /// What an agent or a task that a tool call started does.
    Child(Child),
    /// How many tasks run in the background now, such as a shell, an agent or a `Monitor` a tool
    /// call left running.
    Background { tasks: usize },
    /// Part of a message as it streams.
    Partial(Partial),
    /// A message of the agent's, whole.
    Message(Message),
    /// What the agent was given: a message it took, or its tools' results.
    User {
        message: Incoming,
        /// Where Claude's line says it came from: a claim, which `native::remote` judges and
        /// nothing else reads (ADR 0181).
        origin: remote::Origin,
    },
    /// The agent started a turn with no message of oso's (ADR 0341, section 10).
    TurnStarted,
    /// A turn ended, `local` where it was a command's that Claude Code ran itself.
    TurnEnded {
        turn: TurnEnded,
        local: Option<LocalCommand>,
    },
    /// A request of the agent's, a call that would ask among them (ADR 0195). A [`Reply`](ask::Reply)
    /// answers it.
    Request(Box<ask::Request>),
    /// A request with no id oso can answer by.
    RequestUnread,
    /// The agent withdrew its request of that id, `None` for one it does not name readably
    /// (ADR 0195).
    Cancel(Option<String>),
    /// What only Claude says.
    Claude(Own),
    /// What only opencode says, or no other event says whole.
    Opencode(Box<super::opencode::reader::Own>),
    /// A message oso wrote to the agent, as the host's log gives it back to the oso that attached
    /// it (ADR 0312, step 4b): never a line of the agent's.
    Wrote(String),
    /// As [`Event::Wrote`], one sent into the turn under way, with the id oso gave it (ADR 0303).
    #[cfg_attr(not(unix), allow(dead_code, reason = "hosts run on Unix only"))]
    Steered { text: String, id: String },
    /// What became of a message sent into the turn under way, where the backend's own answer says it
    /// (ADR 0303, step 2 on opencode). Claude Code's are read or dropped by id in other events.
    Steer(Steer),
    /// A line of a known shape that shows nothing, named by its type and subtype.
    Other(String),
    /// A line that cannot be read: its length.
    Unreadable { bytes: usize },
}

impl Event {
    /// The ids of the messages sent into a turn that this says were dropped unread (ADR 0303).
    pub fn dropped(&self) -> &[String] {
        match self {
            Self::Claude(Own::Answer(answer)) if answer.error.is_none() => &answer.dropped,
            _ => &[],
        }
    }
}

/// What became of a message sent into a turn, by the id its send gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Steer {
    /// The turn has it, and may not have read it.
    Joined(String),
    /// No turn took it. `again`: it was so before this oso took the session over, and nothing in the host's log
    /// says that it was sent since.
    NotTaken { id: String, again: bool },
    /// The backend's answer does not say whether it was taken.
    Unsaid(String),
    /// One that joined was read.
    Read(String),
    /// A turn ended, and one that joined was not read, for certain if `sure`: the backend keeps it for the
    /// next turn.
    Unread { id: String, sure: bool },
}

/// A message of the agent's, whole.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: String,
    /// Its line's id in the conversation, which the transcript's line of it has too (ADR 0165,
    /// step 5).
    pub uuid: Option<String>,
    /// The tool call whose subagent it comes from, if any.
    pub parent: Option<String>,
    pub blocks: Vec<Block>,
    /// `None` for one no model wrote, such as the reply of a command the backend ran itself.
    pub usage: Option<Usage>,
}

/// What a message took of its model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// The model that wrote it; empty where the backend does not say.
    pub model: String,
    /// The tokens the conversation held as its request read it, where it says them (ADR 0165,
    /// part 3a).
    pub context_tokens: Option<u64>,
}

/// A block of a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Text(String),
    /// Thinking: its text, which may be empty, and how long it took.
    Thinking {
        text: String,
        millis: Option<u64>,
    },
    /// A tool call: which tool it is of and what its input works on. It stays a block of its
    /// message, as one line is one event.
    ToolUse {
        call: Called,
        /// Boxed, as it is much larger than any other block.
        input: Box<ToolInput>,
    },
    Other,
}

/// Part of a message as it streams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partial {
    /// The id of the message it is part of.
    pub message_id: String,
    /// The tool call whose subagent it comes from, if any.
    pub parent: Option<String>,
    pub part: Part,
}

/// What came of a message that streams; `index` is its block's place among the message's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// A block starts.
    Start { index: u64, block: BlockKind },
    /// More of a block's text, thinking or input.
    Delta { index: u64, text: String },
    /// A block ended.
    Stop { index: u64 },
    /// The message starts. No more comes of an earlier one of the same agent that did not end: it
    /// broke off.
    Message,
    /// Anything else, such as the message's own end.
    Other,
}

/// What kind of block starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Text,
    Thinking,
    ToolUse(Called),
    Other,
}
