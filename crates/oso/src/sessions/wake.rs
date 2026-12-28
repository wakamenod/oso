//! Wakes (ADR 0302): when the turns of a space's workers end, the note oso writes to the space's
//! orchestrator, and when it goes. These are the rules; the caller says what ended, what holds
//! the orchestrator and the time, and carries out what they come to. [`notice`] makes the note.
//!
//! Must not depend on: threads, the stream, the UI or the app; the caller gives the instants.
//!
//! - Each worker has a [`Rule`]. `end` wakes on each end; `failure` only on a failed one, its
//!   others not kept; `all` once no worker of the orchestrator with that rule is
//!   still working; `quiet` wakes no one but is listed in the next wake that goes; `none` is not
//!   kept at all. A worker given none follows `[sessions] wake`, else `failure`.
//! - An end with a new report of the worker's wakes under `failure` too, and tells its number, never its text (ADR 0352).
//! - An end that went well while a message waits in the worker's queue is held
//!   ([`Wakes::goes_on`]): it wakes once the worker goes on no more. A failed one never is.
//! - Ends join one waiting wake per orchestrator: one entry a worker, its latest end, at most
//!   [`MAX_WORKERS`] workers, the rest counted.
//! - A wake goes only when nothing holds it ([`Holds`]): never while the orchestrator's turn
//!   runs, never before the person's queued messages or an open request, never while the queue
//!   is paused, and not until the person has typed nothing for [`TYPING_QUIET`] in a composer
//!   that holds text.
//! - At most one wake in any [`MINUTE`], and [`IN_AN_HOUR`] in any [`HOUR`], per orchestrator,
//!   sliding windows as the session tools' rate has (ADR 0178). Past them it waits, joined;
//!   nothing waits for the person to type.

pub mod carried;
mod goes_on;
pub mod notice;

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::identity::SessionId;
use super::native::letters::Outcome;
pub use notice::Notice;

/// The most workers one waiting wake lists by name; the ends of others are counted.
pub const MAX_WORKERS: usize = 64;

/// The window in which at most one wake goes.
pub const MINUTE: Duration = Duration::from_secs(60);

/// The longer window, and the most wakes in it.
pub const HOUR: Duration = Duration::from_secs(3600);
pub const IN_AN_HOUR: usize = 20;

/// How long the person must have typed nothing in a composer that holds text before a wake goes.
pub const TYPING_QUIET: Duration = Duration::from_secs(20);

/// What a session keeps of wakes in the sessions record (ADR 0302, step 2b): its own rule, as a
/// worker, and, as an orchestrator, whether the person turned its wakes off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Own {
    /// Its rule; `None` follows `[sessions] wake`.
    pub rule: Option<Rule>,
    /// Its wakes are off: no end of its workers is kept for it.
    pub off: bool,
}

/// What a worker's turn ends wake (ADR 0302, section 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    End,
    Failure,
    All,
    Quiet,
    None,
}

impl Rule {
    /// The rule of a worker that was given none: the person's default, else this, so a turn
    /// that ended well wakes no one and is not kept (ADR 0302, as amended).
    pub const DEFAULT: Self = Self::Failure;

    /// Every rule, in the order completion offers them.
    pub const EVERY: [Self; 5] = [Self::End, Self::Failure, Self::All, Self::Quiet, Self::None];

    /// Whether a turn that ended well wakes by it, at once or with the rest of `all`: what the
    /// brief's report-back line counts on (ADR 0302, section 7, as amended).
    pub fn wakes_on_a_good_end(self) -> bool {
        matches!(self, Self::End | Self::All)
    }

    /// Whether a turn that left a report wakes by it, at once or with the rest of `all` (ADR 0352, section 6).
    pub fn wakes_on_a_report(self) -> bool {
        matches!(self, Self::End | Self::Failure | Self::All)
    }

