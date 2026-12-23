//! A tool call as every driver gives it (ADR 0341): what its input works on, what came of it, and
//! what a to-do call did.
//!
//! Must not depend on: JSON, a backend's lines, threads or the UI; plain types.
//!
//! - A driver's reader cuts each text to the limits here, so that what an event holds is bounded
//!   whatever the line.

use super::MAX_TEXT;
use super::images::Images;

/// The most of a command, a pattern or a query kept, in bytes.
pub const MAX_FIELD: usize = 16 << 10;
/// The most of a path kept, in bytes.
pub const MAX_PATH: usize = 4096;
/// The most of an unknown tool's input kept, as JSON, in bytes.
pub const MAX_DETAIL: usize = 2048;
/// The most files of one `SendUserFile` call read (ADR 0318); past them, only how many.
pub const MAX_SENT: usize = 64;
/// The most diff lines kept of one tool result.
pub const MAX_DIFF_LINES: usize = 20_000;
/// The most bytes of diff lines kept of one tool result, in all.
pub const MAX_DIFF_BYTES: usize = MAX_TEXT;
/// The most items of a list kept.
pub const MAX_ITEMS: usize = 100;
/// The most of an item's text kept, in bytes.
pub const MAX_ITEM: usize = 256;

/// What a tool call works on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolInput {
    /// The file it reads or changes, or the directory it searches.
    pub path: Option<String>,
    /// Its command, pattern, URL, query, skill or description.
    pub text: Option<String>,
    /// An `AskUserQuestion`'s first question.
    pub question: Option<String>,
    /// A subagent's type.
    pub agent: Option<String>,
    /// The addressee of a message to another session, for a worker's wake (ADR 0302).
    pub to: Option<String>,
    /// How many to-do items it writes.
    pub items: Option<usize>,
    /// A `TaskUpdate`'s task and new subject (part 3e).
    pub task: Option<Box<Update>>,
    /// What a `SendUserFile` call sends the person (ADR 0318).
    pub sent: Option<Box<Sent>>,
    /// An unknown tool's input as JSON, cut to [`MAX_DETAIL`].
    pub detail: Option<String>,
    /// The input was longer than its driver reads whole.
    pub cut: bool,
}

/// What a `SendUserFile` call sends the person (ADR 0318).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    /// The first [`MAX_SENT`] paths, as the call wrote them, each cut to [`MAX_PATH`].
    pub files: Vec<String>,
    /// How many came past them.
    pub more: usize,
    /// Its caption, cut to [`MAX_FIELD`].
    pub caption: Option<String>,
    /// Its `display` is `attach`: no file is read, each is a card.
    pub attach: bool,
}

/// A tool's result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolResult {
    pub tool_use_id: String,
    pub error: bool,
    pub text: String,
    /// The text was cut to [`MAX_TEXT`].
    pub cut: bool,
    /// How many lines the text has, counted once as it came.
    pub lines: usize,
    /// The hunks of a file change, from the message's `tool_use_result.structuredPatch`.
    pub patch: Vec<Hunk>,
    /// The hunks' added and removed lines, counted once as they came.
    pub changed: (usize, usize),
    /// The pictures it gave back (ADR 0231, step 8).
    pub images: Images,
}

/// One hunk of a file change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u64,
    pub old_lines: u64,
    pub new_start: u64,
    pub new_lines: u64,
    /// Each line with its first character: ` `, `-` or `+`.
    pub lines: Vec<String>,
}

/// A call refused before it ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub tool_use_id: String,
    /// The backend's reason.
    pub message: String,
}

/// What a `TaskUpdate` call asks to change: the task, and its new subject, if it gives one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub task: String,
    pub subject: Option<String>,
}

/// What a to-do tool gave back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    /// `TaskCreate`: `{task: {id, subject}}`.
    Created { id: String, subject: String },
    /// `TaskUpdate`: `{success, taskId, updatedFields, statusChange: {from, to}}`; a task
    /// deleted says `deleted` in both.
    Updated {
        id: String,
        /// Its subject was one of the fields changed.
        subject: bool,
        /// The status it went to, if it changed.
        to: Option<String>,
    },
    /// `TodoWrite`: `{oldTodos, newTodos}`, the whole list as it is now.
    Written(Vec<Written>),
}

/// An item of a `TodoWrite`'s list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub content: String,
    pub status: String,
}
