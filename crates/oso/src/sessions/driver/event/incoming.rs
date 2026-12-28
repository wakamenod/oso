//! What a session's agent was given, as every driver gives it (ADR 0341): a message it took, or
//! what its tools gave back.
//!
//! Must not depend on: JSON, a backend's lines, threads or the UI; plain types.
//!
//! - **Nothing here says that a message is the person's.** The rows make it so, and only of a text
//!   oso sent for them and the backend says it took (ADR 0165), unless [`Came`] says otherwise.
//! - What a backend's line claims of where a message came from is no part of it: that stays with the
//!   driver's own event, for who judges it (`native::remote`, ADR 0181) and no one else.
//! - A message from another session is a [`Peer`]'s by what its backend marks, never by its text
//!   (ADR 0200).

use std::num::NonZeroU32;

use super::call::{Done, ToolResult};
use super::images::Images;

/// A message the agent was given, its tools' results, or both.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Incoming {
    /// The tool call whose subagent it was given to, if any.
    pub parent: Option<String>,
    /// Its line's id in the conversation, which the transcript's line of it has too (ADR 0165,
    /// step 5).
    pub uuid: Option<String>,
    /// Its text, for a message.
    pub text: Option<String>,
    /// The backend says that it took it as a message of the session's.
    pub taken: bool,
    /// The number of the prompt of oso's that it was, where the backend's prompts have one. Small, so that no event grows.
    pub prompt: Option<NonZeroU32>,
    /// The backend wrote it itself, such as a compaction's summary.
    pub synthetic: bool,
    /// The message from another session it is, if it is one with no tool results.
    pub peer: Option<Peer>,
    /// How it came, as `native::remote` judged it.
    pub came: Came,
    pub results: Vec<ToolResult>,
    /// The pictures of the message itself, if any (ADR 0231, step 8): boxed, as few messages have
    /// one.
    pub images: Option<Box<Images>>,
    /// What a to-do tool gave back, for a message of one result (ADR 0165, part 3e).
    pub todo: Option<Done>,
}

/// How a message came to the session's process, as `native::remote` judged it (ADR 0181), never by
/// its line alone. No driver's reader gives any but the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Came {
    /// Nothing says that it came another way than from oso, or nobody was to judge it, as none can:
    /// Remote Control is off. It is the person's only if oso sent its text for them.
    #[default]
    AsSaid,
    /// From claude.ai: never the person's message at oso.
    Remote,
    /// From another session, or the backend's own: never the person's message at oso.
    Elsewhere,
}

/// A message from another session (ADR 0200).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peer {
    /// The name the sending session gave itself, if it gave one: a label, shown escaped.
    pub from: Option<String>,
    /// What it says, cut to [`MAX_TEXT`](super::MAX_TEXT).
    pub body: String,
}
