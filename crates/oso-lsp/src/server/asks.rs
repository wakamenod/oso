//! What the UI asks a server about a document, and what comes back (ADR 0138, Go to definition
//! and back, step 8): the definitions or references at a byte offset, or the implementations
//! there (ADR 0316), the completions there
//! (step 9), the description of what is there (Hover, step 10), the code actions of a range
//! (step 13), a rename's check of the place and its edit (step 14), a document's formatting
//! (ADR 0192, step 5), and the inlay hints of a range (ADR 0369).
//!
//! Must not depend on: the session's loop or the pipes; these are the values that cross
//! between the UI and the session thread.
//!
//! - One ask of each kind for each document is in flight; a newer one cancels the older with
//!   `$/cancelRequest`, and the older gets no answer.
//! - Each waits at most its kind's wait ([`AskKind::wait`], from the session's
//!   [`Waits`](super::Waits)): a definition, references, implementations, code actions
//!   or inlay hints
//!   [`DEFINITION_WAIT`](crate::limits::DEFINITION_WAIT), a completion or a description
//!   [`COMPLETION_WAIT`](crate::limits::COMPLETION_WAIT), a rename
//!   [`RENAME_WAIT`](crate::limits::RENAME_WAIT), formatting `FORMAT_WAIT`; a run that ends
//!   fails what waits.
//! - An answer wakes the UI at once.

use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

use oso_core::display_map::Hint;

use crate::position::{Encoding, Position};
use crate::protocol::Hover;

/// What is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AskKind {
    /// `textDocument/definition`.
    Definition,
    /// `textDocument/references`, the declaration included.
    References,
    /// `textDocument/implementation`, asked only of a server that offers it (ADR 0316).
    Implementation,
    /// `textDocument/completion`, as the person asked or typed (step 9).
    Completion,
    /// `completionItem/resolve` of an item of the last completions (step 9b).
    Resolve,
    /// `textDocument/hover` (step 10).
    Hover,
    /// `textDocument/codeAction` over a range (step 13).
    CodeAction,
    /// `codeAction/resolve` of an action of the last code actions (step 13).
    ResolveAction,
    /// `workspace/executeCommand` of an action of the last code actions, a command the server
    /// declared (step 13b).
    ExecuteCommand,
    /// `textDocument/prepareRename` at the place (step 14): answered at once, without asking,
    /// by a server that does not check a place first.
    PrepareRename,
    /// `textDocument/rename` at the place, to the name [`Server::rename`](super::Server::rename)
    /// gives beside the ask (step 14).
    Rename,
    /// `textDocument/formatting` of the whole document, with the indentation its context gives
    /// (ADR 0192, step 5).
    Format,
    /// `textDocument/inlayHint` over a range, asked only of a server that gives them (ADR 0369).
    Hints,
}

impl AskKind {
    /// The request's method.
    pub fn method(self) -> &'static str {
        match self {
            Self::Definition => "textDocument/definition",
            Self::References => "textDocument/references",
            Self::Implementation => "textDocument/implementation",
            Self::Completion => "textDocument/completion",
            Self::Resolve => "completionItem/resolve",
            Self::Hover => "textDocument/hover",
            Self::CodeAction => "textDocument/codeAction",
            Self::ResolveAction => "codeAction/resolve",
            Self::ExecuteCommand => "workspace/executeCommand",
            Self::PrepareRename => "textDocument/prepareRename",
            Self::Rename => "textDocument/rename",
            Self::Format => "textDocument/formatting",
            Self::Hints => "textDocument/inlayHint",
        }
    }

    /// How long its answer is waited for by default (ADR 0138's table), as
    /// [`Waits::default`](super::Waits) says.
    pub fn wait(self) -> Duration {
        super::Waits::default().ask(self)
    }

    /// The word for it in a message: `definition failed`.
    pub fn noun(self) -> &'static str {
        match self {
            Self::Definition => "definition",
            Self::References => "references",
            Self::Implementation => "implementation",
            Self::Completion => "completion",
            Self::Resolve => "resolve",
            Self::Hover => "description",
            Self::CodeAction => "code actions",
            Self::ResolveAction => "code action",
            Self::ExecuteCommand => "command",
            Self::PrepareRename | Self::Rename => "rename",
            Self::Format => "format",
            Self::Hints => "inlay hints",
        }
    }
}

