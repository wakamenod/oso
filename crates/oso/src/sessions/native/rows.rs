//! A native session's rows (ADR 0165, ADR 0130's buffer design): the events of its stream
//! folded into the person's messages, the replies, thinking, tool calls with their results,
//! notes and each turn's result; and after each event, which rows changed, so that the buffer
//! is redrawn row by row and never whole.
//!
//! Must not depend on: threads, files or the UI; [`Rows::apply`] is a pure step.
//!
//! - A block that streams (`--include-partial-messages`) gets its row when it starts, and
//!   grows with each delta; the whole message that follows finds the row again by its
//!   message's id and its order, a tool call by its id, so a block has one row whether or not
//!   its parts came. A reply that grows says from which line ([`RowChange::Grew`]), so that
//!   only its last lines are drawn again, the last once more as it ends; a folded row that shows
//!   nothing new says nothing.
//! - A blank line sets a row apart from the one before (`Row::gap`), as it is added. A row whose
//!   change came is open.
//! - A tool call is found again by its id for the session's life: its result, a denial and a
//!   task's progress land on it, also after its turn ended. A subagent's own messages are
//!   rows one level deeper.
//! - Calls of one tool that reads or searches, one after another at one depth, share a row
//!   (`Read ×3`), at most [`MAX_GROUP`], as the author chose (`native-sessions-ux.md`):
//!   never a call that names a path outside the session's directory or one that may hold
//!   secrets, which keeps a row of its own. A call joins while its input streams, before its
//!   path is known; once it is, a call that may not share leaves for a row of its own, or,
//!   when rows came after, is marked so that its row says so. Each call in a row folds on its
//!   own.
//! - Where a streamed reply is drawn again from is `shown`'s to say: its lines are read once as
//!   they end, and a table's once more as it ends. It is drawn for the width the rows keep
//!   ([`Rows::set_width`]), which the lines before that place depend on.
//! - A message is the person's only when oso sent its text ([`Rows::sent`]) and the CLI
//!   replayed it as one that came through oso (ADR 0181), or as a listed slash command, never
//!   replayed (step 2d). Any other replay is a note, or nothing when a command or hook wrapped
//!   it, so no text from elsewhere is shown as the person's words. What an agent's tool started
//!   the session with, which oso sent too, is a brief ([`Rows::sent_brief`]). A message from
//!   another session, as its line's `origin` says, is a row of its own that starts a turn,
//!   though the CLI marks it as its own (ADR 0200).
//! - Rows are kept for the session's life; each holds at most what `wire`'s limits let in.
//! - A session's earlier turns, read from its transcript at its start, are folded in by
//!   `past` before anything its process says, and the ids of its newest messages are kept so
//!   that a later start reads only the turns after them (step 5).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use self::ends::Ends;
use super::ending::{Ended, Spent};
use super::render::first_line;
use super::shown::{self, LineStart};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::call::{self, Refused, Server, ToolInput, ToolResult};
use crate::sessions::driver::event::images::Images;
use crate::sessions::driver::event::turn::{Compacted, TurnEnded};
use crate::sessions::driver::event::{Block, BlockKind, Message, Part, Partial};

#[cfg(unix)]
mod above;
mod calls;
mod changes;
mod ends;
mod joined;
mod over;
mod past;
mod sent;
mod shelled;
mod turns;

pub use calls::Answered;
use calls::new_call;
pub use changes::{Changes, RowChange};
use changes::{ends, grow};
pub use joined::Unread;
pub use sent::Sending;
use sent::Sent;
pub use shelled::{Goes, How, MAX_LINES, Shelled};
pub use turns::{TurnPictures, Worked};

/// The width a session's rows are drawn for before a window shows it, in cells.
pub const UNSHOWN_WIDTH: usize = 80;

/// The most calls one row holds.
pub const MAX_GROUP: usize = 50;

/// One row of a session's buffer.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: Kind,
    /// 0 for the session's own, 1 for a subagent's.
    pub depth: u8,
    /// Shown as its first line only; `TAB` turns it.
    pub folded: bool,
    /// A blank line sets it apart from the row before.
    pub gap: bool,
    /// It is in a finished turn folded to one line: it shows nothing (ADR 0200).
    pub hidden: bool,
    /// The finished turn whose rows follow it, folded or open: its line ends this row.
    pub worked: Option<Box<Worked>>,
    /// The person's message joined a turn that ended before it was read: a line under it says so.
    pub unread: Option<Unread>,
}

