//! The one finger on a device (ADR 0357, step 3): where the mouse is on its screen, and the
//! finger's way down, along and up, by the button or by the wheel.
//!
//! Must not depend on: the editor, a window, a thread or a helper: it is told where the pointer
//! is, and gives what goes to the device.
//!
//! - Every finger that went down comes up, where it was last.
//! - The wheel is a finger that drags. It goes down only once the wheel turned further than a
//!   device takes for a tap, so that a small turn never presses what is under the pointer.
//! - A device takes the first move that it sees for the finger's slack, however long it is, and at
//!   times the second. A move right behind the finger's down is not seen by itself. So the finger waits
//!   a moment, goes two steps just past a tap, and then the rest of its way in steps of some length at
//!   most. A turn the other way ends what is left of them.
//! - One that comes up before its first step makes that step first, or it would tap what is under it.
//! - A finger that dragged and then rests moves to and fro by a hair for a while, as a real one does.
//!   Without that an iPhone keeps the speed it had, and throws what it scrolls once the finger comes up. An
//!   Android device forgets it by itself, and gets no such moves.
//! - The wheel's finger begins and ends away from the screen's edges, where a drag goes home or opens a panel.

use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::window::WindowId;
use oso_device::message::{Finger, Point};
use oso_render::DeviceFrame;

use super::which::DeviceId;

/// How long after the wheel's last turn its finger comes up, and how long one that rests moves by a
/// hair: a device forgets its speed after 50 ms of that.
pub(super) const REST: Duration = Duration::from_millis(100);
/// How often it does so, and how far, in parts of the screen's sides: about 2 points of 874.
pub(super) const STIRS: Duration = Duration::from_millis(16);
const HAIR: u16 = 134;
/// How far the wheel turns before its finger goes down, and how far that finger goes in each of its
/// first two moves, as a part of the screen's short side: a phone of 402 points took 14 for a drag, and 11 not.
pub(super) const PAST_A_TAP: f64 = 0.036;
/// The part of the screen at each edge where the wheel's finger is not.
pub(super) const EDGE: f64 = 0.08;

/// How far the wheel's finger goes in one step at most, as a part of the screen's short side: 60 points
/// of the widest phone's 440, and of the widest tablet's 1032.
const PHONE_STEP: f64 = 0.136;
const TABLET_STEP: f64 = 0.058;

/// What goes to a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Sent {
    pub(super) id: DeviceId,
    pub(super) run: u64,
    pub(super) finger: Finger,
    pub(super) at: Point,
}

/// What a finger is on: a device's live picture of one run, of one shape, in a window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) id: DeviceId,
    pub(super) run: u64,
    pub(super) shape: (u32, u32),
    pub(super) buffer: BufferId,
    pub(super) window: WindowId,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Button,
    /// Where the finger is, in the pane's pixels, and when the wheel turned last, or the finger
    /// came to the edge.
    Wheel((f64, f64), Instant),
}

/// A finger that dragged and now rests.
#[derive(Clone, Copy, Debug)]
struct Rest {
    until: Instant,
    /// When it stirs next.
    next: Instant,
    /// It is a hair away from its place.
    off: bool,
}

#[derive(Debug)]
struct Down {
    target: Target,
    at: Point,
    by: By,
    rest: Option<Rest>,
    /// The wheel's finger went down and has not moved yet: where its first step takes it.
    first: Option<Point>,
    /// Its next step is its second, a short one too.
    second: bool,
    /// The wheel's finger has not gone all its way: where that ends, and when it goes its next step.
    later: Option<(Point, Instant)>,
    /// The wheel's finger is at the edge, where it rests: how far the wheel turned since, and when.
    past: Option<((f64, f64), Instant)>,
}

/// The finger, down or not, and the turns of a wheel whose finger is not down yet.
#[derive(Debug, Default)]
pub(super) struct Touch {
    down: Option<Down>,
    turned: Option<(Target, (f64, f64), Instant)>,
}

impl Touch {
    /// What the finger is on, and whether the button holds it.
    pub(super) fn on(&self) -> Option<(&Target, bool)> {
        (self.down.as_ref()).map(|down| (&down.target, down.by == By::Button))
    }