    /// Its name, as the record, the configuration and the tools spell it.
    pub fn name(self) -> &'static str {
        match self {
            Self::End => "end",
            Self::Failure => "failure",
            Self::All => "all",
            Self::Quiet => "quiet",
            Self::None => "none",
        }
    }

    /// The rule `text` names exactly, if any.
    pub fn parse(text: &str) -> Option<Self> {
        Self::EVERY.into_iter().find(|rule| rule.name() == text)
    }
}

/// How a worker's turn ended, from a fixed list: no word of the worker's is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    TurnEnded,
    Failed(Failure),
}

impl State {
    /// Whether `failure` wakes on it.
    pub fn failed(self) -> bool {
        !matches!(self, Self::TurnEnded)
    }
}

/// Why a turn failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The process ended, with its exit status if it gave one.
    ProcessEnded(Option<i32>),
    ApiError,
    /// The plan's limit, with the local time it resets, if known. Only a restart carries one
    /// yet: oso reads no `rate_limit_event`'s status (step 2a).
    UsageLimit(Option<ClockTime>),
}

/// A local time of day, as the caller read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockTime {
    pub hour: u8,
    pub minute: u8,
}

/// One turn's end of a worker, as oso saw it.
#[derive(Debug, Clone, PartialEq)]
pub struct Ending {
    pub worker: SessionId,
    /// Its name as the record holds it; [`notice`] shows it only if cleaning leaves it as it is.
    pub name: String,
    pub state: State,
    /// How long the turn took, from a native `result`.
    pub took: Option<Duration>,
    /// What it cost, in US dollars, from a native `result`.
    pub cost_usd: Option<f64>,
    /// Whether it sent the orchestrator a `SendMessage` in this turn, read from its own stream;
    /// `None` where oso cannot tell, as for a terminal.
    pub reported: Option<bool>,
    /// The number of a report it filed that nobody read and no wake told yet (ADR 0352, section 6).
    pub report: Option<u64>,
}

/// What holds a wake, as the caller knows it now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Holds {
    /// Wakes are off: for every orchestrator, or for this one.
    pub off: bool,
    /// The orchestrator does not take a wake now: its turn runs, its process does not, its
    /// queue holds itself, or, a terminal, the typing path's conditions do not hold.
    pub busy: bool,
    /// Messages of the person's are queued for it.
    pub persons_queued: bool,
    /// A request of its waits on the person.
    pub request: bool,
    /// Its queue is paused, as after the person's interrupt.
    pub paused: bool,
    /// How long since the person last typed in its composer, while that holds text.
    pub typed_ago: Option<Duration>,
}

impl Holds {
    /// What holds a wake, but for the rates: what is the person's comes first.
    pub fn why(self) -> Option<Why> {
        Some(if self.off {
            Why::Off
        } else if self.busy {
            Why::Busy
        } else if self.persons_queued {
            Why::PersonsQueued
        } else if self.request {
            Why::Request
        } else if self.paused {
            Why::Paused
        } else {
            let left = TYPING_QUIET.checked_sub(self.typed_ago?)?;
            return (!left.is_zero()).then_some(Why::Typing(left));
        })
    }
}

/// Whether a wake goes now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Nothing waits that wakes.
    Nothing,
    /// Take it now.
    Go,
    /// It waits.
    Wait(Why),
}

/// Why a waiting wake does not go, for the log and the modeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Off,
    Busy,
    PersonsQueued,
    Request,
    Paused,
    /// The person is typing; this long until it may go.
    Typing(Duration),
    /// A wake went less than a minute ago; this long until it may go.
    Minute(Duration),
    /// [`IN_AN_HOUR`] went in the last hour; this long until it may go.
    Hour(Duration),
}

/// What an end came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// Its rule is `none`, or `failure` and it ended well.
    Ignored,
    /// Kept, to be listed in the next wake.
    Listed,
    /// Kept, and a wake is due.
    Wakes,
}

