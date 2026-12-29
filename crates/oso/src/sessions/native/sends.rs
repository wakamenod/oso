//! What the composer's send key does now, said before it is pressed (ADR 0305, ADR 0308): the
//! mark on the composer's first row and the words in its float, under its text, both from
//! [`outcome`], so that they cannot disagree. A request that takes the composer's text comes with
//! a row of its own.
//!
//! Must not depend on: the UI, threads or the stream. The caller says where the session is and
//! which keys are bound.
//!
//! - The order is the send's own: a secret composer sends nothing, an edit is put back, an idle
//!   session is written to, a full queue takes nothing, and else the text is queued.
//! - The mark says what the key does with the text whatever it is, so a secret composer has the
//!   mark it would have, and only its words say that it sends nothing.
//! - With nothing written while a turn runs, no word is said: a send then queues nothing, the row
//!   above the composer names the key that stops the turn, and a paused queue's heading the send.

use super::queue::{MAX_QUEUED, NotSteered, Queue, Run, Turn};

/// What a composer holds, as far as its words need it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    /// No message: nothing, or white space alone, which [`Queue::send`] refuses.
    Nothing,
    Text,
    /// Text that a secret was yanked into, which is not sent.
    Secret,
}

/// What `C-c C-c` does with the composer's text now, as [`Queue::send`] will decide it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Writes it to the session, which is idle.
    Sends,
    /// Writes it into the turn under way, which reads it after its current tool calls (ADR 0303).
    Steers,
    /// Queues it for the end of the turn under way, as a command runs only between turns.
    QueuesCommand,
    /// Queues it for the end of the turn under way, behind this many of the person's messages.
    QueuesForTurn(usize),
    /// Queues it until the session's process has started.
    QueuesUntilStarts,
    /// Queues it until the session runs again.
    QueuesUntilRuns,
    /// Puts the queued message being edited back in its place.
    PutsBack,
    /// Takes nothing: the queue is full.
    Full,
    /// Runs it in a shell (ADR 0374), whatever the session does: the composer's to say, from its text.
    Runs,
}

/// What `C-c C-c` does with the composer's text now, the session's queue being `queue` and
/// `turn` where the session is, and `able` as in [`Queue::steer`].
pub fn outcome(queue: &Queue, turn: Turn, able: Result<(), NotSteered>) -> Outcome {
    if queue.editing().is_some() {
        return Outcome::PutsBack;
    }
    if turn.run == Run::Running && !turn.busy {
        return Outcome::Sends;
    }
    let steers = queue.steers(turn, able);
    if steers.is_ok() {
        return Outcome::Steers;
    }
    let waiting = queue.waiting().len();
    if waiting >= MAX_QUEUED {
        return Outcome::Full;
    }
    match turn.run {
        Run::Running if steers == Err(NotSteered::Command) => Outcome::QueuesCommand,
        Run::Running => Outcome::QueuesForTurn(waiting),
        Run::Starting => Outcome::QueuesUntilStarts,
        Run::Ended => Outcome::QueuesUntilRuns,
    }
}

/// The kind of a send's mark, which the drawing gives its face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Sends,
    Steers,
    Queues,
    PutsBack,
    Runs,
}

impl Outcome {
    /// The mark on the composer's first row (ADR 0308, Q4), one cell wide.
    pub fn mark(self) -> &'static str {
        match self.mark_kind() {
            MarkKind::Sends => "›",
            MarkKind::Steers => "↳",
            MarkKind::Queues => "⏸",
            MarkKind::PutsBack => "✎",
            // The text's own `!` says it.
            MarkKind::Runs => " ",
        }
    }

    /// The kind of its mark.
    pub fn mark_kind(self) -> MarkKind {
        match self {
            Self::Sends => MarkKind::Sends,
            Self::Steers => MarkKind::Steers,
            Self::PutsBack => MarkKind::PutsBack,
            Self::Runs => MarkKind::Runs,
            Self::QueuesForTurn(_)
            | Self::QueuesCommand
            | Self::QueuesUntilStarts
            | Self::QueuesUntilRuns
            | Self::Full => MarkKind::Queues,
        }
    }
}

