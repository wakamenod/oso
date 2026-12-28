//! What a restart carries of an orchestrator's wakes (ADR 0302, section 8): the ends that wait,
//! and the instants of the last hour's wakes as how long ago each went, so that the new
//! instance keeps both rates.
//!
//! Must not depend on: threads, the UI or the app.
//!
//! What comes back is held to what [`Wakes`] keeps itself: at most [`MAX_WORKERS`] workers,
//! each once, and the wakes of the last hour, at most [`IN_AN_HOUR`].

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::{Ending, Entry, HOUR, IN_AN_HOUR, MAX_WORKERS, Wakes};

/// One worker's waiting end, as a restart carries it.
#[derive(Debug, Clone, PartialEq)]
pub struct Waiting {
    pub ending: Ending,
    /// How many of its ends joined since the last wake.
    pub ends: u32,
    pub wakes: bool,
    /// Its rule is `all`, and some worker with that rule still worked.
    pub barrier: bool,
    /// Its worker went on with a message that had waited.
    pub goes_on: bool,
}

/// An orchestrator's wakes, as a restart carries them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Carried {
    pub waiting: Vec<Waiting>,
    /// Ends of workers past [`MAX_WORKERS`], and whether one of them wakes.
    pub more: usize,
    pub more_wakes: bool,
    /// How long ago each wake of the last hour went.
    pub sent_ago: Vec<Duration>,
}

impl Carried {
    /// Whether it carries nothing: no end waits, and no wake went in the last hour.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty() && self.more == 0 && self.sent_ago.is_empty()
    }
}

impl Wakes {
    /// What a restart carries of these wakes at `now`.
    pub fn carried(&self, now: Instant) -> Carried {
        Carried {
            waiting: (self.waiting.iter())
                .map(|entry| Waiting {
                    ending: entry.ending.clone(),
                    ends: entry.ends,
                    wakes: entry.wakes,
                    barrier: entry.barrier,
                    goes_on: entry.goes_on,
                })
                .collect(),
            more: self.more,
            more_wakes: self.more_wakes,
            sent_ago: (self.sent.iter())
                .map(|at| now.saturating_duration_since(*at))
                .filter(|ago| *ago < HOUR)
                .collect(),
        }
    }

    /// The wakes a restart carried, as of `now`.
    pub fn from_carried(carried: Carried, now: Instant) -> Self {
        let mut waiting: Vec<Entry> = Vec::new();
        for kept in carried.waiting {
            if waiting.len() == MAX_WORKERS {
                break;
            }
            if waiting
                .iter()
                .any(|e| e.ending.worker == kept.ending.worker)
            {
                continue;
            }
            waiting.push(Entry {
                ending: kept.ending,
                ends: kept.ends.max(1),
                wakes: kept.wakes,
                barrier: kept.barrier && !kept.wakes,
                goes_on: kept.goes_on && !kept.wakes,
            });
        }
        let mut sent: Vec<Instant> = (carried.sent_ago.into_iter())
            .filter(|ago| *ago < HOUR)
            .filter_map(|ago| now.checked_sub(ago))
            .collect();
        sent.sort();
        let newest = sent.len().saturating_sub(IN_AN_HOUR);
        Self {
            waiting,
            more: carried.more,
            more_wakes: carried.more_wakes && carried.more > 0,
            lost: Vec::new(),
            sent: sent.into_iter().skip(newest).collect::<VecDeque<_>>(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::{Ending, HOUR, IN_AN_HOUR, MAX_WORKERS, Next, Rule, State, Wakes, Why};
    use super::{Carried, Waiting};
    use crate::sessions::identity::SessionId;

    fn ending(n: u8, name: &str) -> Ending {
        Ending {
            worker: SessionId::from_random([n; 16]),
            name: name.to_owned(),
            state: State::TurnEnded,
            took: Some(Duration::from_secs(42)),
            cost_usd: Some(0.31),
            reported: Some(false),
            report: None,
        }
    }

    /// What waits, and the last wake's instant, come back as they were: the same note, and the
    /// minute's rate still holds the next one.
    #[test]
    fn the_waiting_ends_and_the_rates_come_back() {
        let now = Instant::now();
        let mut wakes = Wakes::default();
        wakes.ended(ending(1, "fix-login"), Rule::End, false);
        wakes.take(now).expect("due");
        wakes.ended(ending(2, "docs-pass"), Rule::End, false);
        wakes.ended(ending(3, "tidy"), Rule::Quiet, false);
        let later = now + Duration::from_secs(10);
        let carried = wakes.carried(later);
        assert_eq!(carried.waiting.len(), 2);
        assert_eq!(carried.sent_ago, vec![Duration::from_secs(10)]);
        let mut back = Wakes::from_carried(carried, later);
        assert_eq!(back.summary(), wakes.summary());
        assert!(matches!(
            back.next(Default::default(), later),
            Next::Wait(Why::Minute(_))
        ));
        let note = back.take(later).expect("due").text();
        assert_eq!(note, wakes.take(later).expect("due").text());
    }

    /// A carried state is held to what the wakes keep: each worker once, at most
    /// `MAX_WORKERS`, and only the last hour's wakes, at most `IN_AN_HOUR`.
    #[test]
    fn what_comes_back_is_bounded() {
        // Past the clock's start by more than the oldest `ago`: an `Instant` cannot go before
        // it, and Windows starts it at boot, so a runner up for less than an hour would drop
        // the older wakes.
        let now = Instant::now() + HOUR * 3;
        let one = |n: u8| Waiting {
            ending: ending(n, "w"),
            ends: 0,
            wakes: true,
            barrier: true,
            goes_on: true,
        };
        let mut waiting: Vec<Waiting> = (0..=u8::try_from(MAX_WORKERS).unwrap()).map(one).collect();
        waiting.push(one(0));
        let carried = Carried {
            waiting,
            more: 0,
            more_wakes: true,
            sent_ago: (0..40)
                .map(|n| Duration::from_secs(60 * n))
                .chain([HOUR, HOUR * 2])
                .collect(),
        };
        let back = Wakes::from_carried(carried, now);
        assert_eq!(back.waiting.len(), MAX_WORKERS);
        assert!(
            back.waiting
                .iter()
                .all(|e| e.ends == 1 && !e.barrier && !e.goes_on)
        );
        assert!(!back.more_wakes, "no more ends, none wakes");
        assert_eq!(back.sent.len(), IN_AN_HOUR);
        assert!(back.sent.iter().all(|at| now.duration_since(*at) < HOUR));
        assert!(back.sent.iter().is_sorted());
    }
}
