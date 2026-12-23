//! The events every driver gives of its session, named for what the rows and the state need and
//! not for a backend's lines (ADR 0341, section 2): today an agent's message, whole or as it
//! streams, with its text and thinking, what it asks the person, how its turns end, and what the
//! session says of itself.
//!
//! Must not depend on: JSON, but for the one value `ask` says it hands back; a backend's lines,
//! threads or the UI; plain types.
//!
//! - One line that holds a message is one [`Message`], whatever it holds: the message's id, its
//!   line's id and its blocks stay together, in their order (ADR 0341, "As built, step 2b").
//! - A driver whose backend numbers no blocks numbers them itself, as its reader may keep state.
//! - `call` holds what a tool call and its result say, `ask` what the person is asked, `images` the
//!   pictures messages bring, `incoming` what the agent was given, `turn` how a turn goes and ends, `session` that a
//!   session is ready and what an agent it started does.
//! - A message holds its [`Usage`], as one line is one event; a driver whose backend says it in a
//!   line of its own gives it in an event of its own.

pub mod ask;
pub mod call;
pub mod images;
pub mod incoming;
pub mod session;
pub mod turn;

use call::{Called, ToolInput};

/// The most of a message's text, a thinking block's or a tool result's kept, in bytes.
pub const MAX_TEXT: usize = 1 << 20;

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
    /// Anything else, such as the message's own start or end.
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
