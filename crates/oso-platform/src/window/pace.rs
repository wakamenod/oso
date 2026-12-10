//! Frames paced by the display (ADR 0258): a frame is drawn at once when none was presented
//! since the display's last refresh, and otherwise at the next refresh, so that at most one
//! frame waits to be shown and acquiring a drawable does not wait.
//!
//! Must not depend on: an OS binding or a clock of its own. The window layers tell it when a
//! frame was presented and when the display refreshed, and give it the time.

use std::time::{Duration, Instant};

/// A refresh interval when the display does not say: 60 Hz.
pub const DEFAULT_REFRESH: Duration = Duration::from_nanos(16_666_667);

/// The shortest and longest refresh intervals taken from a display: 500 Hz and 20 Hz. A
/// display that says something outside them is taken at the nearer one.
const REFRESH_RANGE: (Duration, Duration) = (Duration::from_millis(2), Duration::from_millis(50));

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
/// frame was presented and when the display refreshed.
#[derive(Clone, Copy, Debug)]
pub struct FrameGate {
    refreshes: Refreshes,
    interval: Duration,
    /// When a frame was presented with no refresh since: the gate is shut until one.
    presented: Option<Instant>,
}

impl FrameGate {
    /// An open gate, for a display that refreshes every `interval`.
    pub fn new(refreshes: Refreshes, interval: Duration) -> Self {
        Self {
            refreshes,
            interval: clamp_refresh(interval),
            presented: None,
        }
    }

    /// The display refreshes every `interval` now, as on another display.
    pub fn set_interval(&mut self, interval: Duration) {
        self.interval = clamp_refresh(interval);
    }

    /// A frame was presented at `now`: the next one waits for a refresh.
    pub fn presented(&mut self, now: Instant) {
        self.presented = Some(now);
    }

    /// The display refreshed, or the surface was configured again: the next frame may be
    /// drawn at once.
    pub fn refreshed(&mut self) {
        self.presented = None;
    }

    /// Whether a frame may be drawn at `now`.
    pub fn may_draw(&self, now: Instant) -> bool {
        self.opens_at().is_none_or(|at| now >= at)
    }

    /// When the gate opens with no refresh said, if it is shut: the frame clock's next
    /// refresh, or the safety wake of a display that said none.
    pub fn opens_at(&self) -> Option<Instant> {
        let wait = match self.refreshes {
            Refreshes::Signalled => self.interval * 2,
            Refreshes::Clocked => self.interval,
        };
        self.presented.map(|at| at + wait)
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
        gate.presented(start);
        assert!(!gate.may_draw(at(start, 1)));
        assert_eq!(gate.opens_at(), Some(start + DEFAULT_REFRESH * 2));
    }

    #[test]
    fn a_refresh_opens_the_gate_at_once() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, DEFAULT_REFRESH);
        gate.presented(start);
        gate.refreshed();
        assert!(gate.may_draw(at(start, 1)));
        assert_eq!(gate.opens_at(), None);
    }

    #[test]
    fn a_signalled_gate_opens_after_two_intervals_with_no_refresh() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Signalled, MS * 10);
        gate.presented(start);
        assert_eq!(gate.opens_at(), Some(at(start, 20)));
        assert!(!gate.may_draw(at(start, 19)));
        assert!(gate.may_draw(at(start, 20)));
    }

    #[test]
    fn a_clocked_gate_opens_one_interval_after_the_present() {
        let start = Instant::now();
        let mut gate = FrameGate::new(Refreshes::Clocked, MS * 10);
        gate.presented(start);
        assert!(!gate.may_draw(at(start, 9)));
        assert!(gate.may_draw(at(start, 10)));
        gate.set_interval(MS * 4);
        assert_eq!(gate.opens_at(), Some(at(start, 4)));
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
}
