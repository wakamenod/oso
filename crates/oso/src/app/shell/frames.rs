//! Frames paced by the display under winit (ADR 0258): a frame asked for while the frame gate
//! is shut waits for the frame clock's next refresh, one refresh interval after the last
//! present, at the monitor's rate, and the loop wakes for it only while one is owed.
//!
//! Must not depend on: winit, which only the shell names, or what a frame shows. The shell asks
//! winit for the frames this says to.

use std::cell::Cell;
use std::time::Instant;

use oso_platform::window::{DEFAULT_REFRESH, FrameGate, Refreshes, refresh_interval};

/// A window's frame gate, on the frame clock, and whether a frame waits for it.
pub(super) struct Frames {
    gate: Cell<FrameGate>,
    owed: Cell<bool>,
}

impl Frames {
    /// For a monitor that refreshes `millihertz` times a thousand seconds, if it says.
    pub(super) fn new(millihertz: Option<u32>) -> Self {
        let interval = millihertz.map_or(DEFAULT_REFRESH, |millihertz| {
            refresh_interval(f64::from(millihertz) / 1000.0)
        });
        Self {
            gate: Cell::new(FrameGate::new(Refreshes::Clocked, interval)),
            owed: Cell::new(false),
        }
    }

    fn update(&self, change: impl FnOnce(&mut FrameGate)) {
        let mut gate = self.gate.get();
        change(&mut gate);
        self.gate.set(gate);
    }

    /// A frame is asked for: whether to ask winit now. Otherwise it is owed until the gate
    /// opens.
    pub(super) fn ask(&self) -> bool {
        let now = self.gate.get().may_draw(Instant::now());
        if !now {
            self.owed.set(true);
        }
        now
    }

    /// winit brings a frame, which draws what was owed.
    pub(super) fn drawing(&self) {
        self.owed.set(false);
    }

    pub(super) fn presented(&self) {
        self.update(|gate| gate.presented(Instant::now()));
    }

    /// The surface is configured again, which waits for the queue: the next frame may be
    /// drawn at once.
    pub(super) fn configured(&self) {
        self.update(FrameGate::refreshed);
    }

    /// The loop is about to wait: whether to ask winit for the frame owed now, and otherwise
    /// when the gate opens for it.
    pub(super) fn before_wait(&self) -> (bool, Option<Instant>) {
        if !self.owed.get() {
            return (false, None);
        }
        let gate = self.gate.get();
        if gate.may_draw(Instant::now()) {
            self.owed.set(false);
            return (true, None);
        }
        (false, gate.opens_at())
    }
}

#[cfg(test)]
mod tests {
    use super::Frames;

    #[test]
    fn a_frame_asked_for_after_a_present_waits_for_the_clock() {
        let frames = Frames::new(Some(60_000));
        assert!(frames.ask());
        assert_eq!(frames.before_wait(), (false, None));
        frames.presented();
        assert!(!frames.ask());
        let (now, wake) = frames.before_wait();
        assert!(!now);
        assert!(wake.is_some());
        frames.configured();
        assert_eq!(frames.before_wait(), (true, None));
        assert_eq!(frames.before_wait(), (false, None));
    }

    #[test]
    fn a_frame_winit_brings_pays_what_was_owed() {
        let frames = Frames::new(None);
        frames.presented();
        assert!(!frames.ask());
        frames.drawing();
        assert_eq!(frames.before_wait(), (false, None));
    }
}
