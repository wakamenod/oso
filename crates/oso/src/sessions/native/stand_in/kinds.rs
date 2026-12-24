//! The kinds of tools the person may let a space's orchestrator answer, each by a word of `[spaces]
//! orchestrator-answers` (ADR 0186, ADR 0341).
//!
//! Must not depend on: the app, the configuration or a tool's name; plain values.

use crate::sessions::driver::event::ask::Acts;
use crate::sessions::driver::event::call::Kind;

/// What a word for a kind of tool starts with in `orchestrator-answers`. No tool's name holds a `:`
/// there, so none can be taken for one.
pub const KIND_PREFIX: &str = "kind:";

/// A kind of tool the person may list in `orchestrator-answers`, by its word (ADR 0341). Not every
/// [`Kind`] is one: questions and plans are the person's, anything may be named as the channel's or be
/// of no known kind, and a subagent's or a to-do call names nothing that can be judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listed {
    Read,
    Search,
    Edit,
    Run,
    Fetch,
}

impl Listed {
    pub const ALL: [Self; 5] = [Self::Read, Self::Search, Self::Edit, Self::Run, Self::Fetch];

    /// Its word, after [`KIND_PREFIX`].
    pub fn word(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Search => "search",
            Self::Edit => "edit",
            Self::Run => "run",
            Self::Fetch => "fetch",
        }
    }

    /// The kind `word` is of, exactly as [`Listed::word`] writes it.
    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|listed| listed.word() == word)
    }

    /// The one that tools of `kind` are listed by, if they may be.
    pub(super) fn of(kind: Kind) -> Option<Self> {
        match kind {
            Kind::Read => Some(Self::Read),
            Kind::Search => Some(Self::Search),
            Kind::Edit => Some(Self::Edit),
            Kind::Run => Some(Self::Run),
            Kind::Fetch => Some(Self::Fetch),
            Kind::Agent
            | Kind::Question
            | Kind::Plan
            | Kind::Todo
            | Kind::Channel
            | Kind::Other => None,
        }
    }

    /// Whether a call of it acts on `acts` as one must to be allowed by its kind alone: one that
    /// says nothing of where it acts, or of what it runs, gives the rules nothing to judge.
    pub(super) fn says_enough(self, acts: &Acts) -> bool {
        match self {
            Self::Read | Self::Search | Self::Edit => !acts.places.is_empty(),
            Self::Run => acts.command.is_some(),
            Self::Fetch => true,
        }
    }
}
