//! When the sound for what waits plays (ADR 0358): one clock for all that waits.
//!
//! Must not depend on: `app`, `dispatch` or `config`; this is pure, driven by the instants its
//! caller gives, so its tests need no clock and play nothing.
//!
//! - What newly waits sounds [`DELAY`] after it began, but never sooner than [`GAP`] after the last sound
//!   (the author, 2026-12-28). Those that begin meanwhile share that sound.
//! - An agent's own question brings a sound forward only if none did so in the last [`BEAT`] (the
//!   author, 2026-12-28): an agent can ask, take it back and ask again.
//! - What waits on sounds every `repeat` from the last sound, whatever that one was for, seen or not
//!   (the author, 2026-12-25).
//! - Held back, what was due is looked at again a beat later, and never plays at once as what held it
//!   ends. What is due only after that look waits for [`GAP`] from it alone.
//! - With nothing waiting, or no sound chosen, nothing is due, so no timer runs.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::tone::Chosen;

/// How long something must wait before the first sound.
pub const DELAY: Duration = Duration::from_secs(1);

/// The least time between two sounds, and between two looks at whether one may play.
pub const GAP: Duration = Duration::from_secs(10);

/// The least `repeat`, the time between two looks at what is held back, and between two sounds that
/// agents' own questions bring forward.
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

/// One thing that waits.
#[derive(Clone, Copy, Debug)]
struct Waiting {
    /// It is an agent's own question.
    agents: bool,
    /// Since when it waits, while no sound came since.
    new: Option<Instant>,
}

/// The clock over what waits, each by what names it.
#[derive(Debug)]
pub struct Ringing<K> {
    waits: BTreeMap<K, Waiting>,
    /// The last sound, also of a wait that is over.
    last: Option<Instant>,
    /// The last sound that nothing but an agent's own question brought forward.
    asked: Option<Instant>,
    /// The last look that was held back, also of a wait that is over.
    held: Option<Instant>,
    /// How many sounds since the newest wait began.
    played: u32,
    /// No sound until then.
    quiet: Option<Instant>,
}

impl<K> Default for Ringing<K> {
    fn default() -> Self {
        Self {
            waits: BTreeMap::new(),
            last: None,
            asked: None,
            held: None,
            played: 0,
            quiet: None,
        }
    }
}

impl<K: Ord + Copy> Ringing<K> {
    /// At `now`, `waits` is all that waits, and whether each is an agent's own question. What is not
    /// in it was answered, or went.
    pub fn note(&mut self, waits: &BTreeMap<K, bool>, now: Instant) {
        self.waits.retain(|key, _| waits.contains_key(key));
        for (&key, &agents) in waits {
            self.waits.entry(key).or_insert_with(|| {
                self.played = 0;
                let new = Some(now);
                Waiting { agents, new }
            });
        }
    }

    /// Whether nothing waits, as last noted.
    pub fn is_empty(&self) -> bool {
        self.waits.is_empty()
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
        self.due_for(rules, true)
    }

    /// [`Self::due`], with or without what new questions of `agents` bring forward.
    fn due_for(&self, rules: Rules, agents: bool) -> Option<Instant> {
        if !rules.on() || rules.most.is_some_and(|most| self.played >= most) {
            return None;
        }
        let after = |at: Option<Instant>, time| at.map(|at: Instant| at + time);
        let new = (self.waits.values())
            .filter(|wait| agents || !wait.agents)
            .filter_map(|wait| {
                let asked = self.asked.filter(|_| wait.agents);
                let soonest = [after(self.last, GAP), after(asked, BEAT)];
                soonest
                    .into_iter()
                    .flatten()
                    .chain([wait.new? + DELAY])
                    .max()
            });
        let again = (self.waits.values().any(|wait| wait.new.is_none()))
            .then(|| after(self.last, rules.repeat?.max(BEAT)))
            .flatten();
        new.chain(again).map(|due| self.after_held(due)).min()
    }

