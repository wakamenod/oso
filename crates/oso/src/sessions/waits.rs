//! Where `C-c C-j` goes: the order of what waits for the person, a session's own request or an
//! agent's question alike (ADR 0315, ADR 0121, as amended).
//!
//! Must not depend on: `app`, `dispatch` or `config`; this is pure, driven by the instants its
//! caller gives, so its tests need no clock.
//!
//! What the person has not gone to comes first, the longest waiting of it before the rest; then
//! what they went to and left unanswered, the one left longest ago first. So the key pressed again
//! and again goes through all of it.

use std::time::Instant;

/// One thing that waits: what it is, since when, and when the person last went to it, if they did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wait<T> {
    pub what: T,
    pub since: Instant,
    pub gone_to: Option<Instant>,
}

/// The one of `waits` to go to next. `None` with nothing waiting.
pub fn next<T: Copy>(waits: impl IntoIterator<Item = Wait<T>>) -> Option<T> {
    // `None` sorts before every instant gone to.
    (waits.into_iter())
        .min_by_key(|wait| (wait.gone_to, wait.since))
        .map(|wait| wait.what)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Wait, next};

    #[test]
    fn the_longest_waiting_not_gone_to_comes_first_then_the_one_left_longest_ago() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let mut waits = [("a", 1), ("b", 2), ("c", 3)].map(|(what, since)| Wait {
            what,
            since: at(since),
            gone_to: None,
        });
        let mut went = Vec::new();
        for step in 0..5 {
            let what = next(waits).expect("three wait");
            went.push(what);
            let wait = waits.iter_mut().find(|wait| wait.what == what).unwrap();
            wait.gone_to = Some(at(10 + step));
        }
        assert_eq!(went, ["a", "b", "c", "a", "b"], "each once, then again");
    }

    #[test]
    fn one_that_comes_later_goes_before_those_gone_to() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let left = Wait {
            what: 1,
            since: at(0),
            gone_to: Some(at(5)),
        };
        let new = Wait {
            what: 2,
            since: at(9),
            gone_to: None,
        };
        assert_eq!(next([left, new]), Some(2));
        assert_eq!(next([left]), Some(1), "alone, it is gone to again");
        assert_eq!(next::<u8>([]), None);
    }
}
