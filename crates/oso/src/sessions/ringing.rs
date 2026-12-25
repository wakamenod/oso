//! When the sound for what waits plays (ADR 0358): one clock for all that waits.
//!
//! Must not depend on: `app`, `dispatch` or `config`; this is pure, driven by the instants its
//! caller gives, so its tests need no clock and play nothing.
//!
//! - The first sound comes [`DELAY`] after something began to wait, the next every `repeat` from the
//!   last, while anything waits, seen or not (the author, 2026-12-25).
//! - A new wait brings no sound forward: however many wait, there are never more sounds than for one.
//! - Held back, it looks again a beat later, and never plays at once as what held it ends.
//! - With nothing waiting, or no sound chosen, nothing is due, so no timer runs.

use std::time::{Duration, Instant};

use super::tone::Chosen;

/// How long something must wait before the first sound.
pub const DELAY: Duration = Duration::from_secs(1);

/// The least time between two sounds, and between two looks while held back.
pub const BEAT: Duration = Duration::from_secs(30);

/// With no input on the computer for this long, nobody is there to hear it.
pub const NOBODY: Duration = Duration::from_mins(30);

/// What `[sessions.notify]` says of the sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// The sounds chosen, of which each time one plays; none of them is no sound.
    pub tones: Chosen,
    /// In thousandths of the computer's own volume.
    pub volume: u16,
    /// The time between two sounds, [`BEAT`] at least; `None` plays one for each new wait.
    pub repeat: Option<Duration>,
    /// How many sounds from the newest wait on; `None` is no limit.
    pub most: Option<u32>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            tones: Chosen::default(),
            volume: 200,
            repeat: Some(BEAT),
            most: None,
        }
    }
}

impl Rules {
    /// Whether any sound is chosen.
    pub fn on(self) -> bool {
        !self.tones.is_empty()
    }

    /// The volume from 0 to 1.
    pub fn loud(self) -> f32 {
        f32::from(self.volume) / 1000.0
    }
}

/// The clock.
#[derive(Debug, Default)]
pub struct Ringing {
    /// Since when something waits, and the newest of it began.
    waits: Option<(Instant, Instant)>,
    /// How many wait.
    count: usize,
    /// The last sound, also of a wait that is over.
    last: Option<Instant>,
    /// The last look that was held back.
    held: Option<Instant>,
    /// How many sounds since the newest wait began.
    played: u32,
    /// No sound until then.
    quiet: Option<Instant>,
}

impl Ringing {
    /// At `now`, `count` things wait, and one of them is `new` since the last call.
    pub fn note(&mut self, count: usize, new: bool, now: Instant) {
        self.count = count;
        if count == 0 {
            self.waits = None;
            self.held = None;
            return;
        }
        let first = self.waits.map_or(now, |(first, _)| first);
        if new || self.waits.is_none() {
            self.waits = Some((first, now));
            self.played = 0;
        }
    }

    /// No sound for `time` from `now`; or, while quiet already, sounds again.
    pub fn toggle_quiet(&mut self, time: Duration, now: Instant) -> Option<Instant> {
        self.quiet = match self.quiet_until(now) {
            Some(_) => None,
            None => Some(now + time),
        };
        self.quiet
    }

    /// Until when it is quiet, if it is at `now`.
    pub fn quiet_until(&self, now: Instant) -> Option<Instant> {
        self.quiet.filter(|until| now < *until)
    }

    /// When a sound is due, or a look at whether one may play.
    pub fn due(&self, rules: Rules) -> Option<Instant> {
        let (first, _) = self.waits.filter(|_| rules.on())?;
        if rules.most.is_some_and(|most| self.played >= most)
            || (rules.repeat.is_none() && self.played > 0)
        {
            return None;
        }
        let after = |at: Option<Instant>, time| at.map(|at: Instant| at + time);
        let due = [
            Some(first + DELAY),
            after(self.last, rules.repeat.unwrap_or(BEAT).max(BEAT)),
            after(self.held, BEAT),
        ];
        due.into_iter().flatten().max()
    }

    /// Whether a sound may play at `now` as far as oso knows itself: nothing holds it. Else the next
    /// look is a beat later.
    pub fn may_play(&mut self, rules: Rules, held: bool, now: Instant) -> bool {
        if self.due(rules).is_none_or(|due| now < due) {
            return false;
        }
        if held || self.quiet_until(now).is_some() {
            self.hold(now);
            return false;
        }
        true
    }