    /// Where the button holds the finger on the device of `buffer` in `window`.
    pub(super) fn held(&self, window: WindowId, buffer: BufferId) -> Option<Point> {
        let down = (self.down.as_ref()).filter(|down| down.by == By::Button)?;
        let on = (down.target.window, down.target.buffer);
        (on == (window, buffer)).then_some(down.at)
    }

    /// The button goes down at `at` of `target`'s screen.
    pub(super) fn presses(&mut self, target: Target, at: Point, send: &mut dyn FnMut(Sent)) {
        self.goes_down(target, at, By::Button, send);
    }

    /// The button's finger goes to `at`.
    pub(super) fn drags(&mut self, at: Point, now: Instant, send: &mut dyn FnMut(Sent)) {
        if let Some(down) = (self.down.as_mut()).filter(|down| down.by == By::Button) {
            down.goes_to(at, now, send);
        }
    }

    /// What is due by itself at `now`: the wheel's finger goes its next step or comes up,
    /// or the finger that rests stirs.
    pub(super) fn rests(&mut self, now: Instant, send: &mut dyn FnMut(Sent)) {
        self.goes_on(now, send);
        self.wheel_ends(now, send);
        if let Some(down) = &mut self.down {
            down.stirs(now, send);
        }
    }

    /// The wheel's finger goes the next step of its way, if that is due. It rests from the last on.
    fn goes_on(&mut self, now: Instant, send: &mut dyn FnMut(Sent)) {
        if let Some(down) = &mut self.down
            && let Some((end, _)) = down.later.take_if(|(_, due)| now >= *due)
        {
            if let By::Wheel(_, last) = &mut down.by {
                *last = now;
            }
            if let Some(first) = down.first.take() {
                down.goes_to(first, now, send);
                down.later = (end != first).then_some((end, now + STIRS));
            } else {
                down.steps_to(end, now, send);
            }
        }
    }

    /// The wheel's finger comes up, if that is due. The next turn goes on with what the wheel
    /// turned while the finger was at the edge.
    fn wheel_ends(&mut self, now: Instant, send: &mut dyn FnMut(Sent)) {
        if let Some(down) = &self.down
            && let By::Wheel(_, last) = down.by
            && now >= last + REST
        {
            let past = (down.past).map(|(by, when)| (down.target.clone(), by, when));
            self.lifts(send);
            self.turned = past;
        }
    }

    /// The finger comes up, if it is down.
    pub(super) fn lifts(&mut self, send: &mut dyn FnMut(Sent)) {
        self.turned = None;
        if let Some(down) = self.down.take() {
            if let Some(first) = down.first {
                send(down.target.sent(Finger::Moves, first));
            }
            send(down.target.sent(Finger::Up, down.first.unwrap_or(down.at)));
        }
    }

    /// The wheel turned by `by` pixels over `pointer`, a place of the pane where `target`'s device
    /// is in `frame`. Nothing while the button holds the finger, or beside the screen.
    pub(super) fn wheels(
        &mut self,
        target: Target,
        (frame, pointer): (DeviceFrame, (f64, f64)),
        by: (f64, f64),
        now: Instant,
        send: &mut dyn FnMut(Sent),
    ) {
        if !(by.0.is_finite() && by.1.is_finite()) {
            return;
        }
        match self.down.as_ref().map(|down| (down.by, &down.target)) {
            Some((By::Button, _)) => return,
            Some((By::Wheel(..), on)) if *on == target => {
                // The rest of its way, or its end, may be due since before this turn.
                self.goes_on(now, send);
                self.wheel_ends(now, send);
            }
            Some(_) => self.lifts(send),
            None => {}
        }
        if let Some(down) = &mut self.down {
            if down.turns_back(by) {
                // What is left of its way is dropped: the next step, when it is due, goes back.
                down.past = None;
                let from = place(frame, down.at);
                self.wheel_goes(frame, from, by, now, send);
            } else if let Some((sum, when)) = &mut down.past {
                (*sum, *when) = ((sum.0 + by.0, sum.1 + by.1), now);
            } else if let By::Wheel(at, _) = down.by {
                self.wheel_goes(frame, at, by, now, send);
            }
            return;
        }
        if on_screen(frame, pointer).is_none() {
            self.turned = None;
            return;
        }
        let before = (self.turned.take())
            .filter(|(on, _, last)| *on == target && now.duration_since(*last) < REST)
            .map_or((0.0, 0.0), |(_, sum, _)| sum);
        let sum = (before.0 + by.0, before.1 + by.1);
        let [_, _, width, height] = frame.screen;
        let (far, past_a_tap) = (
            sum.0.hypot(sum.1),
            f64::from(width.min(height)) * PAST_A_TAP,
        );
        if far < past_a_tap {
            self.turned = Some((target, sum, now));
            return;
        }
        // Close to an edge it begins as far back as the first step needs, or it would only tap.
        let step = (sum.0 / far * past_a_tap, sum.1 / far * past_a_tap);
        let from = within(frame, pointer, EDGE);
        let first = within(frame, (from.0 + step.0, from.1 + step.1), EDGE);
        let from = (first.0 - step.0, first.1 - step.1);
        self.goes_down(target, point(frame, from), By::Wheel(from, now), send);
        if let Some(down) = &mut self.down {
            (down.first, down.second) = (Some(point(frame, first)), true);
            down.later = Some((down.at, now + STIRS));
        }
        self.wheel_goes(frame, from, sum, now, send);
    }

