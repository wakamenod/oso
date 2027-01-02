//! What a session tells the person with `tell_person` (ADR 0393): who may call it, how often, what its words
//! are made of, and which notices nobody has seen.
//!
//! Must not depend on: `app`, `dispatch`, `config` or a clock; this is pure, driven by the instants its caller
//! gives.
//!
//! - oso cannot know whether the person asked to be told. So a session the person never spoke with may not
//!   tell them, and each may so many times an hour.
//! - The words are an agent's: one line, cut, with nothing that hides, reorders or moves.
//! - **A notice is seen** once its conversation was in view for [`SEEN_AFTER`] in front of somebody: of a person
//!   who used oso within [`PRESENT`] before it came, or since. A conversation left open on a desk that
//!   nobody sits at shows its notice until they are back.
//! - A session has one notice at a time, its newest.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

use oso_core::command::Reach;
use oso_core::editor::row_text;
use oso_core::minibuffer::cut_to;

use super::identity::SessionId;
use super::tools::{Asks, Tool};

/// `tell_person`'s rules: it shows words and changes nothing else, with no question.
pub const TOOL: Tool = Tool {
    name: "tell_person",
    reach: Reach::Change,
    asks: Asks::No,
    destructive: false,
    outside: false,
    starts: false,
};

/// What a notice says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// What the session's agent told, in its words.
    Told { failed: bool },
    /// Its process ended by itself while work of its ran in the background: oso says it, as nothing else would.
    Ended,
}

impl News {
    /// Whether it is told as a failure.
    pub fn failed(self) -> bool {
        match self {
            Self::Told { failed } => failed,
            Self::Ended => true,
        }
    }
}

/// How a session's process ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct End {
    /// Background work ran, as its stream counted it last; one that never gave a count ran none.
    pub working: bool,
    /// oso or the person ended it, or it goes on at once: a stop, a switch, a restart, an exit.
    pub asked: bool,
    pub archived: bool,
}

/// Whether oso tells the person of `end` of a session itself: only where the session itself may tell them things.
pub fn tells_end(end: End, session: Teller) -> bool {
    end.working && !end.asked && !end.archived && may_tell(session).is_ok()
}

/// The longest words taken, in bytes.
pub const MAX_BYTES: usize = 1024;
/// The most cells of them shown.
pub const MAX_CELLS: usize = 120;

/// The most notices of one session in [`HOUR`], and the least time between two of them.
pub const AN_HOUR: usize = 6;
pub const HOUR: Duration = Duration::from_hours(1);
pub const APART: Duration = Duration::from_mins(1);

/// How long a conversation is in view before its notice counts as seen.
pub const SEEN_AFTER: Duration = Duration::from_secs(2);
/// How long before a notice the person may have used oso last and still be taken to sit at it.
pub const PRESENT: Duration = Duration::from_secs(30);

/// The sessions whose notices are counted before those with none in the hour go.
const MAX_COUNTED: usize = 256;

/// What a worker is told that the person never wrote to.
pub const NOT_THE_PERSONS: &str = "the person never wrote to your session: tell the session that started you, which may tell them";

/// What a session is told that oso cannot show a notice of yet.
pub const NOT_HERE: &str =
    "oso shows notices of its native Claude sessions only: say it in your reply instead";

/// What `tell_person` needs to know of its caller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Teller {
    /// A native session on Claude Code.
    pub native: bool,
    /// An agent started it.
    pub started_by_another: bool,
    /// The person wrote a message to it.
    pub written_to: bool,
}

/// Whether the caller may tell the person something.
///
/// # Errors
///
/// Why it may not, for the agent.
pub fn may_tell(caller: Teller) -> Result<(), &'static str> {
    if !caller.native {
        return Err(NOT_HERE);
    }
    if caller.started_by_another && !caller.written_to {
        return Err(NOT_THE_PERSONS);
    }
    Ok(())
}

/// `text` as a notice shows it: one line of at most [`MAX_CELLS`].
///
/// # Errors
///
/// Why it is no words to show, for the agent.
pub fn words(text: &str) -> Result<String, String> {
    if text.len() > MAX_BYTES {
        return Err(format!(
            "tell_person's \"text\" is at most {MAX_BYTES} bytes"
        ));
    }
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = row_text(&line);
    if line.trim().is_empty() {
        return Err("tell_person needs words in its \"text\"".to_owned());
    }
    let (shown, cut) = cut_to(&line, MAX_CELLS);
    Ok(format!("{shown}{cut}"))
}

/// When each session told the person something in the last [`HOUR`].
#[derive(Debug, Default)]
pub struct Counts(HashMap<SessionId, VecDeque<Instant>>);

