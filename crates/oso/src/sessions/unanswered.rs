//! What waits for the person and is not answered, and when they are told of it (ADR 0121, ADR 0315, as
//! amended): asked of what waits now and of whether they can see it, not of the moment it began.
//!
//! Must not depend on: `app`, `dispatch` or `config`; this is pure, driven by the instants its
//! caller gives, so its tests need no clock.
//!
//! - A wait is told once it was out of sight for [`DELAY`], and once only while that lasts.
//! - Coming into sight, or the person leaving oso or coming back to it, begins that anew. So one they saw and
//!   left unanswered is told, and so is one that came while they were away.
//! - Those due within [`MERGE`] of what was last told are told together, with the others out of sight.
//! - What says itself as it comes, as an agent's question does, is not told again until that is over.
//! - Nothing is due while nothing is to be told, so no timer runs.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How long a wait must be out of sight before it is told.
pub const DELAY: Duration = Duration::from_secs(1);

/// The least time between two tellings.
pub const MERGE: Duration = Duration::from_secs(2);

/// Where the person is, as to one wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sight {
    /// They can see it: it says itself that it waits.
    Seen,
    /// They are at oso, and it is not in view.
    Elsewhere,
    /// They are not at oso.
    Away,
}

/// One thing that waits, as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wait<K> {
    pub key: K,
    pub sight: Sight,
    /// It said itself as it came, to a person at oso.
    pub said: bool,
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    sight: Sight,
    /// Since when `sight` is so.
    since: Instant,
    told: bool,
}

/// The waits, each by what names it.
#[derive(Debug)]
pub struct Unanswered<K> {
    waits: BTreeMap<K, Entry>,
    told: Option<Instant>,
}

impl<K> Default for Unanswered<K> {
    fn default() -> Self {
        Self {
            waits: BTreeMap::new(),
            told: None,
        }
    }
}

impl<K: Ord + Copy> Unanswered<K> {
    /// At `now`, `waits` is all that waits. What is not in it was answered, or went.
    pub fn note(&mut self, waits: &[Wait<K>], now: Instant) {
        (self.waits).retain(|key, _| waits.iter().any(|wait| wait.key == *key));
        for &Wait { key, sight, said } in waits {
            let entry = |told| Entry {
                sight,
                since: now,
                told,
            };
            let kept =
                (self.waits.entry(key)).or_insert_with(|| entry(said && sight == Sight::Elsewhere));
            if kept.sight != sight {
                *kept = entry(false);
            }
        }
    }

    /// Whether nothing waits, as last noted.
    pub fn is_empty(&self) -> bool {
        self.waits.is_empty()
    }

    /// Something else was told at `now`: what is due here comes [`MERGE`] after it.
    pub fn hold(&mut self, now: Instant) {
        self.told = Some(now);
    }

    /// When something is to be told next.
    pub fn due(&self) -> Option<Instant> {
        let first = (self.waits.values())
            .filter(|entry| entry.sight != Sight::Seen && !entry.told)
            .map(|entry| entry.since + DELAY)
            .min()?;
        Some(self.told.map_or(first, |told| first.max(told + MERGE)))
    }

