//! The light that runs once round a composer's edge as the person shows it (ADR 0299, "The composer's
//! light"): when each began, by what the frames show.
//!
//! Must not depend on: a clock, or how the light is drawn; it is told the time.
//!
//! - It begins in the first frame that shows a composer that the frame before showed hidden, in a
//!   window on the same conversation. So a window that opens, a session switched to, a restart and point
//!   that goes to a composer in sight begin none.
//! - One hidden for less than [`REOPEN`] shows at once, as other floats do, also if its light ran as it
//!   was hidden: that light is over. One hidden for longer has a new light, from the start.
//! - How far round it is depends on the time alone, so a composer that grows or gets another width as it
//!   runs changes nothing here.

use std::time::{Duration, Instant};

use oso_core::window::WindowId;

use super::{FIRST, REOPEN};

/// How long the light takes round, its tail with it (the author, 2027-01-01, from samples).
pub(super) const ROUND: Duration = Duration::from_millis(900);

/// A composer whose conversation the last frame showed.
#[derive(Clone, Copy, Debug)]
struct Seen {
    composer: WindowId,
    /// Whether the last frame that asked had it hidden, and since when, if motion was on.
    hidden: bool,
    since: Option<Instant>,
    /// When its light began, while it runs.
    began: Option<Instant>,
    /// Whether the frame being built has it.
    asked: bool,
}

/// The composers of the conversations in sight: one or a few.
#[derive(Debug, Default)]
pub(super) struct Lights(Vec<Seen>);

impl Lights {
    pub(super) fn begin_frame(&mut self) {
        for seen in &mut self.0 {
            seen.asked = false;
        }
    }

    /// How far round the light of `composer` is in the frame built at `now`, if it has one: from 0 to
    /// 1. With no `now`, in a frame without motion, none has.
    pub(super) fn of(
        &mut self,
        composer: WindowId,
        hidden: bool,
        now: Option<Instant>,
    ) -> Option<f32> {
        let at = (self.0.iter())
            .position(|seen| seen.composer == composer)
            .unwrap_or_else(|| {
                self.0.push(Seen {
                    composer,
                    hidden,
                    since: now,
                    began: None,
                    asked: false,
                });
                self.0.len() - 1
            });
        let seen = &mut self.0[at];
        seen.asked = true;
        let was_hidden = std::mem::replace(&mut seen.hidden, hidden);
        let Some(now) = now.filter(|_| !hidden) else {
            seen.began = None;
            if hidden && !was_hidden {
                seen.since = now;
            }
            return None;
        };
        if was_hidden {
            let long = (seen.since).is_none_or(|at| now.saturating_duration_since(at) >= REOPEN);
            seen.began = long.then(|| now.checked_sub(FIRST).unwrap_or(now));
        }
        let along = now.saturating_duration_since(seen.began?).as_secs_f32() / ROUND.as_secs_f32();
        (along < 1.0).then_some(along)
    }

    /// The frame built at `drawn_at` was `presented`, or was not. Whether a light still runs.
    pub(super) fn end_frame(&mut self, drawn_at: Option<Instant>, presented: bool) -> bool {
        self.0.retain(|seen| seen.asked);
        for seen in &mut self.0 {
            seen.began = seen.began.filter(|&began| {
                let left = |at: Instant| at.saturating_duration_since(began) < ROUND;
                presented && drawn_at.is_some_and(left)
            });
        }
        self.0.iter().any(|seen| seen.began.is_some())
    }

    /// Every light is out, as when the window is hidden.
    pub(super) fn end(&mut self) {
        for seen in &mut self.0 {
            seen.began = None;
        }
    }
}