impl Counts {
    /// Counts a notice of `session` at `now`, or refuses it.
    ///
    /// # Errors
    ///
    /// How long the session has to wait, for the agent.
    pub fn admit(&mut self, session: &SessionId, now: Instant) -> Result<(), String> {
        let within = |at: &Instant| now.saturating_duration_since(*at) < HOUR;
        if self.0.len() >= MAX_COUNTED && !self.0.contains_key(session) {
            (self.0).retain(|_, told| told.back().is_some_and(within));
        }
        let told = self.0.entry(session.clone()).or_default();
        while told.front().is_some_and(|at| !within(at)) {
            told.pop_front();
        }
        let left = |at: Option<&Instant>, time: Duration| {
            at.and_then(|at| time.checked_sub(now.saturating_duration_since(*at)))
                .filter(|left| !left.is_zero())
        };
        let full = (told.len() >= AN_HOUR).then(|| left(told.front(), HOUR));
        let Some(wait) = left(told.back(), APART).max(full.flatten()) else {
            told.push_back(now);
            return Ok(());
        };
        Err(format!(
            "a session tells the person at most {AN_HOUR} things an hour and one a minute; wait {} s, or say it in your \
             reply; do not reach them another way meanwhile",
            wait.as_secs() + u64::from(wait.subsec_nanos() > 0)
        ))
    }
}

/// A notice nobody has seen.
#[derive(Clone, Copy, Debug)]
pub struct Unseen {
    pub failed: bool,
    pub since: Instant,
    /// When the person last went to it.
    pub gone_to: Option<Instant>,
    /// Since when its conversation is in view.
    viewed: Option<Instant>,
}

/// The notices nobody has seen, by what names their session.
#[derive(Debug)]
pub struct Notices<K>(BTreeMap<K, Unseen>);

impl<K> Default for Notices<K> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<K: Ord + Copy> Notices<K> {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, key: K) -> Option<&Unseen> {
        self.0.get(&key)
    }

    pub fn iter(&self) -> impl Iterator<Item = (K, &Unseen)> {
        self.0.iter().map(|(key, unseen)| (*key, unseen))
    }

    /// Session `key` told the person something at `now`, in the place of what it told before.
    pub fn came(&mut self, key: K, failed: bool, now: Instant) {
        let unseen = Unseen {
            failed,
            since: now,
            gone_to: None,
            viewed: None,
        };
        self.0.insert(key, unseen);
    }

    /// The person went to the notice of `key` at `now`.
    pub fn went_to(&mut self, key: K, now: Instant) {
        if let Some(unseen) = self.0.get_mut(&key) {
            unseen.gone_to = Some(now);
        }
    }

    /// The notice of `key` is seen, or its session is gone.
    pub fn forget(&mut self, key: K) {
        self.0.remove(&key);
    }

    /// Looks at `now` at which conversations are `in_view`, the person having used oso last at `used`.
    /// Those whose notice is seen by now, which goes.
    pub fn look(
        &mut self,
        now: Instant,
        used: Option<Instant>,
        in_view: impl Fn(K) -> bool,
    ) -> Vec<K> {
        let mut seen = Vec::new();
        for (&key, unseen) in &mut self.0 {
            unseen.viewed = in_view(key).then(|| unseen.viewed.unwrap_or(now));
            if unseen.seen_at(used).is_some_and(|at| at <= now) {
                seen.push(key);
            }
        }
        for key in &seen {
            self.0.remove(key);
        }
        seen
    }

    /// When the next one is seen, if nothing changes.
    pub fn due(&self, used: Option<Instant>) -> Option<Instant> {
        self.0.values().filter_map(|one| one.seen_at(used)).min()
    }
}