/// An ask about the open document `document` at the byte offset `offset` of the caller's
/// revision `revision`, which must be the text last handed over. `serial`, the caller's own,
/// comes back with the answer, so that an answer is told from one to an earlier ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ask {
    pub serial: u64,
    pub document: u64,
    pub kind: AskKind,
    pub revision: u64,
    pub offset: usize,
    pub context: AskContext,
}

/// What more an ask says (step 9b): nothing, for definitions, references and implementations;
/// why completions are asked for; for a resolve, which item or action of which answer, by its
/// ask's serial and its place in the answer; for code actions, the range asked about, `offset`
/// the primary cursor still (step 13), and for inlay hints, the lines asked about (ADR 0369); or,
/// for formatting, the buffer's indentation: `tab_size` columns, made of spaces if `spaces` (ADR
/// 0192, step 5). A kind with the wrong context fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AskContext {
    #[default]
    None,
    Completion(crate::protocol::Invoked),
    Item {
        answer: u64,
        index: usize,
    },
    Range {
        start: usize,
        end: usize,
    },
    Format {
        tab_size: u32,
        spaces: bool,
    },
}

/// The answer to an [`Ask`], with its serial: what the server answered, or why there is
/// nothing, for a person. A server's own message in it is the server's text: shown, never
/// logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub serial: u64,
    pub document: u64,
    pub kind: AskKind,
    pub revision: u64,
    pub outcome: Result<Answered, AskFailure>,
}

/// A class of a library, as the server gave its text (ADR 0356, ADR 0359): the source where the
/// library has one, else decompiled, which its first line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Class {
    /// Its number in the session, across the server's runs, for
    /// [`Server::ask_class`](super::Server::ask_class).
    pub number: u64,
    /// Its name for a person, on one line: `ArrayList.java (java.base)`.
    pub name: String,
    /// At most [`CLASS_BYTES_MAX`](crate::limits::CLASS_BYTES_MAX) bytes.
    pub text: String,
    /// Its language as a server spells it, `java` or `kotlin`; empty where it did not say.
    pub language: String,
    /// Where the definition is in `text`, in bytes.
    pub offset: usize,
}

/// Why an ask has no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskFailure {
    /// No answer came within the kind's wait ([`AskKind::wait`]), and the ask was cancelled:
    /// a person reads that the server did not answer.
    Overdue,
    /// Any other reason, as a person reads it. A server's own message may be in it: shown, never
    /// logged.
    Other(String),
}

/// What a server answered, by what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Answered {
    /// Definitions, references or implementations: at most
    /// [`LOCATIONS_MAX`](crate::limits::LOCATIONS_MAX) places, in the server's order.
    Places(Vec<Location>),
    /// A definition in a class of a library, with none in a file (ADR 0356).
    Class(Class),
    /// A description: the hover's text, or `None` for one that describes nothing.
    Hover(Option<Hover>),
    /// Completions (step 9).
    Completion(Completions),
    /// A resolved item's edits besides its own (step 9b).
    Resolved(Resolved),
    /// Code actions (step 13).
    CodeActions(super::CodeActions),
    /// A resolved code action's edit (step 13).
    ActionResolved(super::ActionResolved),
    /// A command ran (step 13b): its edits, if any, came as `workspace/applyEdit` while it
    /// waited.
    Executed,
    /// What a rename's check of the place said (step 14).
    Prepared(Prepared),
    /// A rename's edit, placed as a code action's is (step 14).
    Renamed(super::ServerEdit),
    /// A document's formatting (ADR 0192, step 5): the edits of the document asked about, in
    /// bytes of the revision asked about, in the server's order; none for a document that
    /// needs none.
    Formatted(super::OpenEdit),
    /// The server gave no formatting (`null`), as Dart's does for a file with syntax errors
    /// (ADR 0343).
    NotFormatted,
    /// The inlay hints in the lines asked about (ADR 0369), in bytes of the revision asked about, in
    /// the order of their offsets, those at one place in the server's order; each cut and cleaned,
    /// with no control, bidirectional control or invisible character.
    Hints(Vec<Hint>),
}