    /// What to tell at `now`: all that is out of sight, if one of it is due; else nothing.
    pub fn tick(&mut self, now: Instant) -> Vec<K> {
        if self.due().is_none_or(|due| now < due) {
            return Vec::new();
        }
        self.told = Some(now);
        (self.waits.iter_mut())
            .filter(|(_, entry)| entry.sight != Sight::Seen)
            .map(|(key, entry)| {
                entry.told = true;
                *key
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Sight::{Away, Elsewhere, Seen};
    use super::{Sight, Unanswered, Wait};

    fn at() -> impl Fn(u64) -> Instant {
        let start = Instant::now();
        move |ms| start + Duration::from_millis(ms)
    }

    fn one(key: u8, sight: Sight) -> Wait<u8> {
        let said = false;
        Wait { key, sight, said }
    }

    #[test]
    fn a_wait_out_of_sight_is_told_once_after_its_delay() {
        let (at, mut waits) = (at(), Unanswered::default());
        waits.note(&[one(1, Elsewhere)], at(0));
        assert_eq!(waits.due(), Some(at(1000)));
        assert!(waits.tick(at(999)).is_empty());
        assert_eq!(waits.tick(at(1000)), [1]);
        waits.note(&[one(1, Elsewhere)], at(5000));
        assert_eq!(waits.due(), None, "nothing more, and no timer");
    }

    #[test]
    fn one_seen_and_left_unanswered_is_told() {
        let (at, mut waits) = (at(), Unanswered::default());
        waits.note(&[one(1, Seen)], at(0));
        assert_eq!(waits.due(), None);
        waits.note(&[one(1, Elsewhere)], at(9000));
        assert_eq!(waits.tick(at(10_000)), [1]);
        // Seen again and left again, again.
        waits.note(&[one(1, Seen)], at(20_000));
        waits.note(&[one(1, Elsewhere)], at(21_000));
        assert_eq!(waits.tick(at(22_000)), [1]);
    }

    #[test]
    fn one_told_in_oso_is_told_as_the_person_leaves_and_comes_back() {
        let (at, mut waits) = (at(), Unanswered::default());
        waits.note(&[one(1, Elsewhere)], at(0));
        assert_eq!(waits.tick(at(1000)), [1]);
        waits.note(&[one(1, Away)], at(5000));
        assert_eq!(waits.tick(at(6000)), [1]);
        waits.note(&[one(1, Elsewhere)], at(60_000));
        assert_eq!(waits.tick(at(61_000)), [1]);
    }

    #[test]
    fn one_answered_or_seen_within_the_delay_is_not_told() {
        let (at, mut waits) = (at(), Unanswered::default());
        waits.note(&[one(1, Elsewhere), one(2, Elsewhere)], at(0));
        waits.note(&[one(2, Seen)], at(500));
        assert_eq!(waits.due(), None);
        assert!(waits.tick(at(1000)).is_empty());
    }

    #[test]
    fn those_out_of_sight_are_told_together_two_seconds_apart() {
        let (at, mut waits) = (at(), Unanswered::default());
        waits.note(&[one(1, Elsewhere)], at(0));
        assert_eq!(waits.tick(at(1000)), [1]);
        waits.note(
            &[one(1, Elsewhere), one(2, Elsewhere), one(3, Seen)],
            at(1200),
        );
        assert_eq!(waits.due(), Some(at(3000)), "not at 2200");
        assert!(waits.tick(at(2200)).is_empty());
        assert_eq!(waits.tick(at(3000)), [1, 2]);
        assert_eq!(waits.due(), None);
    }

    #[test]
    fn one_that_says_itself_is_told_once_that_is_over() {
        let (at, mut waits) = (at(), Unanswered::default());
        let asks = |sight| Wait {
            key: 1,
            sight,
            said: true,
        };
        waits.note(&[asks(Elsewhere)], at(0));
        assert_eq!(waits.due(), None, "it said itself");
        waits.note(&[asks(Away)], at(3000));
        assert_eq!(waits.tick(at(4000)), [1]);
        // To a person who is away it says nothing.
        let mut waits = Unanswered::default();
        waits.note(&[asks(Away)], at(0));
        assert_eq!(waits.tick(at(1000)), [1]);
    }

    #[test]
    fn it_comes_two_seconds_after_something_else_told() {
        let (at, mut waits) = (at(), Unanswered::default());
        waits.note(&[one(1, Elsewhere)], at(0));
        waits.hold(at(900));
        assert!(waits.tick(at(1000)).is_empty());
        assert_eq!(waits.due(), Some(at(2900)));
        assert_eq!(waits.tick(at(2900)), [1]);
    }
}
