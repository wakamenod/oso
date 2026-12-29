//! A turn as every driver gives it (ADR 0341): what the agent is at, how the turn ended, what it
//! took and cost, and a compaction of its conversation.
//!
//! Must not depend on: JSON, a backend's lines, threads or the UI; plain types.
//!
//! - How a turn ended is the driver's to say, once, as it reads the line: nothing after it reads a
//!   backend's words for it but to show them.
//! - An event says that a turn started only where the agent began it itself and its driver hears of
//!   that (opencode). Else the state is worked out from the person's message and [`Status`].

/// The most models whose context window one turn's end gives that are kept (ADR 0165, part 3a).
pub const MAX_WINDOWS: usize = 16;

/// What the agent says that it is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// It asks its model: a turn runs.
    Requesting,
    Compacting,
    /// Compacting ended, well or not.
    Compacted {
        ok: bool,
    },
    /// Nothing, or nothing known here.
    Other,
}

/// The conversation was compacted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compacted {
    /// The tokens it held before, and holds now.
    pub pre_tokens: Option<u64>,
    pub post_tokens: Option<u64>,
    /// Its line's id in the conversation (ADR 0165, part 5b).
    pub uuid: Option<String>,
}

/// What made a turn fail, as its driver reads its backend's word for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Fault {
    /// An error, with no more said of its kind.
    #[default]
    Error,
    /// It made as many steps as it may.
    TurnLimit,
    /// It cost as much as it may.
    BudgetLimit,
    TokenLimit,
    /// No answer of its had the shape asked for.
    BadOutput,
    /// The model refused.
    Refused,
    /// Another kind, in the backend's words, only shown.
    Other(String),
}

/// How a turn ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum How {
    #[default]
    Done,
    /// It was stopped, with an error or none.
    Interrupted,
    /// With an error: its kind, and why, where that says more, in the backend's words, only shown.
    Failed { kind: Fault, why: Option<String> },
}

/// A turn ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnEnded {
    /// Its line's id, whole, as a host's blob names it (ADR 0312); none for one longer than a blob
    /// keeps.
    pub uuid: Option<String>,
    pub how: How,
    pub millis: Option<u64>,
    /// What the session cost so far, its earlier turns and processes counted: not the turn's own.
    pub cost_usd: Option<f64>,
    /// How many of its calls were denied.
    pub denials: u32,
    /// Its backend ended it because one of them was.
    pub by_denial: bool,
    /// The id of the conversation it ended in, which may be another than it started in.
    pub conversation: String,
    /// The ids of the messages of oso's it answered, where its backend says them (ADR 0303).
    pub took: Box<[String]>,
    /// Each model's context window, in tokens, at most [`MAX_WINDOWS`].
    pub windows: Vec<(String, u64)>,
}

impl TurnEnded {
    /// Whether it was interrupted.
    pub fn interrupted(&self) -> bool {
        self.how == How::Interrupted
    }

    /// Whether it failed: an interrupted one did not.
    pub fn failed(&self) -> bool {
        matches!(self.how, How::Failed { .. })
    }
}
