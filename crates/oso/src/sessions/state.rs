//! A hosted session's state (ADR 0121): the one taxonomy every view shows, and the tracker that
//! turns the rules' verdicts, the process's exit, the person's looks and the review's answers
//! into it, with the debounce and the grace period.
//!
//! Must not depend on: `app` or `dispatch`; the tracker is pure, driven by the
//! instants its caller gives, so its tests need no clock.
//!
//! No state authorises anything: not a paste, not an answer, not an action of an agent.

use std::fmt;
use std::time::{Duration, Instant};

use crate::git::Id;

/// What a dialog that needs the person is (ADR 0121).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    Permission,
    Question,
    Plan,
    /// An MCP server asks for input.
    Elicitation,
    /// Another known dialog.
    Dialog,
    /// A fresh start showed nothing any rule knows for [`STARTUP_WAIT`]: Claude Code may wait
    /// at a startup screen for the person ("A start that shows no prompt, as amended"). Only
    /// the tracker sets it; no rules file can name it.
    Startup,
}

impl Reason {
    /// The reason a rules file names, if it is one: never [`Reason::Startup`], which only the
    /// tracker gives.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "permission" => Self::Permission,
            "question" => Self::Question,
            "plan" => Self::Plan,
            "elicitation" => Self::Elicitation,
            "dialog" => Self::Dialog,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Question => "question",
            Self::Plan => "plan",
            Self::Elicitation => "elicitation",
            Self::Dialog => "dialog",
            Self::Startup => "startup",
        }
    }
}

/// A session's state, most urgent first (ADR 0121).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    /// A known dialog is open.
    NeedsInput(Reason),
    /// The process ended with a non-zero status or a signal oso did not send.
    Failed,
    /// The turn ended with an error, and the person has not seen the session since. Its process
    /// runs and takes the next message: nothing that asks whether a session ended counts it.
    TurnFailed,
    /// A turn is under way.
    Working,
    /// The turn ended, and the directory has changes since the session's baseline that no
    /// review has shown and that are not merged.
    ReadyForReview,
    /// The turn ended, and the person has not seen the session since.
    Done,
    /// The turn ended and has been seen, or the TUI waits at its prompt.
    Idle,
    /// Not running.
    Stopped,
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NeedsInput(reason) => write!(f, "needs input ({})", reason.name()),
            Self::Failed => f.write_str("failed"),
            // Not `failed` alone, which a session that ended is.
            Self::TurnFailed => f.write_str("turn failed"),
            Self::Working => f.write_str("working"),
            Self::ReadyForReview => f.write_str("ready for review"),
            Self::Done => f.write_str("done"),
            Self::Idle => f.write_str("idle"),
            Self::Stopped => f.write_str("stopped"),
        }
    }
}

impl State {
    /// Whether the session's process ended.
    pub fn ended(self) -> bool {
        matches!(self, Self::Stopped | Self::Failed)
    }

    /// Whether it waits for the person's answer.
    pub fn needs_input(self) -> bool {
        matches!(self, Self::NeedsInput(_))
    }

    /// Whether it asks for the person at once: it waits for an answer, or it or its turn failed.
    pub fn calls(self) -> bool {
        matches!(self, Self::NeedsInput(_) | Self::Failed | Self::TurnFailed)
    }

    /// Whether the session runs and waits for its next message, its turn over, well or not.
    pub fn settled(self) -> bool {
        matches!(
            self,
            Self::Idle | Self::Done | Self::ReadyForReview | Self::TurnFailed
        )
    }
}

/// What a look for a session's changes found after its turn ended (ADR 0121, Q5), before a
/// worktree job judges whether they are merged; the tracker takes the verdict as a `bool`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangesFound {
    /// git failed: the state stays as it is.
    Failed,
    /// The tree is the baseline's.
    None,
    /// The tree differs from the baseline: `tree` is it, and `whole` says git read every file
    /// that it does not ignore.
    Some { tree: Id, whole: bool },
}

