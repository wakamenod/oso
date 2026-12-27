//! What a session says of itself as every driver gives it (ADR 0341): that it is ready, with which
//! model and where, and what an agent it started is doing.
//!
//! Must not depend on: JSON, a backend's lines, threads or the UI; plain types.
//!
//! - What only one backend says beside these, such as Claude's capabilities and slash commands,
//!   stays with that driver's own event.

/// The session is ready for a turn. A field its backend does not say is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ready {
    /// Its conversation's id, which may not be the one oso started.
    pub conversation: String,
    pub directory: String,
    pub model: String,
    /// The agent program's version.
    pub version: String,
    /// The ids of the messages of oso's its turn was started with, where it says them (ADR 0303).
    pub took: Box<[String]>,
}

/// How an agent or a task ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    Done,
    Failed,
    /// It was stopped, or its backend does not say how it ended.
    Other,
}

/// An agent or a task that a tool call started, at work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Child {
    /// The call that started it, if it says.
    pub call: Option<String>,
    /// What it is doing now, or what it is for.
    pub doing: Option<String>,
    /// How it ended, once it is over.
    pub over: Option<Over>,
}