/// One worker's latest end, and whether it wakes.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    ending: Ending,
    /// How many of its ends joined since the last wake.
    ends: u32,
    wakes: bool,
    /// Its rule is `all`, and some worker with that rule still works.
    barrier: bool,
    /// Its worker goes on with a message that waited: it wakes once that is over.
    goes_on: bool,
}

/// A message of the orchestrator's to a worker that was not sent (ADR 0370).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LostLetter {
    pub worker: SessionId,
    pub name: String,
    pub outcome: Outcome,
}

/// The wakes of one orchestrator.
#[derive(Debug, Default)]
pub struct Wakes {
    waiting: Vec<Entry>,
    /// Ends of workers past [`MAX_WORKERS`], and whether one of them wakes.
    more: usize,
    more_wakes: bool,
    /// Its messages that were not sent, the last to each worker: told with the next wake, and no wake by themselves.
    lost: Vec<LostLetter>,
    /// When each wake of the last hour went, oldest first.
    sent: VecDeque<Instant>,
}

impl Wakes {
    /// A worker's turn ended under `rule`. `all_still_working`: whether a worker of this
    /// orchestrator with rule `all`, other than this one, still works.
    pub fn ended(&mut self, ending: Ending, rule: Rule, all_still_working: bool) -> Kept {
        let (wakes, barrier) = match rule {
            Rule::None => return Kept::Ignored,
            // What went well is told to no one, and leaves a failed end that waits as it is.
            Rule::Failure if !ending.state.failed() && ending.report.is_none() => {
                return Kept::Ignored;
            }
            Rule::End | Rule::Failure => (true, false),
            Rule::Quiet => (false, false),
            Rule::All => (!all_still_working, all_still_working),
        };
        if !barrier && rule == Rule::All {
            self.release_barrier();
        }
        if let Some(entry) = self
            .waiting
            .iter_mut()
            .find(|e| e.ending.worker == ending.worker)
        {
            entry.ends = entry.ends.saturating_add(1);
            entry.wakes |= wakes;
            entry.barrier = barrier && !entry.wakes;
            // A quiet end wakes no one, and the one held for it is not lost.
            entry.goes_on &= !entry.wakes && !barrier;
            let report = ending.report.or(entry.ending.report);
            entry.ending = Ending { report, ..ending };
        } else if self.waiting.len() < MAX_WORKERS {
            self.waiting.push(Entry {
                ending,
                ends: 1,
                wakes,
                barrier,
                goes_on: false,
            });
        } else {
            self.more += 1;
            self.more_wakes |= wakes;
        }
        if self.due() {
            Kept::Wakes
        } else {
            Kept::Listed
        }
    }

    /// A turn that the person ended had left the report in `ending`: it wakes no one, and is listed in the next wake
    /// (ADR 0352, section 6). An end that waits already stays as it is, with the report.
    pub fn listed(&mut self, ending: Ending) {
        let waiting = (self.waiting.iter_mut()).find(|e| e.ending.worker == ending.worker);
        if let Some(entry) = waiting {
            entry.ending.report = ending.report.or(entry.ending.report);
        } else if self.waiting.len() < MAX_WORKERS {
            self.waiting.push(Entry {
                ending,
                ends: 1,
                wakes: false,
                barrier: false,
                goes_on: false,
            });
        } else {
            self.more += 1;
        }
    }

    /// A message of the orchestrator's was not sent: the next wake says so.
    pub fn letter_lost(&mut self, lost: LostLetter) {
        self.lost.retain(|kept| kept.worker != lost.worker);
        if self.lost.len() < MAX_WORKERS {
            self.lost.push(lost);
        }
    }

    /// The workers with rule `all` changed (one stopped, was archived, or changed its rule):
    /// with none of them still working, the ends that waited for them wake.
    pub fn all_changed(&mut self, all_still_working: bool) {
        if !all_still_working {
            self.release_barrier();
        }
    }