/// What the rules said of one look at the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    NeedsInput(Reason),
    Working,
    /// Idle; `visible` if a rule saw a sign of it, which needs no debounce.
    Idle {
        visible: bool,
    },
    /// A turn ended with an error, as a native session's stream says; no rule does.
    TurnFailed,
    /// Keep the last state: a full-screen view of the TUI is open, or echo is off.
    Hold,
}

/// How the process ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// Status 0, or stopped by the person or oso.
    Stopped,
    /// A non-zero status, or a signal oso did not send.
    Failed,
}

/// A new state, and since when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub state: State,
    pub since: Instant,
    /// A turn ended: working became needs input, done, failed or idle (ADR 0121, the seam to ADR 0122).
    pub turn_ended: bool,
}

/// No transition but to needs input this long after a session starts (ADR 0121).
pub const GRACE: Duration = Duration::from_secs(3);

/// How long a fresh start may show nothing any rule knows before it needs input (startup): no
/// prompt, no turn, no known dialog ("A start that shows no prompt, as amended").
pub const STARTUP_WAIT: Duration = Duration::from_secs(20);

/// What `question` says of a session that needs input (startup): fixed, never its screen's text,
/// and within a recap's 80 characters.
pub const STARTUP_QUESTION: &str =
    "Claude Code shows no prompt yet: it may wait at a startup screen for the person.";

/// How far apart the idle verdicts that confirm a turn's end are.
pub const CONFIRM_EVERY: Duration = Duration::from_millis(100);

/// How many idle verdicts confirm it.
const CONFIRMATIONS: u8 = 3;

/// The longest a turn's end without a visible sign waits.
pub const CONFIRM_AT_MOST: Duration = Duration::from_millis(700);

/// A move to idle that waits to be confirmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pending {
    first: Instant,
    last: Instant,
    count: u8,
}

/// One session's state, from what it is told.
#[derive(Debug)]
pub struct Tracker {
    state: State,
    since: Instant,
    started: Instant,
    pending: Option<Pending>,
    /// A verdict the grace period kept out, to try again when it ends.
    held_back: bool,
    /// Its state was told once: a session that starts idle and stays so tells it with the
    /// first idle verdict after its grace, else nothing would say it was judged.
    told: bool,
    /// Its verdicts come from a native session's stream (ADR 0165), which says what is true at
    /// once: no grace period holds them back.
    stream: bool,
    /// A fresh spawn that no rule has recognised a screen of yet: past [`STARTUP_WAIT`], a
    /// screen no rule knows needs input (startup). Any verdict but a hold disarms it for good.
    armed: bool,
    /// The failed turn left changes to review, which it says once the failure was seen.
    unmerged: bool,
}

/// How a native session's process begins, as a tracker tells it at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Begun {
    /// It waits at its prompt.
    Idle,
    /// It came over a restart, or from its host, with a turn under way for so long (ADR 0281).
    Working(Duration),
    /// It came from its host done since then, its turn's end told by the oso before and not seen
    /// (ADR 0312, "An end already told, as amended").
    Done(Instant),
    /// As done, its turn having ended with an error.
    TurnFailed(Instant),
}

impl Tracker {
    /// A session that starts, or is resumed, at `now`: idle, in its grace period. A start is
    /// never a turn's end.
    pub fn new(now: Instant) -> Self {
        Self {
            state: State::Idle,
            since: now,
            started: now,
            pending: None,
            held_back: false,
            told: false,
            stream: false,
            armed: false,
            unmerged: false,
        }
    }

    /// A terminal's `claude` spawned at `now` (a new session, a resume or a fork), which
    /// should show its prompt, a turn or a known dialog within [`STARTUP_WAIT`]: as
    /// [`Tracker::new`], armed. A session carried over a restart is not one.
    pub fn fresh(now: Instant) -> Self {
        Self {
            armed: true,
            ..Self::new(now)
        }
    }

    /// A native session that starts, or is resumed, at `now` (ADR 0165): as [`Tracker::new`],
    /// with no grace period, as its stream says what is true at once.
    pub fn stream(now: Instant) -> Self {
        Self {
            stream: true,
            ..Self::new(now)
        }
    }

