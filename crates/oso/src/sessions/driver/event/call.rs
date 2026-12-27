//! A tool call as every driver gives it (ADR 0341): what kind it is, what its input works on, what
//! came of it, and what a to-do call did.
//!
//! Must not depend on: JSON, a backend's lines, threads or the UI; plain types.
//!
//! - A driver's reader cuts each text to the limits here, so that what an event holds is bounded
//!   whatever the line.
//! - What is drawn of a call goes by its [`Kind`], and by its name only where a kind is too coarse:
//!   for its own word, and for which calls share a row.
//! - A kind is a name's alone, and any server can give its tool any name: nothing is allowed by it.

use super::MAX_TEXT;
use super::command::{Command, End};
use super::images::Images;

/// The longest input kept whole, as JSON, in bytes.
pub const MAX_INPUT: usize = 64 << 10;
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

/// Which tool a call is of, all known from its name, before its input came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Called {
    pub id: String,
    /// The tool's name as the backend gave it, which ties a request to its call.
    pub name: String,
    /// The MCP server's tool the name is of, if it is one's.
    pub server: Option<Server>,
    pub kind: Kind,
}

/// An MCP server's tool, as its name was split: either part may be empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub name: String,
    pub tool: String,
}

/// What a tool does, in oso's words (ADR 0341, section 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Read,
    Edit,
    /// Runs a command.
    Run,
    /// Searches files, never the web.
    Search,
    /// Reads or searches the web.
    Fetch,
    /// Starts a subagent.
    Agent,
    /// Asks the person.
    Question,
    /// Says a plan is ready.
    Plan,
    /// Reads or writes the agent's to-do list.
    Todo,
    /// Named as a tool of oso's channel, which does not prove that it is one.
    Channel,
    /// Any other, and any name not known.
    Other,
}

/// What a tool call works on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolInput {
    /// The file it reads or changes, or the directory it searches.
    pub path: Option<String>,
    /// Its command, pattern, URL, query, skill or description.
    pub text: Option<String>,
    /// The command it gives a shell, for the record of a worker's commands (ADR 0352).
    pub command: Option<Box<Command>>,
    /// The pattern in `text` matches what files hold. Unset, it is taken to name paths, which may
    /// lead out of the session's directory.
    pub matches_text: bool,
    /// An `AskUserQuestion`'s first question.
    pub question: Option<String>,
    /// A subagent's type.
    pub agent: Option<String>,
    /// The addressee of a message to another session, for a worker's wake (ADR 0302).
    pub to: Option<String>,
    /// How many to-do items it writes.
    pub items: Option<usize>,
    /// What it does to the to-do list, if it changes it (part 3e).
    pub todo: Option<TodoCall>,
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
    /// How the call ended, for one that ran a command (ADR 0352).
    pub end: End,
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

/// How a call changes the to-do list (part 3e).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TodoCall {
    /// Adds a task.
    Create,
    /// Changes a task: which and how, if it says.
    Update(Option<Box<Update>>),
    /// Writes the whole list.
    Write,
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