    /// The wheel's finger goes on from `from` by `by`. At the screen's edge it rests and comes up,
    /// and the next turn begins under the pointer again.
    fn wheel_goes(
        &mut self,
        frame: DeviceFrame,
        from: (f64, f64),
        by: (f64, f64),
        now: Instant,
        send: &mut dyn FnMut(Sent),
    ) {
        let to = (from.0 + by.0, from.1 + by.1);
        let kept = within(frame, to, EDGE);
        if let Some(down) = &mut self.down {
            down.by = By::Wheel(kept, now);
            match &mut down.later {
                Some((at, _)) => *at = point(frame, kept),
                None => down.steps_to(point(frame, kept), now, send),
            }
            down.past = (kept != to).then_some(((0.0, 0.0), now));
        }
    }

    /// When [`Self::rests`] has something to do, if nothing comes before.
    pub(super) fn wakes(&self) -> Option<Instant> {
        let down = self.down.as_ref()?;
        let up = match down.by {
            By::Wheel(_, last) => Some(last + REST),
            By::Button => None,
        };
        let later = down.later.map(|(_, due)| due);
        let stirs = down.rest.map(|rest| rest.next);
        up.into_iter().chain(later).chain(stirs).min()
    }

    fn goes_down(&mut self, target: Target, at: Point, by: By, send: &mut dyn FnMut(Sent)) {
        self.lifts(send);
        send(target.sent(Finger::Down, at));
        self.down = Some(Down {
            target,
            at,
            by,
            rest: None,
            first: None,
            second: false,
            later: None,
            past: None,
        });
    }
}

