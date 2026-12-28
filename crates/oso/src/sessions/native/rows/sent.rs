//! What oso sent a native session and what the CLI replayed (ADR 0165): a message is the
//! person's only when oso sent its text and the CLI replayed it, or as a slash command the CLI
//! lists, which it never replays (step 2d), and a brief when an agent's tool started the
//! session with it; a message from another session, as its line's `origin` says, a row of its
//! own (ADR 0200); any other replay is a note, or nothing when a command or hook wrapped it. One that waits for its replay is no row (`render::sending_rows`
//! draws it); one whose replay will not come is a note that says so.
//!
//! Must not depend on: threads, files or the UI; methods of [`Rows`] over its own state.

use std::collections::VecDeque;

use super::{Kind, Row, RowChange, Rows, ToolState};
use crate::sessions::driver::event::call;
use crate::sessions::driver::event::incoming::{Came, Incoming};
use crate::sessions::native::render::one_line;
use crate::sessions::transcripts::WRAPPERS;

/// The most texts oso sent that wait for the CLI to replay them.
const MAX_SENT: usize = 8;

/// The most ids kept of messages read into a turn: more than may wait at once.
const MAX_READ: usize = 2 * MAX_SENT;

/// What starts the note of a message oso sent that no replay came of, before and after the program's
/// name: a later one's came.
const PASSED: (&str, &str) = ("Not confirmed by ", ": ");
/// The process ended first.
const ENDED: (&str, &str) = ("Not confirmed by ", ", which ended: ");
/// So, and the person's text is in their composer again.
const BACK: (&str, &str) = (
    "Not confirmed by ",
    ", which ended, and back in the composer: ",
);

/// The person stopped the turn it was sent into, and the CLI dropped it unread.
const DROPPED: (&str, &str) = ("Stopped before ", " read it: ");

/// What starts the note of a message from claude.ai.
const FROM_REMOTE: &str = "From claude.ai, not from oso: ";

/// A command's output that the CLI replays as a message: shown as a note.
const COMMAND_OUTPUT: (&str, &str) = ("<local-command-stdout>", "</local-command-stdout>");

/// The texts oso sent that wait for their replay, oldest first, and how often they changed.
#[derive(Debug, Default)]
pub(super) struct Sent {
    texts: VecDeque<Text>,
    version: u64,
    /// The version of the session's commands they were last looked up in.
    looked_up: u64,
    /// The ids of the last ones read of those sent into a turn, at most [`MAX_READ`]: each may be
    /// said again, the last of several read at once with the text of them all.
    read: VecDeque<String>,
}

/// A text oso sent.
#[derive(Debug)]
struct Text {
    text: String,
    /// Whose it is, when an agent's tool started the session with it.
    from: Option<String>,
    /// The person sent it: nothing a start sends is theirs to have back.
    persons: bool,
    /// The turn it was sent for ended, with no replay of it.
    ended: bool,
    /// The person's stop dropped it, unread.
    dropped: bool,
    /// The person sent it into the turn under way (ADR 0303): its id, by which alone it is known to
    /// be read, and which turn it is for.
    steers: Option<(String, Steers)>,
    /// oso's wake (ADR 0302): its row's words.
    wake: Option<String>,
}

/// Which turn's end a steering message may still outlive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Steers {
    /// The one it was sent into: one that ends before it is read, the CLI starts the next with it.
    First,
    /// None: that turn ended, and it is for the next.
    Next,
}

impl Text {
    /// Whether it was sent into a turn and may yet be read, which its id alone says.
    fn waits_for_its_id(&self) -> bool {
        self.steers.is_some() && !self.ended
    }

    /// The row it is once the CLI took it: a wake by its fixed start too, as one a restart
    /// carried has no words of its row.
    fn row(self) -> Kind {
        let text = self.text;
        // Another agent's message by oso's line too, whoever is said to have sent it (ADR 0370).
        if self.from.is_none()
            && let Some(letter) = letter(&text)
        {
            return letter;
        }
        match (self.from, self.wake) {
            (Some(from), _) => Kind::Brief { from, text },
            (None, Some(summary)) => Kind::Wake {
                summary: Some(summary),
                body: text,
            },
            (None, None) if is_wake(&text) => Kind::Wake {
                summary: None,
                body: text,
            },
            (None, None) => Kind::Prompt(text),
        }
    }
}

/// The row of `text`, a message that oso carried from another agent (ADR 0370), by the line only oso writes first.
pub(super) fn letter(text: &str) -> Option<Kind> {
    let (from, body) = crate::sessions::tools::message::read_back(text)?;
    Some(Kind::Peer {
        from: Some(from.to_owned()),
        body: body.to_owned(),
    })
}