impl Unseen {
    /// When it is seen, its conversation staying in view: never while nobody is there.
    fn seen_at(&self, used: Option<Instant>) -> Option<Instant> {
        let present = used.is_some_and(|used| used + PRESENT >= self.since);
        self.viewed
            .filter(|_| present)
            .map(|viewed| viewed + SEEN_AFTER)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use oso_core::minibuffer::cells_of;

    use super::*;

    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn a_session_the_person_speaks_with_may_tell_them_and_an_agents_worker_may_not() {
        let caller = |started_by_another, written_to| Teller {
            native: true,
            started_by_another,
            written_to,
        };
        assert_eq!(may_tell(caller(false, false)), Ok(()));
        assert_eq!(may_tell(caller(false, true)), Ok(()));
        assert_eq!(
            may_tell(caller(true, true)),
            Ok(()),
            "a worker they wrote to"
        );
        assert_eq!(may_tell(caller(true, false)), Err(NOT_THE_PERSONS));
        assert_eq!(may_tell(Teller::default()), Err(NOT_HERE));
    }

    #[test]
    fn an_end_is_told_only_if_nobody_asked_for_it_and_work_ran() {
        let theirs = Teller {
            native: true,
            ..Teller::default()
        };
        let crash = End {
            working: true,
            ..End::default()
        };
        assert!(tells_end(crash, theirs));
        for end in [
            End {
                working: false,
                ..crash
            },
            End {
                asked: true,
                ..crash
            },
            End {
                archived: true,
                ..crash
            },
        ] {
            assert!(!tells_end(end, theirs), "{end:?}");
        }
        let worker = Teller {
            started_by_another: true,
            ..theirs
        };
        assert!(!tells_end(crash, worker), "an agent's worker");
        let spoken_with = Teller {
            written_to: true,
            ..worker
        };
        assert!(tells_end(crash, spoken_with));
        assert!(!tells_end(crash, Teller::default()), "not native");
    }

    #[test]
    fn the_words_are_one_line_that_hides_and_reorders_nothing() {
        let said = words("  The dist\n\tis ready\u{202e}\u{1b}[2J \u{200b}now ").unwrap();
        assert!(
            !said.contains(['\n', '\t', '\u{202e}', '\u{1b}', '\u{200b}']),
            "{said:?}"
        );
        assert!(said.starts_with("The dist is ready"), "{said:?}");
        assert!(words(" \n\t ").is_err());
        assert!(words(&"a".repeat(MAX_BYTES + 1)).is_err());
        let long = words(&"配布物".repeat(100)).unwrap();
        assert!(cells_of(&long) <= MAX_CELLS && long.ends_with('…'));
    }

    #[test]
    fn a_session_tells_six_things_an_hour_and_one_a_minute() {
        let (start, mut counts) = (Instant::now(), Counts::default());
        let (one, other) = (
            SessionId::from_random([1; 16]),
            SessionId::from_random([2; 16]),
        );
        assert_eq!(counts.admit(&one, start), Ok(()));
        let why = counts.admit(&one, start + s(20)).unwrap_err();
        assert!(why.contains("wait 40 s"), "{why}");
        assert_eq!(counts.admit(&other, start + s(20)), Ok(()), "its own");
        for n in 1..6 {
            assert_eq!(counts.admit(&one, start + s(60 * n)), Ok(()), "{n}");
        }
        // A refused one does not count, and the first is forgotten after an hour.
        let why = counts.admit(&one, start + s(600)).unwrap_err();
        assert!(why.contains("wait 3000 s"), "{why}");
        assert_eq!(counts.admit(&one, start + s(3600)), Ok(()));
        assert!(
            counts.admit(&one, start + s(3661)).is_ok(),
            "the second too"
        );
    }

    #[test]
    fn a_notice_is_seen_after_two_seconds_in_view_of_somebody() {
        let (start, mut notices) = (Instant::now(), Notices::default());
        let used = Some(start);
        notices.came(1, false, start + s(10));
        assert_eq!(notices.due(used), None, "out of view");
        assert!(notices.look(start + s(20), used, |_| true).is_empty());
        assert_eq!(notices.due(used), Some(start + s(22)));
        // Out of view and back: it begins anew.
        assert!(notices.look(start + s(21), used, |_| false).is_empty());
        assert!(notices.look(start + s(23), used, |_| true).is_empty());
        assert_eq!(notices.look(start + s(25), used, |_| true), [1]);
        assert!(notices.is_empty());
    }

    #[test]
    fn one_in_view_of_nobody_stays_until_they_use_oso_again() {
        let (start, mut notices) = (Instant::now(), Notices::default());
        let left = Some(start);
        notices.came(1, true, start + s(900));
        for n in 900..1000 {
            assert!(notices.look(start + s(n), left, |_| true).is_empty());
        }
        assert_eq!(notices.due(left), None, "no timer");
        let back = Some(start + s(1000));
        assert_eq!(notices.look(start + s(1000), back, |_| true), [1]);
        // Nor of somebody who never used it.
        notices.came(2, false, start);
        assert!(notices.look(start + s(9), None, |_| true).is_empty());
    }

    #[test]
    fn a_newer_notice_of_a_session_takes_the_place_of_its_last() {
        let (start, mut notices) = (Instant::now(), Notices::default());
        notices.came(1, true, start);
        notices.went_to(1, start + s(1));
        notices.came(1, false, start + s(70));
        let one = notices.get(1).unwrap();
        assert!(!one.failed && one.gone_to.is_none() && one.since == start + s(70));
        assert_eq!(notices.iter().count(), 1);
        notices.forget(1);
        assert!(notices.is_empty());
    }
}