/// What a row shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A message oso sent as the person's.
    Prompt(String),
    /// The message an agent's tool started the session with: `from` says whose it is.
    Brief { from: String, text: String },
    /// The assistant's text; `streaming` while its block is open, `cut` once it reached
    /// [`MAX_TEXT`].
    Reply {
        text: String,
        streaming: bool,
        cut: bool,
    },
    /// Thinking, which the CLI may leave empty, and how long it took.
    Thinking {
        text: String,
        millis: Option<u64>,
        streaming: bool,
    },
    /// Tool calls: one, or several of one tool that `calls::GROUPED` names.
    Tools(Vec<Tool>),
    /// A line from the CLI that is not the person's: a command's output, a message from afar.
    Note(String),
    /// The pictures of the person's message before it, a label line each (ADR 0231, step 8).
    Pictures(Images),
    /// A message from another session, which starts a turn (ADR 0200): the name it gave
    /// itself, if any, and what it says. Folded, it shows one line.
    Peer { from: Option<String>, body: String },
    /// oso's own note that workers of the orchestrator's space ended their turns (ADR 0302),
    /// which starts a turn: its row's words, where oso sent it in this instance, and what it
    /// says. Folded, it shows one line.
    Wake {
        summary: Option<String>,
        body: String,
    },
    /// The conversation was compacted, from and to so many tokens.
    Compacted { pre: Option<u64>, post: Option<u64> },
    /// A turn ended.
    Result(Box<Ended>),
    /// A shell command the person ran from the composer, which ended (ADR 0374).
    Shelled(Box<Shelled>),
    /// A line that did not read: its length.
    Unreadable(usize),
}

/// A tool call and what came of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub id: String,
    /// The call that started the subagent that made it, if one did.
    pub parent: Option<String>,
    /// The tool's name as the backend gave it.
    pub name: String,
    pub server: Option<Server>,
    pub kind: call::Kind,
    /// What its input works on, once the whole message came.
    pub input: ToolInput,
    /// How many bytes of its input streamed so far.
    pub streamed: usize,
    pub state: ToolState,
    pub result: Option<ToolResult>,
    /// What its subagent or task says it does now.
    pub progress: Option<String>,
    /// Shown as its first line only, in a row of several calls.
    pub folded: bool,
    /// It shares a row though it names a path outside the session's directory, or one that
    /// may hold secrets: its row says so.
    pub apart: bool,
    /// How many lines the plan has that its request gave, if it is a plan's: the stream gives none.
    pub plan: Option<usize>,
    /// The person approved it, a plan: whether edited, and the mode after (part 3d).
    pub approved: Option<(bool, oso_core::editor::Approval)>,
    /// What its row says of the space's orchestrator's allow: "allowed by NAME" (ADR 0186).
    pub allowed: Option<String>,
    /// The person is asked about it, and has not answered.
    pub waiting: bool,
    /// The questions the person answered, if it is an `AskUserQuestion` they did (ADR 0182).
    pub answered: Option<Vec<Answered>>,
    /// `RET` on its `… N more images` showed all its pictures (ADR 0231, step 8).
    pub all_images: bool,
}

/// Where a tool call is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolState {
    /// Its input streams.
    Streaming,
    Running,
    Done,
    Failed,
    /// Refused before it ran, with the CLI's reason.
    Denied(String),
    /// The turn ended without its result.
    Unfinished,
}