/// What a rename's check of the place said (step 14): the range it would rename, in bytes of the
/// caller's text of the ask's revision, with the server's placeholder for the name, shown on one
/// line; nothing asked, by a server that checks no place first, or that leaves the identifier at
/// point to the caller; or nothing to rename there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prepared {
    At {
        start: usize,
        end: usize,
        placeholder: Option<Box<str>>,
    },
    Unasked,
    Nothing,
}

/// What an item's `completionItem/resolve` gave: the item, by its answer's serial and its place
/// in it, and its edits besides its own, their ranges in bytes of the caller's text of
/// `revision`. `Debug` gives the counts only.
#[derive(Clone, PartialEq, Eq)]
pub struct Resolved {
    pub answer: u64,
    pub index: usize,
    pub revision: u64,
    pub extra: Vec<(Range<usize>, String)>,
}

impl std::fmt::Debug for Resolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resolved")
            .field("index", &self.index)
            .field("extra", &self.extra.len())
            .finish_non_exhaustive()
    }
}

/// The completions an answer offers, at most
/// [`COMPLETION_ITEMS_MAX`](crate::limits::COMPLETION_ITEMS_MAX), in the server's order; whether
/// it said the list is incomplete; and the caller's revision of the text their ranges are in.
/// `Debug` gives the counts only: an item can quote the person's text.
#[derive(Clone, PartialEq, Eq)]
pub struct Completions {
    pub revision: u64,
    pub items: Vec<Completion>,
    pub incomplete: bool,
}

impl std::fmt::Debug for Completions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Completions")
            .field("revision", &self.revision)
            .field("items", &self.items.len())
            .field("incomplete", &self.incomplete)
            .finish()
    }
}

/// One completion: its label, kind (1 to 25) and detail as the popup shows them, what the typed
/// word is matched against, the text it inserts, with a snippet's stops in it (ADR 0379), and the
/// byte range of the text of
/// [`Completions::revision`] that the text replaces, if the server gave one.
#[derive(Clone, PartialEq, Eq)]
pub struct Completion {
    pub label: String,
    pub kind: Option<u8>,
    pub detail: String,
    pub filter: Option<String>,
    pub text: String,
    pub stops: Vec<Vec<Range<usize>>>,
    pub choices: crate::protocol::Choices,
    /// Whether its lines go in with the indentation they have ([`crate::protocol::Offered::as_is`]).
    pub as_is: bool,
    pub range: Option<Range<usize>>,
    /// Its edits besides its own, if the answer gave them, in bytes of the same text (9b).
    pub extra: Vec<(Range<usize>, String)>,
}

/// A place an answer names: a file, by the path its `file:` URI reads as, and where in it.
#[derive(Clone, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub target: Target,
}

impl std::fmt::Debug for Location {
    /// The range only: a path can name what a person keeps private.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Location")
            .field("target", &self.target)
            .finish_non_exhaustive()
    }
}

/// Where in its file a [`Location`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// In a document open with the server: byte offsets in the text of the caller's revision
    /// `revision`, which the caller maps through its edits since; and the line and column as
    /// the server counts them, for a caller whose buffer is gone, or can no longer map them.
    Open {
        document: u64,
        revision: u64,
        range: Range<usize>,
        start: Position,
        encoding: Encoding,
    },
    /// In a file the server does not have open: a line and column as the server counts them,
    /// for the caller to place once it has the text.
    Lines {
        start: Position,
        end: Position,
        encoding: Encoding,
    },
}
