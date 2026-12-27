//! Frames paced by the display (ADR 0258): a frame is drawn at once when none was presented
//! since the display's last refresh, and otherwise at the next refresh, so that at most one
//! frame waits to be shown and acquiring a drawable does not wait. A key's frame does not wait
//! behind a frame that was not a key's: it is drawn at once and takes the next refresh's turn,
//! so frames still come at most one a refresh; on the frame clock, which has no refresh to
//! borrow, the interval starts again from it. If such a frame waited for its drawable, none
//! was free and drawing early cannot show sooner: keys wait at the gate for a second. A frame
//! whose drawable kept it waiting shows frames queued past their refresh: the gate waits one
//! refresh more, which drains one (ADR 0262). A frame that only moves a float on comes a
//! refresh after the gate opens, so that a key finds a drawable free; it is asked for apart,
//! and slows no other frame.
//!
//! Must not depend on: an OS binding or a clock of its own. The window layers tell it when a
//! frame was presented, when the display refreshed and when a key asked for a frame, and give
//! it the time.

use std::time::{Duration, Instant};

/// A refresh interval when the display does not say: 60 Hz.
pub const DEFAULT_REFRESH: Duration = Duration::from_nanos(16_666_667);

/// The shortest and longest refresh intervals taken from a display: 500 Hz and 20 Hz. A
/// display that says something outside them is taken at the nearer one.
const REFRESH_RANGE: (Duration, Duration) = (Duration::from_millis(2), Duration::from_millis(50));

/// How long keys wait at the gate after a key's frame drawn early waited for its drawable.
const EARLY_BACK_OFF: Duration = Duration::from_secs(1);

/// How the window layer learns of the display's refreshes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refreshes {
    /// The display says, as a display link does: the gate opens at each refresh, and after two
    /// intervals with none, in case one never comes.
    Signalled,
    /// Nothing says: a refresh is taken as due one interval after the last present.
    Clocked,
}

/// Whether a frame may be drawn now (ADR 0258). Pure state: the layer that owns it says when a
/// frame was presented, when the display refreshed and when a key asked for a frame.
#[derive(Clone, Copy, Debug)]
pub struct FrameGate {
    refreshes: Refreshes,
    interval: Duration,
    /// When the frame that shut the gate was presented, if it is shut.
    presented: Option<Instant>,
    /// How many refreshes the gate waits for: one, one more after a key's frame drawn early
    /// on a display that signals, and one more again after a frame that waited for its
    /// drawable.
    turns: u32,
    /// Whether the frame that shut the gate showed a key.
    by_key: bool,
    /// Whether the frame asked for shows a key.
    key_owed: bool,
    /// Until when keys wait at the gate, after a key's frame drawn early waited.
    early_off_until: Option<Instant>,
    /// When a motion asked for its next frame, and how many refreshes that waits for.
    motion: Option<(Instant, u32)>,
}

impl FrameGate {
    /// An open gate, for a display that refreshes every `interval`.
    pub fn new(refreshes: Refreshes, interval: Duration) -> Self {
        Self {
            refreshes,
            interval: clamp_refresh(interval),
            presented: None,
            turns: 0,
            by_key: false,
            key_owed: false,
            early_off_until: None,
            motion: None,
        }
    }

    /// The display refreshes every `interval` now, as on another display.
    pub fn set_interval(&mut self, interval: Duration) {
        self.interval = clamp_refresh(interval);
    }

    /// A key, typed text or the input method asked for a frame: it is drawn at once unless the
    /// frame that shut the gate showed a key too, or a key's frame drawn early lately waited.
    pub fn key(&mut self) {
        self.key_owed = true;
    }