    /// Nobody was there to hear it at `now`.
    pub fn hold(&mut self, now: Instant) {
        self.held = Some(now);
    }

    /// It played at `now`.
    pub fn played(&mut self, now: Instant) {
        self.last = Some(now);
        self.held = None;
        self.played = self.played.saturating_add(1);
    }
}

/// Whether anybody may be there to hear it, by what the system says.
pub fn somebody(asleep: bool, since_input: Option<Duration>) -> bool {
    !asleep && since_input.is_none_or(|since| since < NOBODY)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Chosen, NOBODY, Ringing, Rules, somebody};

    fn on() -> Rules {
        Rules {
            tones: Chosen::all(),
            ..Rules::default()
        }
    }

    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    /// The seconds at which it plays in `until`, looked at each second, `held` as it says.
    fn plays(
        ringing: &mut Ringing,
        rules: Rules,
        until: u64,
        held: impl Fn(u64) -> bool,
    ) -> Vec<u64> {
        let start = Instant::now();
        ringing.note(1, true, start);
        (0..=until)
            .filter(|&n| {
                let now = start + s(n);
                let plays = ringing.may_play(rules, held(n), now);
                if plays {
                    ringing.played(now);
                }
                plays
            })
            .collect()
    }

    #[test]
    fn it_plays_a_second_after_and_every_thirty_until_answered() {
        let mut ringing = Ringing::default();
        assert_eq!(plays(&mut ringing, on(), 95, |_| false), [1, 31, 61, 91]);
        ringing.note(0, false, Instant::now());
        assert_eq!(ringing.due(on()), None, "answered, and no timer");
    }

    #[test]
    fn many_waits_make_no_more_sounds_than_one() {
        let (start, mut ringing) = (Instant::now(), Ringing::default());
        let mut played = Vec::new();
        for n in 0..=95 {
            let now = start + s(n);
            ringing.note(usize::try_from(n).unwrap() + 1, true, now);
            if ringing.may_play(on(), false, now) {
                ringing.played(now);
                played.push(n);
            }
        }
        assert_eq!(played, [1, 31, 61, 91]);
    }

    #[test]
    fn one_answered_and_another_begun_at_once_waits_for_the_beat() {
        let (start, mut ringing) = (Instant::now(), Ringing::default());
        ringing.note(1, true, start);
        ringing.played(start + s(1));
        ringing.note(0, false, start + s(2));
        ringing.note(1, true, start + s(3));
        assert_eq!(ringing.due(on()), Some(start + s(31)));
    }

    #[test]
    fn held_back_it_looks_again_a_beat_later() {
        let mut ringing = Ringing::default();
        assert_eq!(plays(&mut ringing, on(), 100, |n| n < 40), [61, 91]);
    }

    #[test]
    fn quiet_holds_it_also_for_a_new_wait_and_again_ends_it() {
        let (start, mut ringing) = (Instant::now(), Ringing::default());
        assert!(ringing.toggle_quiet(s(3600), start).is_some());
        ringing.note(1, true, start);
        assert!(!ringing.may_play(on(), false, start + s(1)));
        ringing.note(2, true, start + s(20));
        assert!(!ringing.may_play(on(), false, start + s(31)));
        assert_eq!(ringing.toggle_quiet(s(3600), start + s(32)), None);
        assert!(!ringing.may_play(on(), false, start + s(60)), "not at once");
        assert!(ringing.may_play(on(), false, start + s(61)));
    }

    #[test]
    fn the_settings_limit_it() {
        let play = |rules| plays(&mut Ringing::default(), rules, 200, |_| false);
        assert!(play(Rules::default()).is_empty(), "shipped off");
        assert_eq!(
            play(Rules {
                most: Some(2),
                ..on()
            }),
            [1, 31]
        );
        assert_eq!(
            play(Rules {
                repeat: None,
                ..on()
            }),
            [1]
        );
        let slow = Some(s(60));
        assert_eq!(
            play(Rules {
                repeat: slow,
                ..on()
            }),
            [1, 61, 121, 181]
        );
        let fast = Some(s(1));
        assert_eq!(
            play(Rules {
                repeat: fast,
                ..on()
            })
            .len(),
            7,
            "30 s at least"
        );
    }

    #[test]
    fn nobody_is_there_with_the_display_asleep_or_no_input_for_long() {
        assert!(somebody(false, Some(s(5))));
        assert!(somebody(false, None), "unknown is no reason for silence");
        assert!(!somebody(true, Some(s(5))));
        assert!(!somebody(false, Some(NOBODY)));
    }
}
