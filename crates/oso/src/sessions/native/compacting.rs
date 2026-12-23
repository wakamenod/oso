//! Whether a native session's CLI compacts its conversation now, and since when (ADR 0165, "A
//! compaction under way"): its line at the transcript's end, and the modeline's word.
//!
//! Must not depend on: threads, the UI or the clock; the caller gives each instant.
//!
//! - `system/status` `compacting` starts it: the first one, as an automatic compaction says it
//!   again as its summary streams (2.1.346), and the start is the first's.
//! - It ends with the status that gives a `compact_result`, its boundary, the turn's `result`,
//!   or its process's end; a `compact_result` other than `success` says it failed. A
//!   `requesting` status ends nothing: the summary is a request of its own.
//! - The line says the whole seconds since the start, and is due again at the next one.

use std::time::{Duration, Instant};

use super::render::{Face, Rendered};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::turn::Status;

/// What the line says, after its mark.
const SAID: &str = " Compacting the conversation";
/// What a failed compaction leaves in the transcript, as a note of oso's.
pub const FAILED: &str = "Compacting the conversation failed.";

/// A compaction under way, if one is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Compacting {
    since: Option<Instant>,
}

/// What an event did to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    Nothing,
    Started,
    /// It ended, failed or not.
    Ended {
        failed: bool,
    },
}

impl Compacting {
    /// One under way since `since`, in a process that came over `oso-restart` (ADR 0281).
    pub fn carried(since: Instant) -> Self {
        Self { since: Some(since) }
    }

    /// Folds `event` in, `now` being when it came.
    pub fn event(&mut self, event: &Event, now: Instant) -> Moved {
        match event {
            Event::Status {
                status: Status::Compacting,
                ..
            } if self.since.is_none() => {
                self.since = Some(now);
                Moved::Started
            }
            Event::Status {
                status: Status::Compacted { ok },
                ..
            } => self.end(!ok),
            Event::Compacted(_) | Event::TurnEnded { .. } => self.end(false),
            _ => Moved::Nothing,
        }
    }

    /// Its process ended: no compaction goes on. Whether one did.
    pub fn ended(&mut self) -> bool {
        self.since.take().is_some()
    }

    /// Whether one is under way.
    pub fn under_way(&self) -> bool {
        self.since.is_some()
    }

    /// The whole seconds it took by `now`, while one is under way.
    pub fn seconds(&self, now: Instant) -> Option<u64> {
        self.since
            .map(|since| now.saturating_duration_since(since).as_secs())
    }

    /// When the line says another second, after `now`, while one is under way.
    pub fn due(&self, now: Instant) -> Option<Instant> {
        let since = self.since?;
        let next = self.seconds(now)?.saturating_add(1);
        Some(since + Duration::from_secs(next))
    }

    fn end(&mut self, failed: bool) -> Moved {
        match self.since.take() {
            Some(_) => Moved::Ended { failed },
            // A failure is said though no start was seen, as after a restart.
            None if failed => Moved::Ended { failed },
            None => Moved::Nothing,
        }
    }
}

/// The line of a compaction `seconds` long, after a blank line if `gap`: nothing for none.
pub fn line(seconds: Option<u64>, gap: bool) -> Rendered {
    let mut out = Rendered::default();
    let Some(seconds) = seconds else {
        return out;
    };
    if gap {
        out.put("\n", None);
    }
    out.put("…", Some(Face::Running));
    out.put(&format!("{SAID} · {seconds}s\n"), Some(Face::Dim));
    out
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Compacting, Moved, line};
    use crate::sessions::driver::claude::wire::parse;
    use crate::sessions::driver::event::Event;

    fn event(json: &str) -> Event {
        parse(json.as_bytes())
    }

    /// One carried over `oso-restart` (ADR 0281) is under way, and ends as any does.
    #[test]
    fn a_carried_compaction_is_under_way_and_ends() {
        let mut carried = Compacting::carried(Instant::now());
        assert!(carried.under_way());
        let ended = carried.event(&event(SUCCESS), Instant::now());
        assert_eq!(ended, Moved::Ended { failed: false });
        assert!(!carried.under_way());
    }

    const COMPACTING: &str = r#"{"type":"system","subtype":"status","status":"compacting"}"#;
    const SUCCESS: &str =
        r#"{"type":"system","subtype":"status","status":null,"compact_result":"success"}"#;
    const FAILURE: &str =
        r#"{"type":"system","subtype":"status","status":null,"compact_result":"failed"}"#;
    const BOUNDARY: &str = r#"{"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"auto","pre_tokens":9,"post_tokens":1}}"#;
    const REQUESTING: &str = r#"{"type":"system","subtype":"status","status":"requesting"}"#;

    #[test]
    fn a_compaction_runs_from_its_first_status_to_its_result() {
        let start = Instant::now();
        let mut compacting = Compacting::default();
        assert_eq!(compacting.event(&event(COMPACTING), start), Moved::Started);
        // Said again as the summary streams: the start stays the first's.
        let later = start + Duration::from_millis(2500);
        assert_eq!(compacting.event(&event(COMPACTING), later), Moved::Nothing);
        assert_eq!(compacting.event(&event(REQUESTING), later), Moved::Nothing);
        assert_eq!(compacting.seconds(later), Some(2));
        assert_eq!(compacting.due(later), Some(start + Duration::from_secs(3)));
        let ended = Moved::Ended { failed: false };
        assert_eq!(compacting.event(&event(SUCCESS), later), ended);
        assert!(!compacting.under_way());
        assert_eq!(
            (compacting.seconds(later), compacting.due(later)),
            (None, None)
        );
        // Its boundary, after the status, ends nothing more.
        assert_eq!(compacting.event(&event(BOUNDARY), later), Moved::Nothing);
    }

    #[test]
    fn a_boundary_a_result_or_the_process_end_one_too() {
        let now = Instant::now();
        let result = r#"{"type":"result","subtype":"success","is_error":false}"#;
        for end in [BOUNDARY, result] {
            let mut compacting = Compacting::default();
            compacting.event(&event(COMPACTING), now);
            let ended = Moved::Ended { failed: false };
            assert_eq!(compacting.event(&event(end), now), ended, "{end}");
        }
        let mut compacting = Compacting::default();
        assert!(!compacting.ended());
        compacting.event(&event(COMPACTING), now);
        assert!(compacting.ended());
        assert!(!compacting.under_way());
    }

    #[test]
    fn a_result_other_than_success_is_a_failure_even_unstarted() {
        let now = Instant::now();
        let mut compacting = Compacting::default();
        compacting.event(&event(COMPACTING), now);
        let failed = Moved::Ended { failed: true };
        assert_eq!(compacting.event(&event(FAILURE), now), failed);
        assert_eq!(Compacting::default().event(&event(FAILURE), now), failed);
        assert_eq!(
            Compacting::default().event(&event(SUCCESS), now),
            Moved::Nothing
        );
    }

    #[test]
    fn its_line_says_the_seconds_after_a_gap_if_one_is_due() {
        assert_eq!(line(None, true).text, "");
        let shown = line(Some(42), false);
        assert_eq!(shown.text, "… Compacting the conversation · 42s\n");
        assert_eq!(
            line(Some(0), true).text,
            "\n… Compacting the conversation · 0s\n"
        );
        // The mark is the one of what is under way, the words dim.
        let faces: Vec<_> = shown.faces.iter().map(|(_, face)| *face).collect();
        use crate::sessions::native::render::Face;
        assert_eq!(faces, [Face::Running, Face::Dim]);
    }
}