/// A native session's rows.
#[derive(Debug)]
pub struct Rows {
    rows: Vec<Row>,
    /// The session's directory: a path outside it never shares a row.
    directory: PathBuf,
    /// What the session runs, as its notes name it.
    program: &'static str,
    /// Blocks that started and that no whole message has filled yet, in the order they
    /// started.
    open: Vec<Open>,
    /// Each tool call's row and place in it, by its id.
    calls: HashMap<String, (usize, usize)>,
    /// The texts oso sent that the CLI has not replayed yet, oldest first.
    sent: Sent,
    /// The rows of those that joined a turn and are not known to be read, by their ids.
    joined: Vec<(String, usize)>,
    /// Whose the session's first message is, read from its transcript, when an agent's tool
    /// started it.
    started_by: Option<String>,
    /// The calls of the turn under way, which its end closes.
    turn: Vec<String>,
    /// The ids of the session's own newest messages, the newest last: where its transcript's
    /// later turns follow on (step 5).
    kept: VecDeque<String>,
    /// The width the rows are drawn for, which an open reply's place depends on.
    width: usize,
    /// The first row of the turn under way, or of the next: the row after the last turn's result.
    turn_from: usize,
    /// The rows whose turn after them folds, in their order (ADR 0200).
    anchors: Vec<usize>,
    /// The messages from another session that came while the turn under way ran, in their
    /// order: each starts a turn of its own, which folds with the turn's result (ADR 0200).
    splits: Vec<usize>,
    /// The next read of the earlier turns leaves the last one under way: its process came over
    /// `oso-restart` running it (ADR 0281), and its stream ends it.
    goes_on: bool,
    /// What the session cost so far, which each turn's own cost is worked out from.
    spent: Spent,
    /// When its turns ended, and the newest end, whose time waits for the next message.
    ends: Ends,
}

/// A block that started: its message's id and whose that is, its index, its row and its place in the row; for
/// a reply, where its last line starts, its gap among the lines before it.
#[derive(Debug)]
struct Open {
    message_id: String,
    /// The call that started the agent whose message it is, if one did.
    parent: Option<String>,
    index: u64,
    row: usize,
    slot: usize,
    mark: LineStart,
}

impl Rows {
    /// No rows yet, for a session that runs in `directory`.
    pub fn new(directory: PathBuf) -> Self {
        Self {
            rows: Vec::new(),
            directory,
            program: "claude",
            open: Vec::new(),
            calls: HashMap::new(),
            sent: Sent::default(),
            joined: Vec::new(),
            started_by: None,
            turn: Vec::new(),
            kept: VecDeque::new(),
            width: UNSHOWN_WIDTH,
            turn_from: 0,
            anchors: Vec::new(),
            splits: Vec::new(),
            goes_on: false,
            spent: Spent::default(),
            ends: Ends::default(),
        }
    }

    /// The conversation is new, so that its first turn's cost is known.
    pub fn starts_new(&mut self) {
        self.spent = Spent::nothing();
    }