    /// A frame was presented at `now`, after its acquire `waited` for a drawable: the next one
    /// waits for a refresh. A key's frame drawn while the gate was shut takes the next
    /// refresh's turn, so the next waits for two; if it waited, keys wait at the gate for a
    /// while. A wait of a quarter of a refresh or more shows a frame queued past its refresh:
    /// one refresh more drains it (ADR 0262).
    pub fn presented(&mut self, now: Instant, waited: Duration) {
        let shut = self.opens_at().is_some_and(|at| now < at);
        let waited_long = waited >= self.interval / 4;
        if shut && self.key_skips(now) {
            match self.refreshes {
                // The refresh it took is the next one, so the next frame waits for two.
                Refreshes::Signalled => self.turns = 2,
                // The clock has no refresh to borrow: its interval starts again from here.
                Refreshes::Clocked => {
                    self.presented = Some(now);
                    self.turns = 1;
                }
            }
            if waited_long {
                self.early_off_until = Some(now + EARLY_BACK_OFF);
            }
        } else {
            // Through an open gate, or past it, as a live resize draws.
            self.presented = Some(now);
            self.turns = 1;
        }
        if waited_long {
            self.turns += 1;
        }
        self.by_key = std::mem::take(&mut self.key_owed);
        // It showed the motion too, which asks again if it goes on.
        self.motion = None;
    }

    /// The frame presented at `now` leaves a float moving: its next frame is due one refresh
    /// after the gate opens, so at every second refresh (ADR 0258, "A motion's frames, as
    /// amended"). Any other frame may be drawn as before, and shows the motion as well.
    ///
    /// It counts from the last frame presented, also if asked for later, as a device's picture
    /// asks when it comes: a display that signals counted its refreshes since, and the frame
    /// clock starts at that frame.
    pub fn motion(&mut self, now: Instant) {
        let from = match self.refreshes {
            Refreshes::Signalled => None,
            Refreshes::Clocked => self.presented,
        };
        self.motion = Some((from.unwrap_or(now), self.turns + 1));
    }

    /// Whether a motion's next frame is due at `now`. Said once: from then on it is owed as any
    /// other frame, so nothing spins if it is not presented, as in a hidden window.
    pub fn motion_due(&mut self, now: Instant) -> bool {
        let due = self.motion.is_some_and(|(_, turns)| turns == 0)
            || self.motion_at().is_some_and(|at| now >= at);
        if due {
            self.motion = None;
        }
        due
    }

    /// When a motion's next frame is due with no refresh said, if one is asked for.
    pub fn motion_at(&self) -> Option<Instant> {
        let (asked, turns) = self.motion?;
        Some(asked + self.interval * self.waits(turns))
    }

    /// The display refreshed: the gate opens once it has waited for its turns.
    pub fn refreshed(&mut self) {
        self.turns = self.turns.saturating_sub(1);
        if let Some((_, turns)) = &mut self.motion {
            *turns = turns.saturating_sub(1);
        }
        if self.turns == 0 {
            self.presented = None;
        }
    }

    /// The surface was configured again, which waits for the queue: the next frame may be drawn
    /// at once.
    pub fn configured(&mut self) {
        self.presented = None;
        self.turns = 0;
    }

    /// Whether a frame may be drawn at `now`.
    pub fn may_draw(&self, now: Instant) -> bool {
        self.opens_at().is_none_or(|at| now >= at) || self.key_skips(now)
    }

    /// Whether a key's frame owed may go past a shut gate at `now`.
    fn key_skips(&self, now: Instant) -> bool {
        self.key_owed && !self.by_key && self.early_off_until.is_none_or(|until| now >= until)
    }

    /// When the gate opens with no refresh said, if it is shut: the frame clock's next
    /// refresh, or the safety wake of a display that said none.
    pub fn opens_at(&self) -> Option<Instant> {
        self.presented
            .map(|at| at + self.interval * self.waits(self.turns))
    }

    /// How many intervals to wait for `turns` refreshes: one more where the display says them.
    fn waits(&self, turns: u32) -> u32 {
        match self.refreshes {
            Refreshes::Signalled => turns + 1,
            Refreshes::Clocked => turns,
        }
    }
}

/// `interval`, within what a display can be.
fn clamp_refresh(interval: Duration) -> Duration {
    interval.clamp(REFRESH_RANGE.0, REFRESH_RANGE.1)
}

