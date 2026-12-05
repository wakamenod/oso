//! Which ends of the IME are oso's own turning it off, so that they do not count as the person
//! typing for the agent channel (ADR 0085, amended 2026-12-05).
//!
//! Must not depend on: the app's state or a window system; the app says when it turns the IME
//! off, what is reported, and whether it has the IME on.
//!
//! - Nothing the person does ends the IME while it is off, as the window system then reports
//!   nothing of the input method. An end the person causes, as by changing the input source
//!   while it is on, still counts.
//! - winit on X11 holds the report until the next X event, which can come after oso turned the
//!   IME on again, and sends one per turning off; macOS sends one only after a composition,
//!   which must also come before an end the person causes there. So each end pays one turning
//!   off, and a preedit or a commit pays them all, as the window system reports in order.

use oso_platform::window::ImeEvent;

/// How many of oso's turnings off of the IME may still be reported as its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Ends {
    owed: u32,
}

impl Ends {
    /// oso turned the IME off.
    pub(super) fn turned_off(&mut self) {
        self.owed = self.owed.saturating_add(1);
    }

    /// What of the person's typing `event` is, by its kind, if it is any, with the IME on or
    /// not (`allowed`): every preedit and commit, and an end that is not oso's own.
    pub(super) fn typed_by(self, event: &ImeEvent, allowed: bool) -> Option<&'static str> {
        match event {
            ImeEvent::Preedit(text, _) if text.is_empty() => Some("an empty preedit"),
            ImeEvent::Preedit(..) => Some("a preedit"),
            ImeEvent::Commit(_) => Some("a commit"),
            ImeEvent::Disabled => (allowed && self.owed == 0).then_some("the IME's end"),
        }
    }

    /// The window system reported `event`.
    pub(super) fn reported(&mut self, event: &ImeEvent) {
        self.owed = match event {
            ImeEvent::Disabled => self.owed.saturating_sub(1),
            ImeEvent::Preedit(..) | ImeEvent::Commit(_) => 0,
        };
    }
}

#[cfg(test)]
mod tests {
    use oso_platform::window::ImeEvent;

    use super::Ends;

    const END: ImeEvent = ImeEvent::Disabled;

    fn reports() -> [ImeEvent; 3] {
        [
            ImeEvent::Preedit("か".to_owned(), Some(0..3)),
            ImeEvent::Preedit(String::new(), None),
            ImeEvent::Commit("か".to_owned()),
        ]
    }

    #[test]
    fn osos_own_turning_the_ime_off_is_no_typing() {
        let mut ends = Ends::default();
        ends.turned_off();
        assert_eq!(ends.typed_by(&END, false), None, "while it is off");
        ends.reported(&END);
        assert_eq!(ends.typed_by(&END, false), None, "a second while off");
        assert_eq!(
            ends.typed_by(&END, true),
            Some("the IME's end"),
            "the person's"
        );
    }

    #[test]
    fn an_end_held_until_oso_turned_the_ime_on_again_is_osos_too() {
        let mut ends = Ends::default();
        // Off, on, off, on, as X11 then reports two ends at the next X event.
        ends.turned_off();
        ends.turned_off();
        for _ in 0..2 {
            assert_eq!(ends.typed_by(&END, true), None);
            ends.reported(&END);
        }
        assert_eq!(ends.typed_by(&END, true), Some("the IME's end"));
    }

    #[test]
    fn the_persons_reports_count_and_a_composition_pays_what_is_owed() {
        for report in reports() {
            let mut ends = Ends::default();
            // macOS reports no end of these: no composition came since the IME was on.
            ends.turned_off();
            ends.turned_off();
            assert!(ends.typed_by(&report, true).is_some());
            assert!(ends.typed_by(&report, false).is_some());
            ends.reported(&report);
            assert_eq!(ends.typed_by(&END, true), Some("the IME's end"));
        }
    }
}
