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

/// What starts the note of a message oso sent that no replay came of: a later one's came.
const PASSED: &str = "Not confirmed by claude: ";
/// The process ended first.
const ENDED: &str = "Not confirmed by claude, which ended: ";
/// So, and the person's text is in their composer again.
const BACK: &str = "Not confirmed by claude, which ended, and back in the composer: ";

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
}

/// A text oso sent.
#[derive(Debug)]
struct Text {
    text: String,
    /// Whose it is, when an agent's tool started the session with it.
    from: Option<String>,
    /// The person sent it: nothing a start sends is theirs to have back.
    persons: bool,
    /// A turn ended since, with no replay of it.
    ended: bool,
    /// oso's wake (ADR 0302): its row's words.
    wake: Option<String>,
}

impl Text {
    /// The row it is once the CLI took it: a wake by its fixed start too, as one a restart
    /// carried has no words of its row.
    fn row(self) -> Kind {
        let text = self.text;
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

    /// Notes that oso sent `text` as the message a session started with, the person's or oso's
    /// own of their session: as [`Rows::sent`], but it never goes back to the composer.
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

    fn wait_for(&mut self, text: &str, from: Option<String>, persons: bool) -> Option<RowChange> {
        let over = self.sent.texts.len() >= MAX_SENT;
        let passed = over.then(|| self.sent.texts.pop_front()).flatten();
        let text = text.to_owned();
        self.sent.texts.push_back(Text {
            text,
            from,
            persons,
            ended: false,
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
            wake: sent.wake.as_deref(),
        })
    }

    /// A turn ended: what waits was not replayed in it, and may be late.
    pub(super) fn sending_turn_ended(&mut self) {
        for sent in &mut self.sent.texts {
            if !sent.ended {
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
    fn unconfirmed(&mut self, said: &str, sent: &Text) -> RowChange {
        let from = match &sent.from {
            Some(from) => format!("a message from {}: ", one_line(from)),
            None => String::new(),
        };
        let text = sent.text.replace('\n', "\n  ");
        let note = format!("{said}{from}{text}");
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
        let alike = || (self.sent.texts.iter().enumerate()).filter(|(_, sent)| sent.text == text);
        let Some((at, _)) = (alike().find(|(_, sent)| !sent.ended)).or_else(|| alike().next())
        else {
            return self.not_sent(text).into_iter().collect();
        };
        self.sent.version += 1;
        let mut changes = Vec::new();
        for passed in self.sent.texts.drain(..at).collect::<Vec<_>>() {
            changes.push(self.unconfirmed(PASSED, &passed));
        }
        if let Some(sent) = self.sent.texts.pop_front() {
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