    /// A native session's start, told at once (ADR 0165, "States", as amended): its process
    /// waits at its prompt, idle, until a message is under way, which a resume, a respawn or a
    /// start with no first message never writes, so no turn's `result` would tell it. `None`
    /// for a terminal session's tracker, which its screen tells, or once a state was told.
    pub fn begun(&mut self) -> Option<Change> {
        if !self.stream {
            return None;
        }
        self.first_word()
    }

    /// How its process `begun`, told at once: [`Tracker::begun`], the turn under way, or the
    /// session done since its turn ended, which is no turn's end now.
    pub fn begun_as(&mut self, begun: Begun, now: Instant) -> Option<Change> {
        match begun {
            Begun::Working(ran) if let Some(since) = now.checked_sub(ran) => {
                self.verdict(Target::Working, since)
            }
            Begun::Done(since) if self.stream => self.become_(State::Done, since.min(now)),
            Begun::TurnFailed(since) if self.stream => {
                self.become_(State::TurnFailed, since.min(now))
            }
            _ => self.begun(),
        }
    }

    #[cfg(test)]
    pub fn state(&self) -> State {
        self.state
    }

    /// Since when the state holds.
    #[cfg(test)]
    pub fn since(&self) -> Instant {
        self.since
    }

    /// When the screen should be judged again with nothing new on it: to confirm a turn's end,
    /// or once the grace period is over. `None` while nothing waits, so that no timer runs.
    pub fn due(&self) -> Option<Instant> {
        let confirm = self.pending.map(|p| p.last + CONFIRM_EVERY);
        let grace = self.held_back.then_some(self.started + GRACE);
        // Once it fired, nothing waits: the state stays until a rule says otherwise.
        let startup = (self.armed && self.state != State::NeedsInput(Reason::Startup))
            .then_some(self.started + STARTUP_WAIT);
        [confirm, grace, startup].into_iter().flatten().min()
    }

    /// Whether the debounce waits: for `session-explain`.
    #[cfg(test)]
    pub fn confirming(&self) -> Option<u8> {
        self.pending.map(|p| p.count)
    }

    /// A look at `now` that no rule knew: idle, as [`Tracker::verdict`] has it, or, for an
    /// armed start past [`STARTUP_WAIT`], needs input (startup).
    pub fn unknown(&mut self, now: Instant) -> Option<Change> {
        if self.state.ended() {
            return None;
        }
        if self.armed && now >= self.started + STARTUP_WAIT {
            self.pending = None;
            self.held_back = false;
            return self.become_(State::NeedsInput(Reason::Startup), now);
        }
        self.judge(Target::Idle { visible: false }, now)
    }

    /// The rules' verdict on the screen at `now`, from a rule that matched or a stream. Any
    /// but a hold, which a view or withheld rows give, disarms the start's wait.
    pub fn verdict(&mut self, target: Target, now: Instant) -> Option<Change> {
        if target != Target::Hold {
            self.armed = false;
        }
        self.judge(target, now)
    }

    /// A look at `now` that a view holds, under a title that rests after it spun: a turn under
    /// way ends as an idle look without a sign ends it; any other state is held.
    pub fn held_at_rest(&mut self, now: Instant) -> Option<Change> {
        let target = if self.state == State::Working {
            Target::Idle { visible: false }
        } else {
            Target::Hold
        };
        self.verdict(target, now)
    }

    fn judge(&mut self, target: Target, now: Instant) -> Option<Change> {
        if self.state.ended() {
            return None;
        }
        let in_grace = !self.stream && now < self.started + GRACE;
        if in_grace && !matches!(target, Target::NeedsInput(_) | Target::Hold) {
            self.pending = None;
            self.held_back = true;
            return None;
        }
        self.held_back = false;
        match target {
            Target::Hold => {
                self.pending = None;
                None
            }
            Target::NeedsInput(reason) => {
                self.pending = None;
                self.become_(State::NeedsInput(reason), now)
            }
            Target::Working => {
                self.pending = None;
                self.become_(State::Working, now)
            }
            Target::Idle { visible } => self.idle(visible, now),
            // Over a dialog too: that was seen, but not how the turn ended.
            Target::TurnFailed if matches!(self.state, State::Working | State::NeedsInput(_)) => {
                self.pending = None;
                self.become_(State::TurnFailed, now)
            }
            Target::TurnFailed => self.idle(true, now),
        }
    }