/// Whether `text` is oso's wake, by the header only oso writes first (ADR 0302).
pub(super) fn is_wake(text: &str) -> bool {
    text.starts_with(crate::sessions::wake::notice::HEADER)
}

/// A text oso sent that waits for its replay: of a brief, whose it is; whether the person sent it
/// and whether a turn ended since with no replay of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sending<'a> {
    pub text: &'a str,
    pub from: Option<&'a str>,
    pub persons: bool,
    pub ended: bool,
    /// The person sent it into the turn under way (ADR 0303).
    pub steers: bool,
    /// The person stopped that turn, and it was dropped unread.
    pub dropped: bool,
    /// oso's wake (ADR 0302): its row's words.
    pub wake: Option<&'a str>,
}

impl Rows {
    /// Notes that oso sent `text` as the person's message: its replay is a prompt. The note of
    /// one that waits no more, if too many do.
    #[must_use]
    pub fn sent(&mut self, text: &str) -> Option<RowChange> {
        self.wait_for(text, None, true)
    }

    /// Notes that oso sent `text`, with id `id`, as the person's message into the turn under way (ADR 0303): as
    /// [`Rows::sent`], but it is unconfirmed only once the turn after ended too.
    #[must_use]
    pub fn steered(&mut self, text: &str, id: &str) -> Option<RowChange> {
        let change = self.wait_for(text, None, true);
        // An id of opencode's is of one process: the next may give it again.
        self.sent.read.retain(|read| read != id);
        if let Some(sent) = self.sent.texts.back_mut() {
            sent.steers = Some((id.to_owned(), Steers::First));
        }
        change
    }

    /// As [`Rows::steered`], as the oso before had it: `next` if the turn it was sent into ended.
    #[must_use]
    pub fn steered_before(&mut self, text: &str, id: &str, next: bool) -> Option<RowChange> {
        let change = self.steered(text, id);
        if let Some((_, turn)) = (self.sent.texts.back_mut()).and_then(|sent| sent.steers.as_mut())
            && next
        {
            *turn = Steers::Next;
        }
        change
    }

    /// What waits, for the oso after this one: each text, and of one sent into a turn that may yet be
    /// read, its id and whether that turn ended. One dropped waits for nothing: `M-p` has it.
    pub fn sending_carried(&self) -> impl Iterator<Item = (&str, Option<(&str, bool)>)> {
        (self.sent.texts.iter())
            .filter(|sent| !sent.dropped)
            .map(|sent| {
                let steers = sent.steers.as_ref().filter(|_| !sent.ended);
                let steers = steers.map(|(id, turn)| (id.as_str(), *turn == Steers::Next));
                (sent.text.as_str(), steers)
            })
    }

    /// The person's stop dropped the messages `ids`, sent into the turn and not read: each with
    /// its text, oldest first. They stand as dropped until [`Rows::steers_back`].
    pub fn steers_dropped(&mut self, ids: &[String]) -> Vec<(String, String)> {
        let mut texts = Vec::new();
        for sent in &mut self.sent.texts {
            let steers = sent.steers.as_ref().filter(|(id, _)| ids.contains(id));
            if let Some((id, _)) = steers
                && !sent.dropped
            {
                texts.push((id.clone(), sent.text.clone()));
                (sent.ended, sent.dropped) = (true, true);
                self.sent.version += 1;
            }
        }
        texts
    }

    /// The messages `ids`, dropped, are in the person's composer again: they show no more.
    pub fn steers_back(&mut self, ids: &[String]) {
        (self.sent.texts).retain(|sent| {
            let is_one = (sent.steers.as_ref()).is_some_and(|(id, _)| ids.contains(id));
            !(sent.dropped && is_one)
        });
        self.sent.version += 1;
    }

    /// Whether a message sent into a turn waits to be read, and may be yet.
    pub fn steer_waits(&self) -> bool {
        self.sent.texts.iter().any(Text::waits_for_its_id)
    }

    /// The answer to the message `id`, sent into a turn, does not say whether it was taken.
    pub(super) fn steer_unsaid(&mut self, id: &str) {
        let is_it = |sent: &&mut Text| sent.steers.as_ref().is_some_and(|(its, _)| its == id);
        if let Some(sent) = self.sent.texts.iter_mut().find(is_it) {
            sent.ended = true;
            self.sent.version += 1;
        }
    }

