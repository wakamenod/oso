//! What of a plan is left to read before an approval takes it (ADR 0182, "Reading"; ADR 0353): what is
//! left is shown, as of a call, and `C-u y` asks first.
//!
//! Must not depend on: key presses or how a frame is drawn; what was read is the reading's own to say,
//! and the gate was passed.

use oso_core::editor::Approval;

use crate::app::App;
use crate::app::sessions::hosting::native::permissions::request::gate::Pressed;
use crate::app::sessions::hosting::native::permissions::request::keys::Words;
use crate::sessions::native::plan::Approving;
use crate::sessions::native::request::body::Hidden;
use crate::sessions::worker::SessionKey;

/// What of a plan an approval would take unread: how many of its rows as drawn, of how many, and whether
/// it is longer than oso keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Unread {
    pub(super) rows: usize,
    pub(super) of: usize,
    pub(super) cut: bool,
}

/// What of `plan` was not read, if anything.
fn unread(plan: &Approving) -> Option<Unread> {
    let reading = plan.plan().reading();
    let (read, of) = reading.lines();
    (!reading.all_read()).then_some(Unread {
        rows: of - read,
        of,
        cut: reading.hidden() != Hidden::Nothing,
    })
}

impl App {
    /// Whether all of session `key`'s plan was read, its last row in view, as an approval is `pressed`;
    /// else what was not is shown, and its line says so.
    pub(super) fn plan_was_read(&mut self, key: SessionKey, pressed: Pressed) -> bool {
        self.look_at_request(key, pressed.at);
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some(plan) = shown.and_then(|ask| ask.plan()) else {
            return false;
        };
        let reading = plan.plan().reading();
        if reading.allows() {
            return true;
        }
        let left = plan.plan().left();
        self.show_left(key, left, Words::PLAN);
        false
    }

    /// `C-u y` on session `key`'s plan's line: it asks about what was not read, once some of it was in
    /// view for long enough; a plan all read is approved as `y` approves it.
    pub(in super::super) fn approve_unread_plan(&mut self, key: SessionKey, pressed: Pressed) {
        self.look_at_request(key, pressed.at);
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some(plan) = shown.and_then(|ask| ask.plan()) else {
            return;
        };
        let seen = plan.plan().reading().may_ask();
        if self.plan_unread(key).is_none() || self.plan_edited(key) {
            return self.approve_plan(key, Approval::Manual, pressed);
        }
        if !seen {
            return self.not_seen(key);
        }
        self.ask_approval(key, Approval::Manual, None);
    }

    /// What of the plan that session `key` asks about was not read, if anything.
    pub(super) fn plan_unread(&self, key: SessionKey) -> Option<Unread> {
        let shown = self.hosting.natives.permissions.asks.shown(key);
        shown.and_then(|ask| ask.plan()).and_then(unread)
    }
}

#[cfg(test)]
mod tests {
    use super::{Unread, unread};
    use crate::sessions::driver::event::ask::Plan;
    use crate::sessions::native::plan::Approving;

    #[test]
    fn a_plan_never_shown_is_unread_and_one_cut_always() {
        for cut in [false, true] {
            let (text, others) = ("a\nb\nc".to_owned(), Vec::new());
            let plan = Approving::new(&Plan { text, cut, others }, 80);
            let (rows, of) = (3, 3);
            assert_eq!(unread(&plan), Some(Unread { rows, of, cut }));
        }
    }
}