    /// An idle verdict: at once from a state the turn has left, and from working or a dialog
    /// once confirmed.
    fn idle(&mut self, visible: bool, now: Instant) -> Option<Change> {
        if !matches!(self.state, State::Working | State::NeedsInput(_)) {
            self.pending = None;
            return self.first_word();
        }
        if !visible {
            let pending = self.pending.get_or_insert(Pending {
                first: now,
                last: now,
                count: 0,
            });
            if pending.count == 0 || now >= pending.last + CONFIRM_EVERY {
                pending.count += 1;
                pending.last = now;
            }
            let confirmed =
                pending.count >= CONFIRMATIONS || now >= pending.first + CONFIRM_AT_MOST;
            if !confirmed {
                return None;
            }
        }
        self.pending = None;
        // Only a turn's end makes a session done; a dialog the person answered was seen.
        let next = if self.state == State::Working {
            State::Done
        } else {
            State::Idle
        };
        self.become_(next, now)
    }

    /// The process ended at `now`.
    pub fn exited(&mut self, exit: Exit, now: Instant) -> Option<Change> {
        self.pending = None;
        self.held_back = false;
        self.armed = false;
        let next = match exit {
            Exit::Stopped => State::Stopped,
            Exit::Failed => State::Failed,
        };
        self.become_(next, now)
    }

    /// The person has seen the session: shown in the selected window of a focused oso window
    /// for 2 s. Reading it through a tool does not count.
    pub fn seen(&mut self, now: Instant) -> Option<Change> {
        match self.state {
            State::Done => self.become_(State::Idle, now),
            State::TurnFailed if self.unmerged => self.become_(State::ReadyForReview, now),
            State::TurnFailed => self.become_(State::Idle, now),
            _ => None,
        }
    }

    /// What `git diff` found after a turn ended: `unmerged` if the directory changed since the
    /// session's baseline (ADR 0121, Q5) and those changes are not merged. Only a session the
    /// turn left done or idle takes it at once; one whose turn failed, once that was seen.
    pub fn changes(&mut self, unmerged: bool, now: Instant) -> Option<Change> {
        if unmerged && matches!(self.state, State::Done | State::Idle) {
            return self.become_(State::ReadyForReview, now);
        }
        self.unmerged = unmerged && self.state == State::TurnFailed;
        None
    }

    /// A review of the session was opened, which shows its changes.
    pub fn review_opened(&mut self, now: Instant) -> Option<Change> {
        self.unmerged = false;
        if self.state == State::ReadyForReview {
            return self.become_(State::Idle, now);
        }
        None
    }

    /// A listing found the session's worktree clean and its branch merged, reading its changes
    /// at `looked_at`: its changes need no review (ADR 0121, "Merged work is not ready for
    /// review, as amended"). A session ready for review only since then keeps it, as its
    /// changes may be newer than what was read.
    pub fn work_merged(&mut self, looked_at: Instant, now: Instant) -> Option<Change> {
        if self.since > looked_at {
            return None;
        }
        self.review_opened(now)
    }

    fn become_(&mut self, next: State, now: Instant) -> Option<Change> {
        if next == self.state {
            return None;
        }
        self.told = true;
        self.unmerged = false;
        let turn_ended = self.state == State::Working
            && matches!(
                next,
                State::NeedsInput(_) | State::Done | State::TurnFailed | State::Idle
            );
        self.state = next;
        self.since = now;
        Some(Change {
            state: next,
            since: now,
            turn_ended,
        })
    }

    /// The state it started in, as a change, if no change has told one yet: an idle start
    /// is judged too, and its time in the state counts from the start.
    fn first_word(&mut self) -> Option<Change> {
        if std::mem::replace(&mut self.told, true) {
            return None;
        }
        Some(Change {
            state: self.state,
            since: self.since,
            turn_ended: false,
        })
    }
}

#[cfg(test)]
mod tests;
