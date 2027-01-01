//! The way of an agent's finger in a scroll (ADR 0357, step 8).
//!
//! Must not depend on: the app, or whose finger it is.
//!
//! - It goes in many small steps, as a real finger does, and rests before it comes up. On an Android device
//!   nothing moves meanwhile, so its up is due by itself.
//! - Each step waits for the one before it: a late one makes the scroll slower, and never a jump.

use std::time::Instant;

use oso_device::message::Place;
use oso_render::DeviceFrame;

use crate::app::device::touch::{EDGE, PAST_A_TAP, REST, STIRS, Sent, Target, Touch, point};
use crate::channel::protocol::device::Way;

/// How many steps the finger's way has. With `STIRS` between them it takes 0.4 s.
pub(super) const STEPS: u32 = 25;

/// A scroll that began: its finger, and the way that is left.
#[derive(Debug)]
pub(super) struct Scroll {
    touch: Touch,
    frame: DeviceFrame,
    from: (f64, f64),
    to: (f64, f64),
    /// The steps done, and when the next one is due, or after the last one the end of its rest.
    done: u32,
    next: Instant,
}

impl Scroll {
    /// One finger goes down in `place`, or on the whole screen, to go along its middle by half its side,
    /// so that what lies `way` comes into sight. None, and no finger, where that is no more than a tap.
    pub(super) fn begins(
        target: Target,
        (way, place): (Way, Option<Place>),
        now: Instant,
        send: &mut dyn FnMut(Sent),
    ) -> Option<Self> {
        let (width, height) = target.shape;
        let frame = DeviceFrame {
            screen: [0, 0, width, height],
        };
        let (width, height) = (f64::from(width), f64::from(height));
        let part = |of: u16, side: f64| f64::from(of) / f64::from(u16::MAX) * side;
        let [left, top, right, bottom] = place.map_or([0, 0, u16::MAX, u16::MAX], |place| {
            let (from, to) = (place.corner(), place.far_corner());
            [from.x, from.y, to.x, to.y]
        });
        let across = (part(left, width), part(right, width));
        let down = (part(top, height), part(bottom, height));
        let least = width.min(height) * PAST_A_TAP;
        // The finger goes the other way than what is looked for lies.
        let (from, to) = match way {
            Way::Up | Way::Down => {
                let (upper, lower) = along(down, height, least)?;
                let x = f64::midpoint(across.0, across.1);
                ((x, upper), (x, lower))
            }
            Way::Left | Way::Right => {
                let (before, after) = along(across, width, least)?;
                let y = f64::midpoint(down.0, down.1).clamp(height * EDGE, height * (1.0 - EDGE));
                ((before, y), (after, y))
            }
        };
        let (from, to) = match way {
            Way::Up | Way::Left => (from, to),
            Way::Down | Way::Right => (to, from),
        };
        let mut touch = Touch::default();
        touch.presses(target, point(frame, from), send);
        Some(Self {
            touch,
            frame,
            from,
            to,
            done: 0,
            next: now + STIRS,
        })
    }

    /// Does what is due: a step, or after the last one the rest, and then the finger comes up.
    pub(super) fn goes_on(&mut self, now: Instant, send: &mut dyn FnMut(Sent)) {
        if self.done == STEPS {
            self.touch.rests(now, send);
            if self.touch.wakes().is_none() && now >= self.next {
                self.touch.lifts(send);
            }
        } else if now >= self.next {
            self.done += 1;
            self.next = now + if self.done == STEPS { REST } else { STIRS };
            let part = f64::from(self.done) / f64::from(STEPS);
            let at = |from: f64, to: f64| from + (to - from) * part;
            let at = (at(self.from.0, self.to.0), at(self.from.1, self.to.1));
            self.touch.drags(point(self.frame, at), now, send);
        }
    }

    /// The finger comes up where it is, if it is down.
    pub(super) fn lifts(&mut self, send: &mut dyn FnMut(Sent)) {
        self.touch.lifts(send);
    }

    /// Whether its finger came up.
    pub(super) fn is_over(&self) -> bool {
        self.touch.on().is_none()
    }

    /// When something is due next.
    pub(super) fn wakes(&self) -> Option<Instant> {
        if self.is_over() {
            return None;
        }
        // While it stirs that ends its rest.
        let stirs = self.touch.wakes().filter(|_| self.done == STEPS);
        Some(stirs.unwrap_or(self.next))
    }
}

/// Where on a side of the screen the finger's way begins and ends, for an element from `its.0` to
/// `its.1`: half of it, in its middle, but in the element and away from the screen's edges, where a
/// drag goes home or opens a panel. None if less than `least` is left.
fn along(its: (f64, f64), side: f64, least: f64) -> Option<(f64, f64)> {
    let (first, last) = (its.0.max(side * EDGE), its.1.min(side * (1.0 - EDGE)));
    let way = ((its.1 - its.0) / 2.0).min(last - first);
    if way < least {
        return None;
    }
    let from = (f64::midpoint(its.0, its.1) - way / 2.0).clamp(first, last - way);
    Some((from, from + way))
}