    /// The width its rows are drawn for, in cells.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Its rows are drawn for `width` from now on. Returns the open replies that drew a table:
    /// each is drawn for it before it grows again, as its place counts its tables' lines. O(those
    /// replies' text).
    #[must_use]
    pub fn set_width(&mut self, width: usize) -> Vec<usize> {
        let mut moved = Vec::new();
        if self.width == width {
            return moved;
        }
        self.width = width;
        for open in self.open.iter_mut().filter(|open| open.mark.after_table()) {
            let row = &self.rows[open.row];
            if let Kind::Reply { text, .. } = &row.kind {
                let start = LineStart::after(usize::from(row.gap));
                let width = shown::table_width(row.depth, width);
                open.mark = shown::mark(text, start, true, width);
                moved.push(open.row);
            }
        }
        moved
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The session's directory, which paths are shown relative to.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Adds a note of oso's own, such as a resumed session's first line.
    pub fn note(&mut self, text: &str) -> RowChange {
        self.push(Kind::Note(text.to_owned()), 0, false)
    }

    /// Hides the last note that says `text`, as one that no longer holds: the stopped
    /// session's note, once its process is taken over (ADR 0281). The row that changed, if any.
    pub fn hide_note(&mut self, text: &str) -> Option<RowChange> {
        let at = (self.rows.iter())
            .rposition(|row| matches!(&row.kind, Kind::Note(note) if note == text))?;
        self.rows[at].hidden = true;
        Some(RowChange::Changed(at))
    }

    /// Folds `event` in, and says which rows changed: once each, in their order.
    pub fn apply(&mut self, event: Event) -> Vec<RowChange> {
        let mut changes = match event {
            Event::Partial(partial) => match partial.part {
                Part::Message => self.message_starts(partial.parent.as_deref()),
                _ => self.partial(partial).into_iter().collect(),
            },
            Event::Message(message) => self.assistant(message),
            Event::User { message, .. } => self.user(message),
            Event::Denied(Refused {
                tool_use_id,
                message,
            }) => self
                .update_call(&tool_use_id, |tool| tool.state = ToolState::Denied(message))
                .into_iter()
                .collect(),
            Event::Child(child) => self.child(child),
            Event::Background { tasks: 0 } => self.background_over(),
            Event::Compacted(Compacted {
                pre_tokens,
                post_tokens,
                uuid,
            }) => {
                self.keep(uuid, true);
                let kind = Kind::Compacted {
                    pre: pre_tokens,
                    post: post_tokens,
                };
                vec![self.push(kind, 0, false)]
            }
            Event::TurnEnded { turn, local } => self.result(turn, local.is_some()),
            Event::Unreadable { bytes } => vec![self.push(Kind::Unreadable(bytes), 0, false)],
            Event::Wrote(text) => self.sent(&text).into_iter().collect(),
            Event::Steered { text, id } => self.steered(&text, &id).into_iter().collect(),
            Event::Steer(steer) => self.steer(&steer),
            Event::Ready { ready, .. } => self.took(&ready.took),
            Event::Background { .. }
            | Event::TurnStarted
            | Event::Status { .. }
            | Event::Options(_)
            | Event::WasSet { .. }
            | Event::Commands(_)
            | Event::Request(_)
            | Event::RequestUnread
            | Event::Cancel(_)
            | Event::Claude(_)
            | Event::Opencode(_)
            | Event::Other(_) => Vec::new(),
        };
        changes.extend(self.time_of_end());
        changes.sort_by_key(|change| (change.row(), change.rank()));
        changes.dedup_by_key(|change| change.row());
        changes
    }

    /// Adds a row, set apart from the one before by a blank line: not from a turn's result,
    /// which ends with one, nor a tool row from a tool row, nor a turn's result from its turn.
    fn push(&mut self, kind: Kind, depth: u8, folded: bool) -> RowChange {
        let joins = matches!(
            (self.rows.last().map(|row| &row.kind), &kind),
            (Some(Kind::Tools(_)), Kind::Tools(_))
                | (Some(Kind::Prompt(_)), Kind::Pictures(_))
                | (_, Kind::Result(_))
        );
        let gap = !joins && self.gap_next();
        self.rows.push(Row {
            folded: folded || shelled::holds_outputs(&kind),
            kind,
            depth,
            gap,
            hidden: false,
            worked: None,
            unread: None,
        });
        RowChange::Added(self.rows.len() - 1)
    }

    fn partial(&mut self, partial: Partial) -> Option<RowChange> {
        let depth = u8::from(partial.parent.is_some());
        match partial.part {
            Part::Start { index, block } => {
                let (change, row, slot) = match block {
                    BlockKind::Text => {
                        let kind = Kind::Reply {
                            text: String::new(),
                            streaming: true,
                            cut: false,
                        };
                        (self.push(kind, depth, false), self.rows.len() - 1, 0)
                    }
                    BlockKind::Thinking => {
                        let kind = Kind::Thinking {
                            text: String::new(),
                            millis: None,
                            streaming: true,
                        };
                        (self.push(kind, depth, true), self.rows.len() - 1, 0)
                    }
                    BlockKind::ToolUse(call) => {
                        let mut call = new_call(call, ToolInput::default(), ToolState::Streaming);
                        call.parent.clone_from(&partial.parent);
                        self.add_call(call, depth)
                    }
                    BlockKind::Other => return None,
                };
                self.open.push(Open {
                    message_id: partial.message_id,
                    parent: partial.parent,
                    index,
                    row,
                    slot,
                    mark: LineStart::after(usize::from(self.rows[row].gap)),
                });
                Some(change)
            }
            Part::Delta { index, text } => self.delta(&partial.message_id, index, &text),
            Part::Message | Part::Stop { .. } | Part::Other => None,
        }
    }

    /// More of an open block: a reply grows, folded thinking shows nothing new, and a call
    /// counts its input's bytes.
    fn delta(&mut self, message_id: &str, index: u64, text: &str) -> Option<RowChange> {
        let open = self
            .open
            .iter_mut()
            .find(|open| open.message_id == message_id && open.index == index)?;
        let row = &mut self.rows[open.row];
        match &mut row.kind {
            Kind::Reply {
                text: shown, cut, ..
            } => {
                let start = shown.len();
                let fit = grow(shown, text);
                let newly_cut = !fit && !*cut;
                *cut |= !fit;
                let at = shown::again(shown, open.mark, !*cut);
                if shown[start..].contains('\n') {
                    let width = shown::table_width(row.depth, self.width);
                    open.mark = shown::mark(shown, at, true, width);
                }
                let change = RowChange::Grew { row: open.row, at };
                (shown.len() > start || newly_cut).then_some(change)
            }
            Kind::Thinking { text: shown, .. } => {
                let start = shown.len();
                grow(shown, text);
                // Folded, it shows its first line once that has ended, and is drawn again then
                // alone.
                let first = |text: &str| first_line(text, true).is_some();
                let drawn = match row.folded {
                    true => !first(&shown[..start]) && first(shown),
                    false => shown.len() > start,
                };
                drawn.then_some(RowChange::Changed(open.row))
            }
            Kind::Tools(tools) => {
                let tool = tools.get_mut(open.slot)?;
                tool.streamed = tool.streamed.saturating_add(text.len());
                Some(RowChange::Changed(open.row))
            }
            _ => None,
        }
    }

    fn assistant(&mut self, mut message: Message) -> Vec<RowChange> {
        let depth = u8::from(message.parent.is_some());
        self.keep(message.uuid.take(), depth == 0);
        let mut changes = Vec::new();
        for block in message.blocks {
            let open = self.take_open(&message.id, &block);
            let change = match block {
                Block::Text(text) => self.fill_reply(open, text, depth),
                Block::Thinking { text, millis } => {
                    let kind = Kind::Thinking {
                        text,
                        millis,
                        streaming: false,
                    };
                    Some(self.fill(open.map(|open| open.row), kind, depth))
                }
                Block::ToolUse { call, input } => {
                    let mut call = new_call(call, *input, ToolState::Running);
                    call.parent.clone_from(&message.parent);
                    changes.extend(self.fill_call(open, call, depth));
                    continue;
                }
                Block::Other => continue,
            };
            changes.extend(change);
        }
        changes
    }

    /// The open block of `message_id` that `block` fills: a tool call's by its id, else the
    /// first one of its kind.
    fn take_open(&mut self, message_id: &str, block: &Block) -> Option<Open> {
        let at = self.open.iter().position(|open| {
            open.message_id == message_id
                && match (&self.rows[open.row].kind, block) {
                    (Kind::Reply { .. }, Block::Text(_))
                    | (Kind::Thinking { .. }, Block::Thinking { .. }) => true,
                    (Kind::Tools(tools), Block::ToolUse { call, .. }) => {
                        tools.get(open.slot).is_some_and(|tool| tool.id == call.id)
                    }
                    _ => false,
                }
        })?;
        Some(self.open.remove(at))
    }

    /// Puts a reply's whole text in its open row: only its last line, now ended, changes when
    /// it is what streamed, and only its last lines when it grew from it.
    fn fill_reply(&mut self, open: Option<Open>, text: String, depth: u8) -> Option<RowChange> {
        let Some(open) = open else {
            let kind = Kind::Reply {
                text,
                streaming: false,
                cut: false,
            };
            return Some(self.push(kind, depth, false));
        };
        let Kind::Reply {
            text: shown,
            streaming,
            ..
        } = &mut self.rows[open.row].kind
        else {
            return None;
        };
        *streaming = false;
        if *shown == text {
            return ends(&open, shown);
        }
        let grew = text.starts_with(shown.as_str());
        *shown = text;
        Some(if grew {
            RowChange::Grew {
                row: open.row,
                at: shown::again(shown, open.mark, false),
            }
        } else {
            RowChange::Changed(open.row)
        })
    }

    /// Puts `kind` in the open row, keeping how it was folded, or adds a folded row for it.
    fn fill(&mut self, row: Option<usize>, kind: Kind, depth: u8) -> RowChange {
        match row {
            Some(row) => {
                self.rows[row].kind = kind;
                RowChange::Changed(row)
            }
            None => self.push(kind, depth, true),
        }
    }

    /// A turn ended: what still streams or runs is closed, and the result is a row. The calls
    /// stay known by their ids, so a late result or task still finds its call.
    fn result(&mut self, result: TurnEnded, command: bool) -> Vec<RowChange> {
        let mut changes = self.took(&result.took);
        changes.extend(self.close_turn());
        self.goes_on = false;
        self.sending_turn_ended();
        // What the turn did folds to one line, before its result (ADR 0200).
        changes.extend(self.end_turn(result, command));
        changes
    }
}