/// The keys the words name, as they are bound in the composer now: `None` for one unbound, whose
/// part is left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SendKeys {
    /// `native-composer-send`'s.
    pub send: Option<String>,
    /// `universal-argument`'s, which the prefixed send is written with.
    pub prefix: Option<String>,
    /// `native-composer-cancel`'s.
    pub cancel: Option<String>,
}

/// A piece of what is said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// A key, in the key face.
    Key(String),
    /// Words, in the prompt's face.
    Words(String),
    /// Words that warn: the send will take nothing.
    Warning(&'static str),
}

impl Piece {
    /// Its text.
    pub fn text(&self) -> &str {
        match self {
            Self::Key(text) | Self::Words(text) => text,
            Self::Warning(text) => text,
        }
    }
}

/// A part of what is said, which shows whole or not at all.
pub type Part = Vec<Piece>;

/// What the row under a composer's text says `C-c C-c` does (ADR 0305; ADR 0308, as amended), with
/// `keys`, for `outcome` and what the composer `holds`. Nothing when the send key is unbound and the
/// queue is not full, or when nothing is written while a turn runs.
pub fn words(outcome: Outcome, holds: Holds, keys: &SendKeys) -> Vec<Part> {
    if outcome == Outcome::Full && holds != Holds::Secret {
        return vec![vec![Piece::Warning("queue full")]];
    }
    let Some(send) = keys.send.as_deref() else {
        return Vec::new();
    };
    let says = |words: &str| vec![Piece::Key(send.to_owned()), Piece::Words(words.to_owned())];
    if holds == Holds::Secret {
        let mut part = says(" sends nothing: ");
        part.push(Piece::Warning("secret"));
        return vec![part];
    }
    if holds == Holds::Nothing && matches!(outcome, Outcome::QueuesForTurn(_) | Outcome::Steers) {
        return Vec::new();
    }
    let stops = keys.prefix.as_deref().map(|prefix| {
        let key = format!("{prefix} {send}");
        vec![Piece::Key(key), Piece::Words(" stops and sends".to_owned())]
    });
    let mut parts = match outcome {
        Outcome::Sends => vec![says(" sends")],
        Outcome::Runs => vec![says(" runs")],
        Outcome::Steers => {
            let queues = keys.prefix.as_deref().map(|prefix| {
                let key = format!("{prefix} {prefix} {send}");
                vec![Piece::Key(key), Piece::Words(" queues".to_owned())]
            });
            [Some(says(" steers")), queues]
                .into_iter()
                .flatten()
                .collect()
        }
        Outcome::QueuesCommand => vec![says(" queues: commands run between turns")],
        Outcome::QueuesForTurn(0) => vec![says(" queues for the turn's end")],
        Outcome::QueuesForTurn(behind) => vec![says(&format!(" queues behind {behind}"))],
        Outcome::QueuesUntilStarts => vec![says(" queues until it starts")],
        Outcome::QueuesUntilRuns => vec![says(" queues until it runs again")],
        Outcome::PutsBack => {
            let leaves = keys.cancel.as_deref().map(|cancel| {
                vec![
                    Piece::Key(cancel.to_owned()),
                    Piece::Words(" leaves it as it was".to_owned()),
                ]
            });
            return [Some(says(" puts it back")), leaves]
                .into_iter()
                .flatten()
                .collect();
        }
        // Said above.
        Outcome::Full => Vec::new(),
    };
    let runs = matches!(
        outcome,
        Outcome::QueuesForTurn(_) | Outcome::QueuesCommand | Outcome::Steers
    );
    if let (true, Some(stops)) = (runs, stops) {
        parts.push(stops);
    }
    parts
}

/// The text of `part`, as one string.
#[cfg(test)]
pub fn text_of(part: &[Piece]) -> String {
    part.iter().map(Piece::text).collect()
}

#[cfg(test)]
#[path = "sends/tests.rs"]
mod tests;
