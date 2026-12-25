//! A plan's block in the app (ADR 0353, "A plan"): its text drawn for the width its session's rows have,
//! as written where the person asked for that or nothing is highlighted, and drawn anew as that changes.
//!
//! Must not depend on: key presses or how a frame is drawn; the line's keys ask, and this carries out.
//! What approves it is `answer::plan`'s.
//!
//! - It is one text for every window on the session, drawn for the narrowest of them, as a reply's tables
//!   are (`widths`): so going from one window to the other changes nothing of it.
//! - Drawn anew, or in rows of another width, it is new to the person: its quiet wait starts again, as a
//!   block's that just came. What was read of it stays read, by the plan's own bytes.
//! - A window in the middle of it stays at the place in the plan it was at.

use std::time::Instant;

use oso_core::editor::Editor;
use oso_core::window::{Scroll, WindowId};

use super::{Waiting, head, runs};
use crate::app::App;
use crate::app::sessions::hosting::native::{Native, NativeSessions, put_tail};
use crate::sessions::native::asks::Ask;
use crate::sessions::native::plan::Approving;
use crate::sessions::native::tail::Part;
use crate::sessions::worker::SessionKey;

/// What `RET` says where the plan is as written anyway.
const NO_COLOURS: &str = "It is shown as written while highlighting is off";

/// A window in the middle of a plan: its first row's and its point's bytes of the transcript.
struct Place {
    window: WindowId,
    top: usize,
    point: usize,
}

/// The windows on `native`'s transcript whose first row or point is in the plan, but those that follow it.
fn places(editor: &Editor, native: &Native) -> Vec<Place> {
    let body = native.part_place(Part::Body);
    (editor.windows())
        .filter(|window| window.buffer() == native.buffer)
        .map(|window| Place {
            window: window.id(),
            top: window.scroll().start,
            point: window.selections.primary().cursor,
        })
        .filter(|at| at.point < body.end && (at.top >= body.start || at.point >= body.start))
        .collect()
}

/// Draws `plan` as `native`'s rows' width and the colours are now, in place of what was there, and has
/// `waiting` wait anew if the person sees another text of it, or the same in rows of another width.
/// Whether they do.
pub(super) fn lay(
    editor: &mut Editor,
    native: &mut Native,
    (plan, waiting): (&mut Approving, &mut Waiting),
    now: Instant,
) -> bool {
    let width = native.rows.width();
    let places = places(editor, native);
    let start = native.part_place(Part::Body).start;
    let kept: Vec<_> = (places.iter())
        .map(|at| {
            let byte = |at: usize| (at.checked_sub(start)).map(|at| plan.plan().byte_at(at));
            (byte(at.top), byte(at.point))
        })
        .collect();
    let title = plan.block().clone();
    let anew = plan.draw(width, editor.font_lock());
    waiting.drawn.stale |= title != *plan.block();
    if anew {
        // The rows in view wrap within a budget of their own (ADR 0103).
        editor.refill_wraps();
        let text = plan.plan().text();
        put_tail(editor, native, Part::Body, text.text.clone(), runs(text));
        for (at, (top, point)) in places.iter().zip(kept) {
            let to = |byte: Option<usize>, was| {
                byte.map_or(was, |byte| start + plan.plan().line_of(byte))
            };
            let (start, left) = (to(top, at.top), 0);
            head::put(
                editor,
                at.window,
                to(point, at.point),
                Scroll { start, left },
            );
        }
    }
    let new = anew || waiting.width != width;
    if new {
        waiting.width = width;
        waiting.came = waiting.came.max(now);
        waiting.drawn.stale = true;
    }
    new
}

/// Session `key`'s plan, if it shows one, as its windows are now ([`lay`]). New to the person, a question
/// open before its approval waits anew too: its `y` is of the plan as it is now.
pub(super) fn lay_shown(
    editor: &mut Editor,
    natives: &mut NativeSessions,
    key: SessionKey,
    now: Instant,
) -> bool {
    let NativeSessions {
        map, permissions, ..
    } = natives;
    let plan = permissions.asks.shown_mut(key).and_then(Ask::plan_mut);
    let waiting = permissions.requests.waiting(key);
    let (Some(native), Some(plan), Some(waiting)) = (map.get_mut(&key), plan, waiting) else {
        return false;
    };
    let new = lay(editor, native, (plan, waiting), now);
    if new {
        permissions.plans.wait_again(now);
    }
    new
}

impl App {
    /// Session `key`'s plan, if it shows one, as its windows are now ([`lay_shown`]).
    pub(super) fn lay_plan(&mut self, key: SessionKey) {
        if lay_shown(
            &mut self.editor,
            &mut self.hosting.natives,
            key,
            Instant::now(),
        ) {
            self.request_redraw();
        }
    }

    /// `RET` on session `key`'s plan's line: its text as written, or drawn again.
    pub(super) fn turn_plan(&mut self, key: SessionKey) {
        if !self.editor.font_lock() {
            return self.editor.message(NO_COLOURS);
        }
        let asks = &mut self.hosting.natives.permissions.asks;
        if let Some(plan) = asks.shown_mut(key).and_then(Ask::plan_mut) {
            plan.turn();
        }
        self.lay_plan(key);
    }
}