    /// When what is `due` is looked at, after the last look that was held back.
    fn after_held(&self, due: Instant) -> Instant {
        match self.held {
            Some(held) if due <= held => held + BEAT,
            Some(held) => due.max(held + GAP),
            None => due,
        }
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

    /// A look at `now` came to no sound: nobody was there to hear it, or nothing waited any more.
    pub fn hold(&mut self, now: Instant) {
        self.held = Some(now);
    }

    /// It played at `now`, under `rules`: for all that waits.
    pub fn played(&mut self, rules: Rules, now: Instant) {
        if self.due_for(rules, false).is_none_or(|due| now < due) {
            self.asked = Some(now);
        }
        for wait in self.waits.values_mut() {
            wait.new = None;
        }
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
    use std::collections::BTreeMap;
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

    /// Sessions of these keys, or an agent's own questions if `agents`.
    fn waits(keys: impl IntoIterator<Item = u64>, agents: bool) -> BTreeMap<u64, bool> {
        keys.into_iter().map(|key| (key, agents)).collect()
    }

    /// The seconds to `until` at which it plays, looked at each second, with what waits at each and
    /// whether it is `held` then.
    fn sounds(
        rules: Rules,
        until: u64,
        waits: impl Fn(u64) -> BTreeMap<u64, bool>,
        held: impl Fn(u64) -> bool,
    ) -> Vec<u64> {
        let (start, mut ringing) = (Instant::now(), Ringing::default());
        (0..=until)
            .filter(|&n| {
                let now = start + s(n);
                ringing.note(&waits(n), now);
                let plays = ringing.may_play(rules, held(n), now);
                if plays {
                    ringing.played(rules, now);
                }
                plays
            })
            .collect()
    }

    /// [`sounds`] for one session that waits from 0 on.
    fn plays(rules: Rules, until: u64, held: impl Fn(u64) -> bool) -> Vec<u64> {
        sounds(rules, until, |_| waits([0], false), held)
    }

    fn every(repeat: u64) -> Rules {
        let repeat = Some(s(repeat));
        Rules { repeat, ..on() }
    }

    #[test]
    fn it_plays_a_second_after_and_every_thirty_until_answered() {
        assert_eq!(plays(on(), 95, |_| false), [1, 31, 61, 91]);
        let until_40 = |n| waits((n < 40).then_some(0), false);
        assert_eq!(sounds(on(), 95, until_40, |_| false), [1, 31]);
        let (now, mut ringing) = (Instant::now(), Ringing::default());
        ringing.note(&waits([0], false), now);
        ringing.note(&waits([], false), now);
        assert_eq!(ringing.due(on()), None, "answered, and no timer");
    }

    /// One answered after 47 s and the next begun 56 s later, with a sound for another's wait between.
    #[test]
    fn a_new_wait_sounds_a_second_after_it_began_whatever_the_repeat() {
        let waiting = |n| match n {
            0..47 => waits([0], false),
            56..66 => waits([1], false),
            103..116 => waits([2], false),
            _ => waits([], false),
        };
        assert_eq!(sounds(every(60), 200, waiting, |_| false), [1, 57, 104]);
        // Also beside one that waits on, whose repeats then count from that sound.
        let beside = |n| waits((n >= 20).then_some(1).into_iter().chain([0]), false);
        assert_eq!(sounds(every(60), 150, beside, |_| false), [1, 21, 81, 141]);
    }

    #[test]
    fn new_waits_sound_ten_seconds_apart_at_least_and_share_a_sound() {
        let one_a_second = |n| waits(0..=n, false);
        assert_eq!(
            sounds(on(), 60, one_a_second, |_| false),
            [1, 11, 21, 31, 41, 51]
        );
        let two_at_3 = |n| waits(if n < 3 { 0..1 } else { 0..3 }, false);
        assert_eq!(sounds(on(), 60, two_at_3, |_| false), [1, 11, 41]);
    }

    #[test]
    fn a_new_wait_answered_before_its_sound_brings_none_forward() {
        let brief = |n| {
            waits(
                [0].into_iter().chain((3..9).contains(&n).then_some(1)),
                false,
            )
        };
        assert_eq!(sounds(on(), 60, brief, |_| false), [1, 31]);
    }

    /// An agent asks, takes it back and asks again, each second and with no end.
    #[test]
    fn agents_own_questions_bring_a_sound_forward_every_thirty_seconds_at_most() {
        let ask = |n: u64| waits([n / 2], true);
        assert_eq!(sounds(on(), 95, ask, |_| false), [1, 31, 61, 91]);
        assert_eq!(sounds(every(60), 95, ask, |_| false), [1, 31, 61, 91]);
        // A session's sound still comes between two of theirs, and holds back none but by its gap.
        let session_at_12 = |n: u64| {
            let mut waiting = ask(n);
            waiting.extend((n >= 12).then_some((1000, false)));
            waiting
        };
        assert_eq!(
            sounds(every(60), 65, session_at_12, |_| false),
            [1, 13, 31, 61]
        );
    }

    #[test]
    fn held_back_it_looks_again_a_beat_later() {
        assert_eq!(plays(on(), 100, |n| n < 40), [61, 91]);
    }

    #[test]
    fn one_that_begins_after_a_held_look_waits_for_no_beat() {
        let at_42 = |n| waits((n >= 42).then_some(1).into_iter().chain([0]), false);
        assert_eq!(sounds(on(), 80, at_42, |n| n < 40), [43, 73]);
    }

    /// The system is asked at each look, so looks are ten seconds apart also while nobody is there.
    #[test]
    fn looks_are_ten_seconds_apart_at_least() {
        for agents in [false, true] {
            let looks = std::cell::RefCell::new(Vec::new());
            let (start, mut ringing) = (Instant::now(), Ringing::default());
            for n in 0..60 {
                let now = start + s(n);
                // Every other second nothing waits.
                ringing.note(&waits((n % 3 != 0).then_some(n / 3), agents), now);
                if ringing.may_play(on(), false, now) {
                    looks.borrow_mut().push(n);
                    ringing.hold(now);
                }
            }
            let looks = looks.into_inner();
            assert!(looks.len() > 3, "{looks:?}");
            assert!(
                looks.windows(2).all(|two| two[1] - two[0] >= 10),
                "{looks:?}"
            );
        }
    }

    #[test]
    fn quiet_holds_it_also_for_a_new_wait_and_again_ends_it() {
        let (start, mut ringing) = (Instant::now(), Ringing::default());
        assert!(ringing.toggle_quiet(s(3600), start).is_some());
        ringing.note(&waits([0], false), start);
        assert!(!ringing.may_play(on(), false, start + s(1)));
        ringing.note(&waits([0, 1], false), start + s(20));
        assert!(!ringing.may_play(on(), false, start + s(31)));
        assert_eq!(ringing.toggle_quiet(s(3600), start + s(32)), None);
        assert!(!ringing.may_play(on(), false, start + s(60)), "not at once");
        assert!(ringing.may_play(on(), false, start + s(61)));
    }

    #[test]
    fn the_settings_limit_it() {
        let play = |rules| plays(rules, 200, |_| false);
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
        assert_eq!(play(every(60)), [1, 61, 121, 181]);
        assert_eq!(play(every(1)).len(), 7, "30 s at least");
        // Each limit begins anew with a new wait.
        let at_50 = |n| waits(if n < 50 { 0..1 } else { 0..2 }, false);
        let (once, twice) = (
            Rules {
                repeat: None,
                ..on()
            },
            Rules {
                most: Some(2),
                ..on()
            },
        );
        assert_eq!(sounds(once, 200, at_50, |_| false), [1, 51]);
        assert_eq!(sounds(twice, 200, at_50, |_| false), [1, 31, 51, 81]);
    }

    #[test]
    fn nobody_is_there_with_the_display_asleep_or_no_input_for_long() {
        assert!(somebody(false, Some(s(5))));
        assert!(somebody(false, None), "unknown is no reason for silence");
        assert!(!somebody(true, Some(s(5))));
        assert!(!somebody(false, Some(NOBODY)));
    }
}
