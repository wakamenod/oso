//! A native session's earlier turns among its rows (ADR 0165, step 5): what its transcript
//! said, folded in as the stream's events are, before anything its process says.
//!
//! Must not depend on: threads, files or the UI; methods of [`Rows`] over its own state.
//!
//! - A message the transcript marks as the person's is a prompt, or the brief an agent's tool
//!   started the session with, the first one only; a message from another session its own row
//!   that starts a turn, also one queued while a turn ran (ADR 0200). One of the person's that a
//!   turn read as it ran is a prompt that starts a part of it, never a brief (ADR 0303). Any
//!   other is what its replay would show: a command's output a note, a wrapped one nothing. One
//!   from claude.ai is a note that says so (ADR 0181).
//! - Replies, thinking and tool calls are rows as they are live, folded and grouped by the
//!   same rules. A call whose result the transcript does not hold is unfinished.
//! - No turn has a result row: the transcript keeps none. A turn's line says when its newest line
//!   was written as when it ended (ADR 0327).
//! - The ids of the session's own newest messages, live or read, are kept, at most
//!   [`MAX_KEPT`]: a later start reads only what its transcript holds after them (part 5b).

use super::{Changes, Kind, RowChange, Rows};
use crate::sessions::driver::claude::wire::transcript::Said;
use crate::sessions::transcripts::WRAPPERS;
use crate::sessions::worktree::brief::{self, Form};

/// The most ids of the session's newest messages kept.
pub const MAX_KEPT: usize = 64;

impl Rows {
    /// Whether any row is of the conversation: a note of oso's, or a line that did not read,
    /// is not.
    pub fn holds_conversation(&self) -> bool {
        (self.rows.iter()).any(|row| {
            !matches!(
                row.kind,
                Kind::Note(_) | Kind::Shelled(_) | Kind::Unreadable(_)
            )
        })
    }

    /// Whether the person wrote a message among these rows, which lets a worker of an agent's tell them something (ADR
    /// 0393). A brief is none, nor one that lost its starter's name, as a transcript does not say whose it is and a row
    /// then takes it for a prompt; nor are oso's wake and another agent's message, which are rows of their own.
    pub fn person_wrote(&self) -> bool {
        (self.rows.iter().rev()).any(|row| match &row.kind {
            Kind::Prompt(text) => brief::form(text.trim_start()).is_none(),
            _ => false,
        })
    }

    /// The ids of the session's own newest messages, the newest first: those its transcript's
    /// later turns follow on (step 5).
    pub fn kept_ids(&self) -> Vec<String> {
        self.kept.iter().rev().cloned().collect()
    }

    /// Keeps `uuid`, a line's id, if it is the session's own.
    pub(super) fn keep(&mut self, uuid: Option<String>, own: bool) {
        let Some(uuid) = uuid.filter(|_| own) else {
            return;
        };
        if self.kept.len() == MAX_KEPT {
            self.kept.pop_front();
        }
        self.kept.push_back(uuid);
    }

    /// Folds in `said`, a session's earlier turns, oldest first, and says which rows changed:
    /// once each, in their order.
    /// `first` says whether the conversation's first message is among them.
    #[cfg(test)]
    pub fn past(&mut self, said: Vec<Said>, first: bool) -> Vec<RowChange> {
        self.past_at(said, &[], first)
    }

