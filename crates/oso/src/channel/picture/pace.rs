//! How often an agent is served: one at a time, and at most two that start in a second. Pictures of
//! oso's window (ADR 0259), and looks at and acts on a device lent to it (ADR 0357).
//!
//! Must not depend on: what is served, or for whom.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How many pictures may start in [`PACE`].
const PICTURES_A_PACE: usize = 2;
const PACE: Duration = Duration::from_secs(1);
/// Why one is refused while another is being taken.
const BUSY: &str = "wait: the last picture has not finished";
/// Why one is refused past [`PICTURES_A_PACE`] in [`PACE`].
const TOO_OFTEN: &str = "wait: at most 2 pictures a second; try again in a moment";

/// Why something may not start yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slow {
    /// The one before goes on.
    Busy,
    TooOften,
}

/// How many pictures start: one at a time, and at most [`PICTURES_A_PACE`] in [`PACE`].
#[derive(Debug, Default)]
pub struct Pace {
    taking: bool,
    started: VecDeque<Instant>,
}

impl Pace {
    /// Notes that a picture starts `now`, if one may.
    ///
    /// # Errors
    ///
    /// Why one may not: one is being taken, or two started within the last second.
    pub fn start(&mut self, now: Instant) -> Result<(), &'static str> {
        self.begin(now).map_err(|slow| match slow {
            Slow::Busy => BUSY,
            Slow::TooOften => TOO_OFTEN,
        })
    }

    /// [`Self::start`] for something else with the same pace, which says itself why it may not.
    pub fn begin(&mut self, now: Instant) -> Result<(), Slow> {
        if self.taking {
            return Err(Slow::Busy);
        }
        while (self.started.front()).is_some_and(|&at| now.duration_since(at) >= PACE) {
            self.started.pop_front();
        }
        if self.started.len() >= PICTURES_A_PACE {
            return Err(Slow::TooOften);
        }
        self.started.push_back(now);
        self.taking = true;
        Ok(())
    }

    /// The picture being taken ended, however.
    pub fn ended(&mut self) {
        self.taking = false;
    }
}