/// The refresh interval of a display that refreshes `hertz` times a second; the default for
/// none, or for a rate of 0.
pub fn refresh_interval(hertz: f64) -> Duration {
    if hertz.is_finite() && hertz > 0.0 {
        clamp_refresh(Duration::from_secs_f64(1.0 / hertz))
    } else {
        DEFAULT_REFRESH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn at(start: Instant, ms: u64) -> Instant {
        start + MS * u32::try_from(ms).unwrap()
    }

    #[test]
    fn a_gate_is_open_until_a_frame_is_presented() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, DEFAULT_REFRESH);
        assert!(gate.may_draw(start));
        assert_eq!(gate.opens_at(), None);
        gate.presented(start, Duration::ZERO);
        assert!(!gate.may_draw(at(start, 1)));
        assert_eq!(gate.opens_at(), Some(start + DEFAULT_REFRESH * 2));
    }

    #[test]
    fn a_refresh_opens_the_gate_at_once() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, DEFAULT_REFRESH);
        gate.presented(start, Duration::ZERO);
        gate.refreshed();
        assert!(gate.may_draw(at(start, 1)));
        assert_eq!(gate.opens_at(), None);
    }

    #[test]
    fn a_signalled_gate_opens_after_two_intervals_with_no_refresh() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 10);
        gate.presented(start, Duration::ZERO);
        assert_eq!(gate.opens_at(), Some(at(start, 20)));
        assert!(!gate.may_draw(at(start, 19)));
        assert!(gate.may_draw(at(start, 20)));
    }

    #[test]
    fn a_clocked_gate_opens_one_interval_after_the_present() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Clocked, MS * 10);
        gate.presented(start, Duration::ZERO);
        assert!(!gate.may_draw(at(start, 9)));
        assert!(gate.may_draw(at(start, 10)));
        gate.set_interval(MS * 4);
        assert_eq!(gate.opens_at(), Some(at(start, 4)));
    }

    #[test]
    fn a_key_after_a_frame_that_was_not_a_keys_draws_at_once() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 10);
        gate.presented(start, Duration::ZERO);
        assert!(!gate.may_draw(at(start, 1)));
        gate.key();
        assert!(gate.may_draw(at(start, 1)));
    }

    #[test]
    fn a_key_after_a_keys_frame_waits() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 10);
        gate.key();
        gate.presented(start, Duration::ZERO);
        gate.key();
        assert!(!gate.may_draw(at(start, 1)));
        gate.refreshed();
        assert!(gate.may_draw(at(start, 2)));
    }

    #[test]
    fn a_frame_after_a_keys_frame_waits() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 10);
        gate.key();
        gate.presented(start, Duration::ZERO);
        assert!(!gate.may_draw(at(start, 1)));
        gate.refreshed();
        assert!(gate.may_draw(at(start, 2)));
    }

    #[test]
    fn a_keys_frame_drawn_early_takes_the_next_refreshs_turn() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 10);
        gate.presented(start, Duration::ZERO);
        gate.key();
        gate.presented(at(start, 3), Duration::ZERO);
        assert_eq!(gate.opens_at(), Some(at(start, 30)));
        assert!(!gate.may_draw(at(start, 4)));
        gate.refreshed();
        assert!(!gate.may_draw(at(start, 11)), "the key took this refresh");
        gate.key();
        assert!(!gate.may_draw(at(start, 12)), "a key waits behind a key");
        gate.refreshed();
        assert!(gate.may_draw(at(start, 21)));
    }

    #[test]
    fn a_clocked_keys_frame_drawn_early_restarts_the_interval() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Clocked, MS * 10);
        gate.presented(start, Duration::ZERO);
        gate.key();
        assert!(gate.may_draw(at(start, 3)));
        gate.presented(at(start, 3), Duration::ZERO);
        // A worker's frame for that key waits one interval from the key's frame, not two
        // from the frame before it.
        assert_eq!(gate.opens_at(), Some(at(start, 13)));
        assert!(!gate.may_draw(at(start, 12)));
        assert!(gate.may_draw(at(start, 13)));
        gate.presented(at(start, 13), Duration::ZERO);
        assert_eq!(gate.opens_at(), Some(at(start, 23)), "one turn again");
    }

    #[test]
    fn frames_past_the_gate_wait_one_refresh_from_the_last() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 10);
        // A live resize draws past the gate.
        for ms in 0..5 {
            gate.presented(at(start, ms), Duration::ZERO);
        }
        assert_eq!(gate.opens_at(), Some(at(start, 24)));
        gate.refreshed();
        assert!(gate.may_draw(at(start, 5)));
    }

    #[test]
    fn a_frame_that_waited_for_its_drawable_waits_a_refresh_more() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 12);
        gate.presented(start, MS * 2);
        gate.refreshed();
        assert!(gate.may_draw(at(start, 13)), "a short wait drains nothing");
        gate.presented(at(start, 13), MS * 3);
        gate.refreshed();
        assert!(
            !gate.may_draw(at(start, 25)),
            "the next refresh drains a frame"
        );
        gate.refreshed();
        assert!(gate.may_draw(at(start, 37)));
        let mut clocked = FrameGate::new(Refreshes::Clocked, MS * 12);
        clocked.presented(start, MS * 3);
        assert_eq!(clocked.opens_at(), Some(at(start, 24)));
    }

    #[test]
    fn an_early_keys_frame_that_waited_drains_a_refresh_after_its_turn() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 12);
        gate.presented(start, Duration::ZERO);
        gate.key();
        assert!(gate.may_draw(at(start, 3)));
        // The queue held a frame past its refresh: the key's drawable kept it 10 ms.
        gate.presented(at(start, 13), MS * 10);
        for refresh in 1..=2 {
            gate.refreshed();
            assert!(!gate.may_draw(at(start, 14 + refresh)), "refresh {refresh}");
        }
        gate.refreshed();
        assert!(gate.may_draw(at(start, 40)));
        assert_eq!(gate.opens_at(), None);
    }

    #[test]
    fn an_early_keys_frame_that_waited_stops_early_keys_for_a_second() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 12);
        gate.presented(start, Duration::ZERO);
        gate.key();
        // No drawable was free: the key's frame waited 10 ms for one.
        gate.presented(at(start, 13), MS * 10);
        for _ in 0..3 {
            gate.refreshed();
        }
        // A worker's frame, then a key soon after: it waits, as keys did before.
        gate.presented(at(start, 50), Duration::ZERO);
        gate.key();
        assert!(!gate.may_draw(at(start, 51)), "early keys are off");
        gate.refreshed();
        assert!(gate.may_draw(at(start, 62)), "the refresh still opens it");
        gate.presented(at(start, 62), Duration::ZERO);
        // A second later, a key after a worker's frame draws at once again.
        gate.refreshed();
        gate.presented(at(start, 1013), Duration::ZERO);
        gate.key();
        assert!(gate.may_draw(at(start, 1014)));
    }

    #[test]
    fn an_early_keys_frame_that_did_not_wait_keeps_early_keys_on() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 12);
        gate.presented(start, Duration::ZERO);
        gate.key();
        gate.presented(at(start, 3), MS);
        gate.refreshed();
        gate.refreshed();
        gate.presented(at(start, 26), Duration::ZERO);
        gate.key();
        assert!(gate.may_draw(at(start, 27)));
    }

    #[test]
    fn configuring_opens_the_gate_whatever_it_waits_for() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 10);
        gate.presented(start, Duration::ZERO);
        gate.key();
        gate.presented(at(start, 3), Duration::ZERO);
        gate.configured();
        assert!(gate.may_draw(at(start, 4)));
        assert_eq!(gate.opens_at(), None);
    }

    #[test]
    fn an_interval_is_kept_to_what_a_display_can_be() {
        assert_eq!(refresh_interval(60.0), Duration::from_secs_f64(1.0 / 60.0));
        assert_eq!(
            refresh_interval(120.0),
            Duration::from_secs_f64(1.0 / 120.0)
        );
        assert_eq!(refresh_interval(0.0), DEFAULT_REFRESH);
        assert_eq!(refresh_interval(f64::NAN), DEFAULT_REFRESH);
        assert_eq!(refresh_interval(10_000.0), MS * 2);
        assert_eq!(refresh_interval(1.0), MS * 50);
    }

    /// The refreshes, of `count`, at which a frame is drawn on a display that signals, while a
    /// float moves and, if `other`, something else asks for a frame all the time.
    fn drawn_while_moving(count: u64, other: bool) -> Vec<u64> {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 10);
        gate.presented(start, Duration::ZERO);
        gate.motion(start);
        let mut drawn = Vec::new();
        for refresh in 1..=count {
            let now = at(start, refresh * 10);
            gate.refreshed();
            if gate.may_draw(now) && (other || gate.motion_due(now)) {
                gate.presented(now, Duration::ZERO);
                gate.motion(now);
                drawn.push(refresh);
            }
        }
        drawn
    }

    #[test]
    fn a_motion_is_drawn_at_every_second_refresh() {
        assert_eq!(drawn_while_moving(6, false), [2, 4, 6]);
    }

    #[test]
    fn a_motion_slows_no_other_frame() {
        assert_eq!(drawn_while_moving(6, true), [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn a_key_during_a_motion_is_drawn_at_once_and_the_motion_after_it() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 10);
        gate.presented(start, Duration::ZERO);
        gate.motion(start);
        gate.key();
        assert!(gate.may_draw(at(start, 3)));
        gate.presented(at(start, 3), Duration::ZERO);
        gate.motion(at(start, 3));
        // The key's frame took the next refresh's turn, and the motion waits one more.
        for refresh in 1..=2 {
            gate.refreshed();
            assert!(!gate.motion_due(at(start, refresh * 10)), "{refresh}");
        }
        gate.refreshed();
        assert!(gate.motion_due(at(start, 30)));
    }

    /// The refreshes, of `count` 10 ms apart, at which a picture that comes every `pace`
    /// microseconds is drawn: each asks for a frame if none is asked for since the last. The
    /// display says a refresh only while the gate is shut or a motion waits, as its link rests.
    fn drawn_as_pictures_come(count: u32, pace: u32) -> Vec<u32> {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 10);
        gate.presented(start, Duration::ZERO);
        let (mut drawn, mut came, mut asked) = (Vec::new(), 1, false);
        for refresh in 1..=count {
            let now = start + MS * 10 * refresh;
            while start + Duration::from_micros(1) * pace * came < now {
                if !std::mem::replace(&mut asked, true) {
                    gate.motion(start + Duration::from_micros(1) * pace * came);
                }
                came += 1;
            }
            if gate.opens_at().is_some() || gate.motion_at().is_some() {
                gate.refreshed();
            }
            if gate.motion_due(now) && gate.may_draw(now) {
                gate.presented(now, Duration::ZERO);
                asked = false;
                drawn.push(refresh);
            }
        }
        drawn
    }

    #[test]
    fn a_picture_that_comes_after_the_gate_opened_is_drawn_at_the_second_refresh_too() {
        let every_second: Vec<u32> = (1..=50).map(|frame| frame * 2).collect();
        assert_eq!(drawn_as_pictures_come(100, 16_667), every_second);
        // One that comes seldom is drawn at the next refresh.
        assert_eq!(drawn_as_pictures_come(100, 333_000), [34, 67, 100]);
    }

    #[test]
    fn a_motion_on_the_frame_clock_counts_from_the_last_frame() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Clocked, MS * 10);
        gate.presented(start, Duration::ZERO);
        gate.motion(at(start, 15));
        assert_eq!(gate.motion_at(), Some(at(start, 20)));
        gate.motion(at(start, 500));
        assert!(gate.motion_due(at(start, 500)), "long after it, at once");
    }

    #[test]
    fn a_motion_on_the_frame_clock_waits_two_intervals_and_is_never_lost() {
        let start = Instant::now();
        for (refreshes, due) in [(Refreshes::Clocked, 20), (Refreshes::Signalled, 30)] {
            let mut gate = FrameGate::new(refreshes, MS * 10);
            assert_eq!(gate.motion_at(), None, "idle");
            gate.presented(start, Duration::ZERO);
            gate.motion(start);
            assert_eq!(gate.motion_at(), Some(at(start, due)));
            assert!(!gate.motion_due(at(start, due - 1)));
            assert!(gate.motion_due(at(start, due)));
            assert!(!gate.motion_due(at(start, due + 1)), "said once");
            assert_eq!(gate.motion_at(), None, "no wake for one never presented");
        }
    }
}