    fn release_barrier(&mut self) {
        // One whose worker goes on waits for that too.
        for entry in (self.waiting.iter_mut()).filter(|e| e.barrier && !e.goes_on) {
            entry.barrier = false;
            entry.wakes = true;
        }
    }

    /// Whether a kept end wakes.
    pub fn due(&self) -> bool {
        self.more_wakes || self.waiting.iter().any(|e| e.wakes)
    }

    /// Whether an end of `worker` waits, listed or waking; maybe, where ends past
    /// [`MAX_WORKERS`] wait, whose workers are not kept.
    pub fn waits_for(&self, worker: &SessionId) -> bool {
        self.more > 0 || (self.waiting.iter()).any(|entry| entry.ending.worker == *worker)
    }

    /// Whether the next wake tells of report `number` of `worker`. One past [`MAX_WORKERS`] is only counted in it.
    pub fn tells(&self, worker: &SessionId, number: u64) -> bool {
        (self.waiting.iter())
            .any(|entry| entry.ending.worker == *worker && entry.ending.report == Some(number))
    }

    /// How many workers' ends wait, listed or waking.
    pub fn len(&self) -> usize {
        self.waiting.len() + self.more
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether the waiting wake holds an end of `worker`, for the workers strip's `in the wake`
    /// (ADR 0307). A worker counted past [`MAX_WORKERS`] is not known by its id.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "ADR 0307's workers strip calls it")
    )]
    pub fn holds(&self, worker: &SessionId) -> bool {
        self.waiting.iter().any(|e| &e.ending.worker == worker)
    }

    /// Whether a wake goes at `now`, under `holds`.
    pub fn next(&self, holds: Holds, now: Instant) -> Next {
        if !self.due() {
            return Next::Nothing;
        }
        match holds.why().or_else(|| self.window_left(now)) {
            Some(why) => Next::Wait(why),
            None => Next::Go,
        }
    }

    /// How long the windows hold a wake at `now`, if they do.
    fn window_left(&self, now: Instant) -> Option<Why> {
        let recent: Vec<Instant> = self
            .sent
            .iter()
            .copied()
            .filter(|at| now.saturating_duration_since(*at) < HOUR)
            .collect();
        if recent.len() >= IN_AN_HOUR {
            let oldest = recent[recent.len() - IN_AN_HOUR];
            return Some(Why::Hour(HOUR - now.saturating_duration_since(oldest)));
        }
        let last = recent.last()?;
        let since = now.saturating_duration_since(*last);
        (since < MINUTE).then(|| Why::Minute(MINUTE - since))
    }

    /// The wake to write now, if one is due: every waiting end but those `all` or a message in the
    /// worker's queue still holds, which wait on. The caller has seen [`Wakes::next`] say
    /// [`Next::Go`].
    pub fn take(&mut self, now: Instant) -> Option<Notice> {
        if !self.due() {
            return None;
        }
        let (held, going): (Vec<Entry>, Vec<Entry>) =
            self.waiting.drain(..).partition(|e| e.barrier || e.goes_on);
        self.waiting = held;
        let more = std::mem::take(&mut self.more);
        self.more_wakes = false;
        while self
            .sent
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= HOUR)
        {
            self.sent.pop_front();
        }
        self.sent.push_back(now);
        Some(Notice::new(
            going.into_iter().map(|e| (e.ending, e.ends)).collect(),
            more,
            std::mem::take(&mut self.lost),
        ))
    }

    /// Drops every waiting end, as the person's `d` on its row or wakes turned off do; says how
    /// many workers' ends went.
    pub fn drop_waiting(&mut self) -> usize {
        let dropped = self.len();
        self.waiting.clear();
        self.more = 0;
        self.more_wakes = false;
        dropped
    }

    /// The waiting ends as a row's words: `fix-login ended, docs-pass failed`.
    pub fn summary(&self) -> String {
        notice::summary(self.waiting.iter().map(|e| (&e.ending, e.ends)), self.more)
    }
}
