//! What the log says of a native session's queue (ADR 0165, part 2a): at debug, a line each
//! time what holds the queue's first changes, and at trace one for each look, after every
//! event, beside each turn's start and end as the stream says it. Turned on with
//! `RUST_LOG=oso::native_queue=debug` (its own target, [`TARGET`]), it tells why a queued
//! message did not go.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - Counts and flags only: no message's text, which may hold what the person would not log,
//!   and no session's name. A session is its key, as the sessions worker logs it.
//! - Nothing is built while the level is off.
//! - While a buffer that may hold secrets is shown, the log keeps to warnings and errors
//!   (ADR 0078), and these lines with it.

use super::Composing;
use crate::app::App;
use crate::sessions::native::queue::{Held, Pause, Queue, Run, Turn};
use crate::sessions::state::Target;
use crate::sessions::worker::SessionKey;

/// The log's target for every line here, and for a native session's turns as they start and
/// end (`native.rs`).
const TARGET: &str = "oso::native_queue";

/// What a line says of one session's queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Seen {
    queued: usize,
    busy: bool,
    run: Run,
    leaving: bool,
    paused: Option<Pause>,
    editing: bool,
    /// oso waits to exit once idle, or to restart: neither holds the queue, said beside it.
    quit_waits: bool,
    restart_waits: bool,
    held: Option<Held>,
}

impl Seen {
    fn of(queue: &Queue, turn: Turn, quit_waits: bool, restart_waits: bool) -> Self {
        Self {
            queued: queue.waiting().len(),
            busy: turn.busy,
            run: turn.run,
            leaving: turn.leaving,
            paused: queue.paused(),
            editing: queue.editing().is_some(),
            quit_waits,
            restart_waits,
            held: queue.held(turn),
        }
    }
}

/// The line for session `key`'s queue as `seen`.
fn line(key: SessionKey, seen: &Seen) -> String {
    let why = match seen.held {
        None => "sends the first".to_owned(),
        Some(Held::Empty) => "empty".to_owned(),
        Some(Held::Busy) => "held: a turn is under way".to_owned(),
        Some(Held::NotRunning(run)) => format!("held: the process is {run:?}"),
        Some(Held::Leaving) => "held: a restart is under way".to_owned(),
        Some(Held::Paused(pause)) => format!("held: paused ({pause:?})"),
        Some(Held::Editing) => "held: the first is being edited".to_owned(),
    };
    format!(
        "native session {key} queue: {why}; {} queued, busy {}, run {:?}, leaving {}, \
         paused {:?}, editing {}, quit waits {}, restart waits {}",
        seen.queued,
        seen.busy,
        seen.run,
        seen.leaving,
        seen.paused,
        seen.editing,
        seen.quit_waits,
        seen.restart_waits,
    )
}

impl App {
    /// Logs what holds native session `key`'s queue as `turn` has it: at debug when that
    /// changed since the last line, at trace always.
    pub(super) fn log_queue(&mut self, key: SessionKey, turn: Turn) {
        if !log::log_enabled!(target: TARGET, log::Level::Debug) {
            return;
        }
        let quit_waits = self.editor.quit_when_idle();
        let restart_waits = self.editor.restart_when_idle();
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let seen = Seen::of(&native.composing.queue, turn, quit_waits, restart_waits);
        log::trace!(target: TARGET, "{}", line(key, &seen));
        if native.composing.logged != Some(seen) {
            native.composing.logged = Some(seen);
            log::debug!(target: TARGET, "{}", line(key, &seen));
        }
    }
}

/// Logs that what native session `key`'s queue gave (`queued`), or the person's send, was not
/// written, or was refused as a `/clear`, and that the queue waits for the person.
pub(super) fn not_written(key: SessionKey, queued: bool, why: &str) {
    let whose = if queued {
        "the queue's first"
    } else {
        "the person's send"
    };
    log::debug!(target: TARGET, "native session {key} queue: {whose} {why}; it waits for the person");
}

impl Composing {
    /// Notes whether a turn of native session `key` is under way, as `by` says, logging when
    /// that changed. A turn under way, oso's or one it did not start, holds what is sent.
    pub(super) fn note_turn(&mut self, key: SessionKey, busy: bool, by: &str) {
        if busy != self.busy {
            let how = if busy { "started" } else { "ended" };
            log::debug!(target: TARGET, "native session {key}: a turn {how}, as {by}");
            self.turn_since = busy.then(std::time::Instant::now);
        }
        self.busy = busy;
    }

    /// Notes that a turn of native session `key` goes on that ran for `ran` ms before oso took the
    /// session over.
    pub(in crate::app::sessions::hosting::native) fn carried_turn(
        &mut self,
        key: SessionKey,
        ran: u64,
    ) {
        self.note_turn(key, true, "the instance before says");
        let ran = std::time::Duration::from_millis(ran);
        self.turn_since = std::time::Instant::now().checked_sub(ran);
    }

    /// Notes what the stream of native session `key` says of its turn, `target`.
    pub(in crate::app::sessions::hosting::native) fn stream_turn(
        &mut self,
        key: SessionKey,
        target: &Target,
    ) {
        let busy = !matches!(target, Target::Idle { .. } | Target::TurnFailed);
        self.note_turn(key, busy, "the stream says");
    }
}

impl App {
    /// Logs that the person's send to native session `key` waits, as `count` now, `ahead` of
    /// the queue or behind it, as `turn` had the session; the next look is logged afresh.
    pub(super) fn log_queued(&mut self, key: SessionKey, count: usize, ahead: bool, turn: Turn) {
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.composing.logged = None;
        }
        let place = if ahead { "ahead" } else { "behind" };
        log::debug!(
            target: TARGET,
            "native session {key} queue: the person's send waits {place}, {count} queued; busy \
             {}, run {:?}, leaving {}",
            turn.busy,
            turn.run,
            turn.leaving,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{Seen, line};
    use crate::sessions::native::queue::{Queue, Run, Sent, Turn};

    const BUSY: Turn = Turn {
        busy: true,
        run: Run::Running,
        leaving: false,
    };

    #[test]
    fn a_line_says_why_with_counts_and_flags_and_no_text() {
        let mut queue = Queue::default();
        let secret = "token=hunter2 終わってる";
        assert_eq!(queue.send(secret.to_owned(), BUSY), Sent::Queued(1));
        let said = line(7, &Seen::of(&queue, BUSY, true, false));
        assert_eq!(
            said,
            "native session 7 queue: held: a turn is under way; 1 queued, busy true, run \
             Running, leaving false, paused None, editing false, quit waits true, restart \
             waits false"
        );
        assert!(!said.contains("hunter2") && !said.contains("終わってる"));
        let idle = Turn {
            busy: false,
            ..BUSY
        };
        let said = line(7, &Seen::of(&queue, idle, false, false));
        assert!(said.starts_with("native session 7 queue: sends the first; 1 queued"));
    }

    #[test]
    fn a_line_changes_only_when_what_it_says_does() {
        let mut queue = Queue::default();
        let _ = queue.send("a".to_owned(), BUSY);
        let first = Seen::of(&queue, BUSY, false, false);
        assert_eq!(first, Seen::of(&queue, BUSY, false, false));
        let _ = queue.send("b".to_owned(), BUSY);
        assert_ne!(first, Seen::of(&queue, BUSY, false, false), "the count");
        let waits = Seen::of(&queue, BUSY, false, true);
        assert_ne!(
            Seen::of(&queue, BUSY, false, false),
            waits,
            "a restart that waits"
        );
    }
}