    /// No turn came for the messages sent into one and not read: they are unconfirmed.
    pub fn steers_given_up(&mut self) {
        for sent in &mut self.sent.texts {
            if sent.waits_for_its_id() {
                sent.ended = true;
                self.sent.version += 1;
            }
        }
    }

    /// Whether one more may be sent into the turn under way: else it would push out the oldest
    /// that waits, which the CLI may still read.
    pub fn may_steer(&self) -> bool {
        self.sent.texts.len() + self.joined.len() < MAX_SENT
    }

    /// Notes that oso sent `text` as the message a session started with, the person's or oso's
    /// own of their session, or as another agent's message (ADR 0370): as [`Rows::sent`], but it never goes back to the composer.
    #[must_use]
    pub fn sent_first(&mut self, text: &str) -> Option<RowChange> {
        self.wait_for(text, None, false)
    }

    /// Notes that oso sent `text` as the message an agent's tool started the session with: its
    /// replay is a brief, `from` who it is from. As [`Rows::sent`].
    #[must_use]
    pub fn sent_brief(&mut self, text: &str, from: &str) -> Option<RowChange> {
        self.wait_for(text, Some(from.to_owned()), false)
    }

    /// Notes that oso sent `text` as its wake, whose row says `summary` (ADR 0302): its replay
    /// is oso's row, never the person's, and it never goes back to the composer.
    #[must_use]
    pub fn sent_wake(&mut self, text: &str, summary: &str) -> Option<RowChange> {
        let change = self.wait_for(text, None, false);
        if let Some(sent) = self.sent.texts.back_mut() {
            sent.wake = Some(summary.to_owned());
        }
        change
    }

    /// `text`, sent last, was refused before the agent read it, and will be sent again: it waits for no replay.
    pub fn not_taken(&mut self, text: &str) {
        if let Some(at) = self.sent.texts.iter().rposition(|sent| sent.text == text) {
            self.sent.texts.remove(at);
            self.sent.version += 1;
        }
    }

    fn wait_for(&mut self, text: &str, from: Option<String>, persons: bool) -> Option<RowChange> {
        let over = self.sent.texts.len() >= MAX_SENT;
        let passed = over.then(|| self.sent.texts.pop_front()).flatten();
        let text = text.to_owned();
        self.sent.texts.push_back(Text {
            text,
            from,
            persons,
            ended: false,
            dropped: false,
            steers: None,
            wake: None,
        });
        self.sent.version += 1;
        passed.map(|sent| self.unconfirmed(PASSED, &sent))
    }

    /// Whether a blank line sets a message added now apart from the row before.
    pub fn gap_next(&self) -> bool {
        !matches!(
            self.rows.last().map(|row| &row.kind),
            None | Some(Kind::Result(_))
        )
    }

