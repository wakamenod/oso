//! How often a session may ask for a device, and which may not ask any more (ADR 0382).
//!
//! Must not depend on: the app, a device or a question; it takes the time it is given.
//!
//! - Both are kept by session, never by connection: one that connects again, or was stopped and resumed, keeps
//!   them. They are in memory alone, so a restart of oso forgets them.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use crate::sessions::identity::SessionId;

/// The most questions of one session in an [`HOUR`].
pub(super) const QUESTIONS_AN_HOUR: usize = 5;
const HOUR: Duration = Duration::from_secs(60 * 60);

/// What a session that was refused is told, then and at each ask after.
pub(super) const REFUSED: &str = "The person refused you a device. That is their decision; they can lend you one with M-x device-lend";

#[derive(Default)]
pub(super) struct Limits {
    refused: HashSet<SessionId>,
    /// When each session's questions of the last hour were put.
    asked: HashMap<SessionId, VecDeque<Instant>>,
}

impl Limits {
    /// Whether `session` may have a question put at `now`, or what it is told.
    pub(super) fn admits(&mut self, session: &SessionId, now: Instant) -> Result<(), String> {
        if self.refused.contains(session) {
            return Err(REFUSED.into());
        }
        self.asked.retain(|_, asked| {
            while asked
                .front()
                .is_some_and(|at| now.saturating_duration_since(*at) >= HOUR)
            {
                asked.pop_front();
            }
            !asked.is_empty()
        });
        match self.asked.get(session) {
            Some(asked) if asked.len() >= QUESTIONS_AN_HOUR => {
                let left = HOUR.saturating_sub(now.saturating_duration_since(asked[0]));
                let minutes = left.as_secs().div_ceil(60).max(1);
                Err(format!(
                    "You asked the person for a device {QUESTIONS_AN_HOUR} times in an hour: wait {minutes} min before you ask again"
                ))
            }
            _ => Ok(()),
        }
    }

    /// A question of `session` was put at `now`.
    pub(super) fn asked(&mut self, session: &SessionId, now: Instant) {
        (self.asked.entry(session.clone()).or_default()).push_back(now);
    }

    /// The person said no to `session`.
    pub(super) fn refuse(&mut self, session: SessionId) {
        self.refused.insert(session);
    }

    /// The person lent `session` a device by hand: it may ask again.
    pub(super) fn let_ask(&mut self, session: &SessionId) {
        self.refused.remove(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(number: u8) -> SessionId {
        SessionId::from_random([number; 16])
    }

    #[test]
    fn a_session_has_five_questions_an_hour_and_another_its_own() {
        let mut limits = Limits::default();
        let (one, other) = (session(1), session(2));
        let start = Instant::now();
        let at = |minutes: u64| start + Duration::from_secs(60 * minutes);
        for minute in 0..5 {
            assert_eq!(limits.admits(&one, at(minute)), Ok(()));
            limits.asked(&one, at(minute));
        }
        let wait = limits.admits(&one, at(5)).unwrap_err();
        assert!(wait.contains("wait 55 min"), "{wait}");
        assert_eq!(limits.admits(&other, at(5)), Ok(()));
        // The first is an hour old: there is room for one more, and no second.
        assert_eq!(limits.admits(&one, at(60)), Ok(()));
        limits.asked(&one, at(60));
        assert!(limits.admits(&one, at(60)).is_err());
    }

    #[test]
    fn a_refusal_holds_until_the_person_lends_by_hand() {
        let mut limits = Limits::default();
        let (one, other) = (session(1), session(2));
        let start = Instant::now();
        limits.refuse(one.clone());
        for hours in [0, 1, 1000] {
            let now = start + HOUR * hours;
            assert_eq!(limits.admits(&one, now), Err(REFUSED.to_owned()));
            assert_eq!(limits.admits(&other, now), Ok(()));
        }
        limits.let_ask(&one);
        assert_eq!(limits.admits(&one, start), Ok(()));
    }
}