impl Down {
    /// The wheel's finger goes to `end`, or as far as one step takes it, and the rest is due later.
    fn steps_to(&mut self, end: Point, now: Instant, send: &mut dyn FnMut(Sent)) {
        let (steps, by) = if std::mem::take(&mut self.second) {
            self.way_to(end, PAST_A_TAP)
        } else {
            self.steps_left(end)
        };
        if steps <= 1.0 {
            return self.goes_to(end, now, send);
        }
        // Less than the whole way, so it stays between the two.
        let along = |from: u16, by: f64| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "between two numbers of a u16"
            )]
            let at = (f64::from(from) + by / steps) as u16;
            at
        };
        let next = Point {
            x: along(self.at.x, by.0),
            y: along(self.at.y, by.1),
        };
        self.goes_to(next, now, send);
        self.later = Some((end, now + STIRS));
    }

    /// How many of its longest steps the way to `end` has, and how far that is, in parts of a point.
    fn steps_left(&self, end: Point) -> (f64, (f64, f64)) {
        let (width, height) = self.target.shape;
        let (short, long) = (f64::from(width.min(height)), f64::from(width.max(height)));
        // As the finger's circle tells a phone from a tablet.
        let longest = if long > 1.6 * short {
            PHONE_STEP
        } else {
            TABLET_STEP
        };
        self.way_to(end, longest)
    }

    /// The same for steps of this part of the screen's short side.
    fn way_to(&self, end: Point, longest: f64) -> (f64, (f64, f64)) {
        let (width, height) = self.target.shape;
        let short = f64::from(width.min(height));
        let by = (
            f64::from(end.x) - f64::from(self.at.x),
            f64::from(end.y) - f64::from(self.at.y),
        );
        let far = (by.0 * f64::from(width)).hypot(by.1 * f64::from(height)) / f64::from(u16::MAX);
        (far / (longest * short.max(1.0)), by)
    }

    /// Whether a turn by `by` goes back against a way of which more than one step is left.
    fn turns_back(&self, by: (f64, f64)) -> bool {
        self.later.is_some_and(|(end, _)| {
            let (steps, left) = self.steps_left(end);
            steps > 1.0 && left.0 * by.0 + left.1 * by.1 < 0.0
        })
    }

    fn goes_to(&mut self, at: Point, now: Instant, send: &mut dyn FnMut(Sent)) {
        if self.at != at {
            self.at = at;
            self.rest = (!self.target.id.is_emulator()).then(|| Rest {
                until: now + REST,
                next: now + STIRS,
                off: false,
            });
            send(self.target.sent(Finger::Moves, at));
        }
    }

    /// The finger that rests goes a hair away, or back, if that is due. It ends in its place.
    fn stirs(&mut self, now: Instant, send: &mut dyn FnMut(Sent)) {
        let Some(rest) = self.rest.as_mut().filter(|rest| now >= rest.next) else {
            return;
        };
        rest.off = !rest.off;
        rest.next = now + STIRS;
        let off = rest.off;
        if !off && now >= rest.until {
            self.rest = None;
        }
        let hair = |at: u16| at.checked_add(HAIR).unwrap_or_else(|| at - HAIR);
        let at = if off {
            Point {
                x: hair(self.at.x),
                y: hair(self.at.y),
            }
        } else {
            self.at
        };
        send(self.target.sent(Finger::Moves, at));
    }
}

impl Target {
    fn sent(&self, finger: Finger, at: Point) -> Sent {
        Sent {
            id: self.id.clone(),
            run: self.run,
            finger,
            at,
        }
    }
}

/// The point of the screen in `frame` at `place`, in the pane's pixels; `None` beside it.
pub(super) fn on_screen(frame: DeviceFrame, place: (f64, f64)) -> Option<Point> {
    let [left, top, width, height] = frame.screen.map(f64::from);
    let there = (left..left + width).contains(&place.0) && (top..top + height).contains(&place.1);
    there.then(|| point(frame, place))
}

/// The point of the screen in `frame` nearest to `place`.
pub(super) fn point(frame: DeviceFrame, place: (f64, f64)) -> Point {
    let [left, top, width, height] = frame.screen.map(f64::from);
    let part = |at: f64, from: f64, side: f64| {
        let part = ((at - from) / side.max(1.0)).clamp(0.0, 1.0) * f64::from(u16::MAX);
        // What is no number is the first point.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "within a u16 by the clamp"
        )]
        let part = part.round() as u16;
        part
    };
    Point {
        x: part(place.0, left, width),
        y: part(place.1, top, height),
    }
}

/// The place of a point of the screen in `frame`, in the pane's pixels.
fn place(frame: DeviceFrame, at: Point) -> (f64, f64) {
    let [left, top, width, height] = frame.screen.map(f64::from);
    let place = |at: u16, from: f64, side: f64| from + f64::from(at) / f64::from(u16::MAX) * side;
    (place(at.x, left, width), place(at.y, top, height))
}

/// `place`, kept on the screen in `frame` and `edge` of its sides away from its edges.
fn within(frame: DeviceFrame, place: (f64, f64), edge: f64) -> (f64, f64) {
    let [left, top, width, height] = frame.screen.map(f64::from);
    let kept =
        |at: f64, from: f64, side: f64| at.clamp(from + side * edge, from + side * (1.0 - edge));
    (kept(place.0, left, width), kept(place.1, top, height))
}

#[cfg(test)]
mod tests;
