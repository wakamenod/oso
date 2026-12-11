//! What `sessions-tidy` offers to archive (ADR 0275, section 5): the stopped and failed
//! sessions of closed spaces, and the stopped sessions untouched for some days, 7 unless the
//! person says. Never an archived, pinned or running one.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, a yes or no out.

use super::hosted::Run;

/// The days a stopped session stays untouched before `sessions-tidy` offers it.
pub const DAYS: u32 = 7;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// What `sessions-tidy` looks at of a session.
#[derive(Clone, Copy, Debug)]
pub struct Looked {
    pub archived: bool,
    pub pinned: bool,
    pub run: Run,
    /// When it last changed, in ms since the epoch.
    pub changed: u64,
    /// Whether its space is closed.
    pub space_closed: bool,
}

/// Why `sessions-tidy` offers `session` at `now` (ms since the epoch), untouched `days` or
/// more: its space is closed, or how many whole days it was untouched; None if not offered.
pub fn offered(session: &Looked, now: u64, days: u32) -> Option<Why> {
    if session.archived || session.pinned {
        return None;
    }
    let untouched = now.saturating_sub(session.changed) / DAY_MS;
    match session.run {
        Run::Starting | Run::Running { .. } => None,
        Run::Failed | Run::Stopped if session.space_closed => Some(Why::SpaceClosed),
        Run::Stopped if untouched >= u64::from(days) => Some(Why::Untouched(untouched)),
        Run::Stopped | Run::Failed => None,
    }
}

/// Why a session is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    SpaceClosed,
    /// Untouched for this many whole days.
    Untouched(u64),
}

impl Why {
    /// As the plan's rows say it.
    pub fn said(self) -> String {
        match self {
            Self::SpaceClosed => "its space is closed".to_owned(),
            Self::Untouched(1) => "untouched for a day".to_owned(),
            Self::Untouched(days) => format!("untouched for {days} days"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DAY_MS, DAYS, Looked, Run, Why, offered};

    const NOW: u64 = 100 * DAY_MS;

    fn looked(run: Run, days_ago: u64, space_closed: bool) -> Looked {
        Looked {
            archived: false,
            pinned: false,
            run,
            changed: NOW - days_ago * DAY_MS,
            space_closed,
        }
    }

    #[test]
    fn stopped_and_failed_sessions_of_closed_spaces_and_old_stopped_ones_are_offered() {
        let at = |session| offered(&session, NOW, DAYS);
        assert_eq!(at(looked(Run::Stopped, 0, true)), Some(Why::SpaceClosed));
        assert_eq!(at(looked(Run::Failed, 0, true)), Some(Why::SpaceClosed));
        assert_eq!(at(looked(Run::Stopped, 7, false)), Some(Why::Untouched(7)));
        assert_eq!(at(looked(Run::Stopped, 6, false)), None);
        // A failed one in an open space is the person's to look at.
        assert_eq!(at(looked(Run::Failed, 30, false)), None);
        assert_eq!(
            offered(&looked(Run::Stopped, 2, false), NOW, 2),
            Some(Why::Untouched(2))
        );
    }

    #[test]
    fn running_archived_and_pinned_sessions_never_are() {
        let running = Run::Running { child: None };
        for run in [Run::Starting, running] {
            assert_eq!(offered(&looked(run, 30, true), NOW, DAYS), None);
        }
        let archived = Looked {
            archived: true,
            ..looked(Run::Stopped, 30, true)
        };
        let pinned = Looked {
            pinned: true,
            ..looked(Run::Stopped, 30, true)
        };
        assert_eq!(offered(&archived, NOW, DAYS), None);
        assert_eq!(offered(&pinned, NOW, DAYS), None);
        assert_eq!(Why::Untouched(1).said(), "untouched for a day");
        assert_eq!(Why::Untouched(9).said(), "untouched for 9 days");
    }
}
