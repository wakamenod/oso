//! The short motion of floats as they open (ADR 0299, "Motion, as amended"): how long it takes,
//! how far a float rises and along what curve, all as constants here; the clock of each group of
//! floats; and what a frame draws of a float at a time.
//!
//! Must not depend on: the window, or how a frame is drawn beyond the panes a float added.
//! [`Motion`] is told the time, so it is tested with no clock.
//!
//! - **No input waits for it, and none ends it**: a clock only says how a float is drawn. Its
//!   cells are its own from the first frame, for clicks, the input method and pages.
//! - **Floats that take each other's place share a clock** ([`Group`]), so a menu that opens
//!   from another, or a prompt after a prompt, shows at once, as does one of a group that went
//!   less than [`REOPEN`] ago.
//! - **It ends by itself**: each frame presented asks for the next only while a float moves, and
//!   a frame that was not presented, as in a hidden window, ends it.
//! - A default [`Motion`] draws every float in its place, as captures want it.

use std::time::{Duration, Instant};

use oso_render::{Layer, Lift, Pane};

/// How long a float takes to open (the author, 2026-12-24).
const OPEN: Duration = Duration::from_millis(120);

/// How far below its place it starts, in points.
const RISE: f32 = 4.0;

/// How far along the first frame is drawn, as if the float had begun to open this much before:
/// at 0 a frame would show nothing new.
const FIRST: Duration = Duration::from_millis(8);

/// A float of a group that went less than this ago opens at once.
const REOPEN: Duration = Duration::from_millis(200);

/// Floats that share a clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    /// Those that take the keys: prompts and their previews, menus, buffer floats.
    Keys,
    /// Those at point: the completion popup and a description.
    Point,
    /// The key list after a prefix.
    KeyList,
    /// The search card.
    Search,
}

/// How many [`Group`]s there are.
const GROUPS: usize = 4;

/// The curve: fast at first, then slower into place. `t` and what it gives are from 0 to 1.
fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// How a float is drawn `since` it began to open.
fn opening(since: Duration) -> Lift {
    if since >= OPEN {
        return Lift::NONE;
    }
    let there = ease_out_cubic(since.as_secs_f32() / OPEN.as_secs_f32());
    Lift {
        opacity: there,
        down: RISE * (1.0 - there),
    }
}

/// A group's clock.
#[derive(Clone, Copy, Debug, Default)]
struct Clock {
    /// When its float began to open, while it does.
    began: Option<Instant>,
    /// Whether the last frame presented showed one of its floats.
    up: bool,
    /// When the first frame without one was presented.
    gone: Option<Instant>,
    /// Whether the frame being built shows one.
    shown: bool,
}

/// The clocks, and the time of the frame being built.
#[derive(Debug, Default)]
pub(super) struct Motion {
    clocks: [Clock; GROUPS],
    /// `None` for a frame that draws every float in its place.
    now: Option<Instant>,
}

impl Motion {
    /// A frame is built at `now`, with motion if `on`.
    pub(super) fn begin_frame(&mut self, now: Instant, on: bool) {
        self.now = on.then_some(now);
        for clock in &mut self.clocks {
            clock.shown = false;
            if !on {
                clock.began = None;
            }
        }
    }

    /// `panes` are a float's of `group` in the frame being built, or none if it shows none.
    pub(super) fn draw(&mut self, group: Group, panes: &mut [Pane<'_>]) {
        if panes.iter().all(|pane| pane.layer < Layer::FLOAT) {
            return;
        }
        let clock = &mut self.clocks[group as usize];
        let first = !std::mem::replace(&mut clock.shown, true);
        let Some(now) = self.now else {
            return;
        };
        let just_gone =
            (clock.gone).is_some_and(|gone| now.saturating_duration_since(gone) < REOPEN);
        if first && !clock.up && !just_gone && clock.began.is_none() {
            clock.began = Some(now.checked_sub(FIRST).unwrap_or(now));
        }
        let Some(began) = clock.began else {
            return;
        };
        let lift = opening(now.saturating_duration_since(began));
        // A picture's pane may be a tiled window's.
        for pane in panes.iter_mut().filter(|pane| pane.layer >= Layer::FLOAT) {
            pane.lift = lift;
        }
    }

    /// A float covers a page whose view still shows, over the frame, until its snapshot comes
    /// (ADR 0206, B3c): the floats in `list` that would begin to open in this frame are not drawn
    /// yet, and begin in the first frame without a hold.
    pub(super) fn hold(&mut self, list: &mut [Pane<'_>]) {
        let moving = |clock: &Clock| clock.began.is_some() && clock.up;
        if self.clocks.iter().any(moving) {
            return;
        }
        for clock in self.clocks.iter_mut().filter(|clock| clock.began.is_some()) {
            clock.began = None;
            clock.shown = false;
        }
        for pane in list.iter_mut().filter(|pane| pane.lift != Lift::NONE) {
            pane.lift.opacity = 0.0;
        }
    }

    /// The frame begun last was `presented` at `now`, or was not. Returns whether a float still
    /// moves, so that another frame is due.
    pub(super) fn end_frame(&mut self, now: Instant, presented: bool) -> bool {
        let drawn_at = self.now.take();
        let mut moves = false;
        for clock in &mut self.clocks {
            if !presented {
                clock.began = None;
                clock.up |= clock.shown;
                continue;
            }
            if clock.up && !clock.shown {
                clock.gone = Some(now);
            }
            clock.up = clock.shown;
            let ended = |began| {
                drawn_at.is_none_or(|at: Instant| at.saturating_duration_since(began) >= OPEN)
            };
            if !clock.shown || clock.began.is_some_and(ended) {
                clock.began = None;
            }
            moves |= clock.began.is_some();
        }
        moves
    }

    /// Every float goes to its place, as when the window is hidden.
    pub(super) fn end(&mut self) {
        for clock in &mut self.clocks {
            clock.began = None;
        }
    }
}

#[cfg(test)]
mod tests;
