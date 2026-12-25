//! Whether a native session's plan's edit takes an approval now (ADR 0165, part 3d), as the edit's keys
//! and the dev state check it. The plan's own keys, on its line and from the composer, are checked as a
//! call's are (`request::gate`, ADR 0353).
//!
//! Must not depend on: key presses or how a frame is drawn; the edit's keys ask, and this answers.

use std::time::Instant;

use oso_core::buffer::BufferId;

use super::super::{Current, Early};
use crate::app::App;
use crate::sessions::worker::SessionKey;

impl App {
    /// The gate of session `key`'s plan's edit's approvals: whether the edit, in `buffer`, takes
    /// one now; else the echo area says why.
    pub(super) fn edit_admits_approval(&mut self, key: SessionKey, buffer: BufferId) -> bool {
        let now = self.agent_person_typed().unwrap_or_else(Instant::now);
        let Some(refusal) = self.edit_refusal(key, buffer, now) else {
            return true;
        };
        // Point came to it with this key.
        if refusal == Refusal::NotCurrent {
            self.note_current_request();
        }
        log::debug!("native sessions: a plan's edit took no approval: {refusal:?}");
        self.editor.message(match refusal {
            Refusal::Macro => "A macro does not approve a plan",
            Refusal::NotDrawn => "Not drawn yet: press it again",
            Refusal::NotCurrent | Refusal::Wait => "Wait a moment, then approve the plan",
        });
        false
    }

    fn edit_refusal(&self, key: SessionKey, buffer: BufferId, now: Instant) -> Option<Refusal> {
        if self.editor.macro_replaying() {
            return Some(Refusal::Macro);
        }
        let current = self.hosting.natives.permissions.current;
        let turns_on = current.map_or((None, None), |current| self.wait_turns_on(current));
        edit_refusal(current, key, buffer, (turns_on, now))
    }

    /// Whether the plan's edit selected, if one is, takes an approval now: what its keys check.
    /// For end-to-end flows.
    #[cfg(feature = "dev")]
    pub(in crate::app) fn plan_takes_answer(&self) -> Option<bool> {
        let buffer = self.editor.window().buffer();
        let key = self.plan_session(buffer)?;
        Some(self.edit_refusal(key, buffer, Instant::now()).is_none())
    }
}

/// Why session `key`'s plan's edit in `buffer` takes no approval at `now`, the time of the
/// approval's key, if it takes none: a line's rule, its wait turning on what `turns_on` says. The person
/// opened the edit, so it waits only once oso's window came in front again, or what was over it closed.
fn edit_refusal(
    current: Option<Current>,
    key: SessionKey,
    buffer: BufferId,
    (turns_on, now): ((Option<Instant>, Option<Instant>), Instant),
) -> Option<Refusal> {
    let Some(current) = current.filter(|at| at.key == key && at.place == buffer) else {
        return Some(Refusal::NotCurrent);
    };
    current.early(turns_on, now).map(|early| match early {
        Early::Wait => Refusal::Wait,
        Early::NotDrawn => Refusal::NotDrawn,
    })
}

/// Why a plan's edit takes no approval yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// A macro replays.
    Macro,
    /// The edit is not the selected buffer point came to.
    NotCurrent,
    /// Its quiet moment has not passed since it came in front again.
    Wait,
    /// No frame showed it before the key.
    NotDrawn,
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use oso_core::buffer::Buffer;

    use super::{Current, Refusal, edit_refusal};

    const NONE: (Option<Instant>, Option<Instant>) = (None, None);

    /// The person opened the edit: its approval's keys take it as soon as a frame showed it, and wait only
    /// once oso's window came in front again, or what lay over it closed (ADR 0315).
    #[test]
    fn an_edit_is_approved_as_soon_as_a_frame_showed_it() {
        let mut editor = oso_core::editor::Editor::default();
        let edit = editor.add_buffer(Buffer::from_text("*plan: s*", ""));
        let other = editor.add_buffer(Buffer::from_text("*plan: t*", ""));
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let opened = |place| Current::new((7, place), false, true, start);
        let refusal = |current, key, ms| edit_refusal(current, key, edit, (NONE, at(ms)));
        let mut current = opened(edit);
        assert_eq!(refusal(Some(current), 7, 900), Some(Refusal::NotDrawn));
        current.shown(true, at(10));
        assert_eq!(refusal(Some(current), 7, 9), Some(Refusal::NotDrawn));
        assert_eq!(refusal(Some(current), 7, 11), None);
        // Another buffer, or another session's, came in front.
        for (now, key) in [(None, 7), (Some(opened(other)), 7), (Some(current), 8)] {
            assert_eq!(refusal(now, key, 900), Some(Refusal::NotCurrent));
        }
        // It came in front again by itself, lately after an agent's prompt closed.
        let mut again = Current::new((7, edit), false, false, start);
        again.shown(true, at(10));
        assert_eq!(refusal(Some(again), 7, 499), Some(Refusal::Wait));
        assert_eq!(refusal(Some(again), 7, 500), None);
        let closed = (None, Some(start));
        let late = |ms| edit_refusal(Some(again), 7, edit, (closed, at(ms)));
        assert_eq!(late(1999), Some(Refusal::Wait));
        assert_eq!(late(2000), None);
    }
}