    /// As [`Rows::past`], `at` saying when each line was written, in milliseconds since the
    /// epoch, where its transcript says: each turn folds once the next starts, the last once all
    /// are in, its line saying how long it took by them (ADR 0200).
    pub fn past_at(
        &mut self,
        said: Vec<Said>,
        at: &[Option<u64>],
        mut first: bool,
    ) -> Vec<RowChange> {
        let mut changes = Changes::default();
        // A turn the rows hold whose result never came stays open.
        self.turn_from = self.rows.len();
        // When the turn under way started, and its newest line was written.
        let (mut started, mut newest) = (None, None);
        for (index, said) in said.into_iter().enumerate() {
            let written = at.get(index).copied().flatten();
            if matches!(
                said,
                Said::Prompt { .. }
                    | Said::Steered { .. }
                    | Said::Remote { .. }
                    | Said::Peer { .. }
            ) {
                let from = std::mem::replace(&mut self.turn_from, self.rows.len());
                let took = took(started, newest);
                for change in self.fold_turn(from, self.rows.len(), (took, seconds(newest))) {
                    changes.add(change);
                }
                // A message that came into a turn says when it was sent, which may be before the
                // line above it was written: its part starts once that was.
                started = match said {
                    Said::Peer { .. } | Said::Steered { .. } => written.max(newest),
                    _ => written,
                };
            }
            started = started.or(written);
            // The newest, as a queued message says when it was sent.
            newest = newest.max(written);
            let changed = match said {
                Said::Prompt { text, uuid, images } => {
                    self.keep(uuid, true);
                    let mut changed: Vec<_> =
                        self.past_prompt(text, &mut first).into_iter().collect();
                    if !images.is_empty() {
                        changed.push(self.push(Kind::Pictures(images), 0, false));
                    }
                    changed
                }
                Said::Steered { text, uuid } => {
                    first = false;
                    self.keep(uuid, true);
                    self.past_prompt(text, &mut first).into_iter().collect()
                }
                // Never the person's here nor a brief (ADR 0181), and the first message if it
                // is: no later one is a brief then.
                Said::Remote { text, uuid } => {
                    first = false;
                    self.keep(uuid, true);
                    vec![self.remote(&text)]
                }
                Said::Peer { peer, uuid } => {
                    self.keep(uuid, true);
                    vec![self.peer(peer)]
                }
                Said::User(mut message) => {
                    let text = (message.text.take())
                        .filter(|_| !message.synthetic && message.parent.is_none());
                    let mut changed = self.user(message);
                    changed.extend(text.and_then(|text| self.not_sent(text)));
                    changed
                }
                Said::Assistant(message) => self.assistant(message),
                Said::Compacted { pre, post, uuid } => {
                    self.keep(uuid, true);
                    vec![self.push(Kind::Compacted { pre, post }, 0, false)]
                }
            };
            for change in changed {
                changes.add(change);
            }
        }
        // A process that came over `oso-restart` runs the last on: its calls wait still, and
        // its result folds it (ADR 0281).
        if std::mem::take(&mut self.goes_on) {
            return changes.into_iter().collect();
        }
        // No process runs them now.
        for change in self.unfinish_turn() {
            changes.add(change);
        }
        let from = std::mem::replace(&mut self.turn_from, self.rows.len());
        let end = (took(started, newest), seconds(newest));
        for change in self.fold_turn(from, self.rows.len(), end) {
            changes.add(change);
        }
        changes.into_iter().collect()
    }

    /// Whether the next read of the earlier turns leaves the last one under way, as a process
    /// that came over `oso-restart` runs it on (ADR 0281); a turn's end forgets it.
    pub fn turn_goes_on(&mut self, on: bool) {
        self.goes_on = on;
    }

    /// Notes whose the session's first message is when an agent's tool started it, for the
    /// next read of its transcript.
    pub fn note_started_by(&mut self, from: Option<String>) {
        self.started_by = from;
    }

    /// A message the transcript marks as the person's, the conversation's `first` or not: a
    /// prompt, unless a command or a hook wrapped it, or it is the brief the session started
    /// with. The transcript does not say whose it is: it is a brief when it starts as oso
    /// starts one, and one of a worktree, which the person hands off too, only where an agent's
    /// tool started the session.
    fn past_prompt(&mut self, text: String, first: &mut bool) -> Option<RowChange> {
        let start = text.trim_start();
        if WRAPPERS.iter().any(|wrapper| start.starts_with(wrapper)) {
            return self.not_sent(text);
        }
        // oso's wake is no prompt of the person's (ADR 0302).
        if super::sent::is_wake(&text) {
            *first = false;
            let kind = Kind::Wake {
                summary: None,
                body: text,
            };
            return Some(self.push(kind, 0, true));
        }
        // Nor is another agent's message (ADR 0370).
        if let Some(kind) = super::sent::letter(&text) {
            *first = false;
            return Some(self.push(kind, 0, true));
        }
        let from = match std::mem::take(first).then(|| brief::form(start)).flatten() {
            Some(Form::Directory) => Some(self.started_by.take().unwrap_or_else(brief::unknown)),
            Some(Form::Worktree) => self.started_by.take(),
            None => None,
        };
        let kind = match from {
            Some(from) => Kind::Brief { from, text },
            None => Kind::Prompt(text),
        };
        Some(self.push(kind, 0, false))
    }
}

/// `millis` since the epoch, in seconds.
fn seconds(millis: Option<u64>) -> Option<i64> {
    i64::try_from(millis? / 1000).ok()
}

/// How long a turn took, from when its first line was written to its newest: none unless both
/// are known, the newest not before the first.
fn took(started: Option<u64>, newest: Option<u64>) -> Option<u64> {
    newest?.checked_sub(started?)
}