    /// The texts oso sent that wait for their replay, oldest first.
    pub fn sending(&self) -> impl ExactSizeIterator<Item = Sending<'_>> {
        self.sent.texts.iter().map(|sent| Sending {
            text: &sent.text,
            from: sent.from.as_deref(),
            persons: sent.persons,
            ended: sent.ended,
            steers: sent.steers.is_some(),
            dropped: sent.dropped,
            wake: sent.wake.as_deref(),
        })
    }

    /// A turn ended: what waits was not replayed in it, and may be late. A message sent into it
    /// is for the next.
    pub(super) fn sending_turn_ended(&mut self) {
        for sent in &mut self.sent.texts {
            if let Some((_, turn @ Steers::First)) = &mut sent.steers {
                *turn = Steers::Next;
            } else if !sent.ended {
                sent.ended = true;
                self.sent.version += 1;
            }
        }
    }

    /// The session's commands are those of `version`: what waits that is one, as `runs` says, and
    /// whose turn has not ended, is never replayed, and its row is there, as
    /// [`Rows::sent_command`]'s. Looked up once a version.
    pub fn sending_commands(
        &mut self,
        version: u64,
        runs: impl Fn(&str) -> bool,
    ) -> Vec<RowChange> {
        let mut changes = Vec::new();
        if std::mem::replace(&mut self.sent.looked_up, version) == version {
            return changes;
        }
        let is_one = |sent: &Text| !sent.ended && runs(&sent.text);
        while let Some(at) = self.sent.texts.iter().position(is_one) {
            let Some(sent) = self.sent.texts.remove(at) else {
                break;
            };
            self.sent.version += 1;
            changes.push(self.push(sent.row(), 0, false));
        }
        changes
    }

    /// How often [`Rows::sending`] changed.
    pub fn sending_version(&self) -> u64 {
        self.sent.version
    }

    /// The session runs `program`, not Claude Code: what its notes name.
    pub fn runs_on(&mut self, program: &'static str) {
        self.program = program;
    }

    /// The person's newest text whose turn is under way, which goes back to their composer if the
    /// process ends: one whose turn ended may have run.
    pub fn sending_back(&self) -> Option<&str> {
        self.at_back().map(|at| self.sent.texts[at].text.as_str())
    }

    fn at_back(&self) -> Option<usize> {
        (self.sent.texts.iter()).rposition(|sent| sent.persons && !sent.ended)
    }

    /// The process ended: what waits is replayed no more, and each is a note that says so, and
    /// of [`Rows::sending_back`]'s whether it went `back`.
    pub fn sending_ended(&mut self, back: bool) -> Vec<RowChange> {
        let back = self.at_back().filter(|_| back);
        let sent = std::mem::take(&mut self.sent.texts);
        self.sent.version += 1;
        (sent.iter().enumerate())
            .map(|(at, sent)| {
                let said = if back == Some(at) { BACK } else { ENDED };
                self.unconfirmed(said, sent)
            })
            .collect()
    }

    /// The note of `sent`, which the CLI did not replay: what `said` says of it, and of a brief
    /// whose it is. The text's later lines are further in, so that none reads as another note.
    fn unconfirmed(&mut self, said: (&str, &str), sent: &Text) -> RowChange {
        let (before, after) = if sent.dropped { DROPPED } else { said };
        let program = self.program;
        let from = match &sent.from {
            Some(from) => format!("a message from {}: ", one_line(from)),
            None => String::new(),
        };
        let text = sent.text.replace('\n', "\n  ");
        let note = format!("{before}{program}{after}{from}{text}");
        self.push(Kind::Note(note), 0, false)
    }

    /// oso sent `text` as a listed slash command, never replayed: its row is the person's now.
    pub fn sent_command(&mut self, text: &str) -> RowChange {
        self.push(Kind::Prompt(text.to_owned()), 0, false)
    }

    /// A message the CLI replayed: the person's when oso sent it, after a note of each sent
    /// before it and not replayed; else a note or nothing.
    pub(super) fn replayed(&mut self, text: String) -> Vec<RowChange> {
        // Of two alike, the one whose turn may be under way.
        // One sent into a turn is known by its id alone.
        let alike = || {
            (self.sent.texts.iter().enumerate())
                .filter(|(_, sent)| sent.steers.is_none() && sent.text == text)
        };
        let Some((at, _)) = (alike().find(|(_, sent)| !sent.ended)).or_else(|| alike().next())
        else {
            return self.not_sent(text).into_iter().collect();
        };
        self.take_sent(at)
    }

    /// The messages `ids` were read, as a line of the CLI's says (ADR 0303): the row of each oso
    /// sent into a turn and that waited.
    pub(super) fn took(&mut self, ids: &[String]) -> Vec<RowChange> {
        (ids.iter())
            .filter_map(|id| self.steer_read(id))
            .flatten()
            .collect()
    }

    /// The message `id` was read: its row, if oso sent it into a turn and it waited, or nothing if it
    /// is there already. `None` for an id of no such message.
    fn steer_read(&mut self, id: &str) -> Option<Vec<RowChange>> {
        if self.sent.read.iter().any(|read| read == id) {
            return Some(Vec::new());
        }
        let is_it = |sent: &Text| sent.steers.as_ref().is_some_and(|(its, _)| its == id);
        let at = self.sent.texts.iter().position(is_it)?;
        if self.sent.read.len() == MAX_READ {
            self.sent.read.pop_front();
        }
        self.sent.read.push_back(id.to_owned());
        Some(self.take_sent(at))
    }

    /// The message sent at `at` was taken: its row, after a note of each sent before it, but of one
    /// sent into a turn, which may yet be read.
    fn take_sent(&mut self, at: usize) -> Vec<RowChange> {
        self.sent.version += 1;
        let taken = self.sent.texts.remove(at);
        let before: Vec<Text> = self.sent.texts.drain(..at).collect();
        let (wait, passed): (Vec<_>, Vec<_>) = before.into_iter().partition(Text::waits_for_its_id);
        for sent in wait.into_iter().rev() {
            self.sent.texts.push_front(sent);
        }
        let mut changes: Vec<_> = (passed.iter())
            .map(|passed| self.unconfirmed(PASSED, passed))
            .collect();
        if let Some(sent) = taken {
            // Read while a turn ran, it starts a part of it, as another session's does (ADR 0200).
            let at = self.rows.len();
            if sent.steers.is_some() && at > self.turn_from {
                self.splits.push(at);
            }
            let row = sent.row();
            // oso's wake stands folded, as a peer message does (ADR 0302).
            let folded = matches!(row, Kind::Wake { .. });
            changes.push(self.push(row, 0, folded));
        }
        changes
    }

    /// A message from claude.ai (ADR 0181): a note that says so, whatever it holds, so that none
    /// reads as oso's or the CLI's words, or draws nothing.
    pub(super) fn remote(&mut self, text: &str) -> RowChange {
        self.push(Kind::Note(format!("{FROM_REMOTE}{text}")), 0, false)
    }

    /// A message that is not the person's: a command's output is a note, as is any other
    /// message, and one a command or hook wrapped is nothing.
    pub(super) fn not_sent(&mut self, text: String) -> Option<RowChange> {
        let trimmed = text.trim();
        if let Some(output) = trimmed
            .strip_prefix(COMMAND_OUTPUT.0)
            .and_then(|rest| rest.strip_suffix(COMMAND_OUTPUT.1))
        {
            let output = output.trim();
            // `/compact` says so twice: its boundary, then its output.
            let said = output == "Compacted"
                && matches!(
                    self.rows.last(),
                    Some(Row {
                        kind: Kind::Compacted { .. },
                        ..
                    })
                );
            return (!said && !output.is_empty())
                .then(|| self.push(Kind::Note(output.to_owned()), 0, false));
        }
        if WRAPPERS.iter().any(|start| trimmed.starts_with(start)) {
            return None;
        }
        Some(self.push(Kind::Note(text), 0, false))
    }

    /// A user message: its tool results land on their calls; a replay of the session's own is
    /// the person's, a brief, another session's message (ADR 0200), a note or nothing.
    pub(super) fn user(&mut self, mut message: Incoming) -> Vec<RowChange> {
        let id = message.uuid.clone().filter(|_| message.taken);
        self.keep(message.uuid.take(), message.parent.is_none());
        let mut changes = Vec::new();
        for mut result in message.results {
            let id = result.tool_use_id.clone();
            let mut changed = false;
            let pictures = !result.images.is_empty();
            changes.extend(self.update_call(&id, |tool| {
                if !matches!(tool.state, ToolState::Denied(_)) {
                    tool.state = if result.error {
                        ToolState::Failed
                    } else {
                        ToolState::Done
                    };
                }
                if tool.kind != call::Kind::Edit {
                    result.patch.clear();
                    result.changed = (0, 0);
                }
                changed |= !result.error && !result.patch.is_empty();
                // A call that brought pictures shows open, its labels (ADR 0231, step 8).
                if !result.images.is_empty() {
                    changed = true;
                    tool.folded = false;
                }
                tool.result = Some(result);
            }));
            if (self.call(&id)).is_some_and(|call| call.kind == call::Kind::Agent) {
                changes.extend(self.agent_over(&id));
            }
            // A change shows open: the person sees what was changed without a key.
            if let Some(&(row, _)) = self.calls.get(&id).filter(|_| changed) {
                self.rows[row].folded = false;
                // Pictures that came after its turn folded show under its line (ADR 0200).
                if pictures {
                    changes.extend(self.turn_pictures_of(row));
                }
            }
        }
        // A subagent's prompt is its tool call's input, shown there.
        if message.parent.is_some() || !message.taken {
            return changes;
        }
        // One oso sent into a turn, by its id: its row is of the text oso sent, never the line's, so
        // however the line says that it came, no other words pass for the person's.
        if let Some(read) = id.and_then(|id| self.steer_read(&id)) {
            changes.extend(read);
            return changes;
        }
        // From another session as its line's origin says, whatever its text (ADR 0200).
        if let Some(peer) = message.peer {
            changes.push(self.peer(peer));
            return changes;
        }
        if message.synthetic {
            return changes;
        }
        if let Some(text) = message.text {
            let pictures = (message.came == Came::AsSaid)
                .then_some(message.images)
                .flatten();
            changes.extend(match message.came {
                Came::AsSaid => self.replayed(text),
                // Not oso's, whatever its text: what oso sent still waits for its own replay.
                Came::Elsewhere => self.not_sent(text).into_iter().collect(),
                Came::Remote => vec![self.remote(&text)],
            });
            if let Some(images) = pictures {
                changes.push(self.push(Kind::Pictures(*images), 0, false));
            }
        }
        changes
    }
}
