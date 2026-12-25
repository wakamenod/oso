//! A notice's clock (ADR 0301, as amended): news from the background, said by `Editor::notice`,
//! goes from the echo area once the person has had it in sight for 5 s, under either `[ui]
//! messages`, or at the next key, whichever comes first. The line itself goes, as at a key, so
//! the frame, the control socket and the agent channel all say nothing then. It is in sight while
//! oso's window is in front and not hidden and no keys in progress show in its place; out of
//! sight it waits, and once back it has its whole while again.
//!
//! Must not depend on: the renderer or the window. The clock is told the time, so it is tested
//! with no clock.

use std::time::{Duration, Instant};

use oso_core::editor::Editor;

use super::App;
use super::done_word::LineClock;

/// How long a notice shows.
pub(super) const SHOWN: Duration = Duration::from_secs(5);

/// Notes at `now` whether the person has a notice in sight, `front` if they see oso's window, and
/// empties the echo area of one whose while is over.
fn tick(clock: &mut LineClock, editor: &mut Editor, front: bool, now: Instant) {
    let said = editor.notice_said().filter(|_| front);
    clock.see(said, now);
    if let Some(count) = said
        && clock.frame_due(now)
    {
        editor.notice_over(count);
    }
}

impl App {
    /// Before the loop waits, and before it looks whether the echo area changed, which asks for
    /// the frame.
    pub(super) fn notice_due(&mut self) {
        let front = self.window_seen_since().is_some();
        tick(&mut self.notice, &mut self.editor, front, Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn echo(editor: &Editor) -> String {
        let mut status = oso_core::editor::Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        status.echo
    }

    #[test]
    fn a_notice_goes_after_its_while_and_nothing_wakes_the_loop_without_one() {
        let start = Instant::now();
        let (mut clock, mut editor) = (LineClock::new(SHOWN), Editor::default());
        tick(&mut clock, &mut editor, true, start);
        assert_eq!(clock.next_wake(), None, "at rest");
        editor.notice("fix-login is done");
        tick(&mut clock, &mut editor, true, start);
        assert_eq!(clock.next_wake(), Some(start + ms(5000)));
        tick(&mut clock, &mut editor, true, start + ms(4900));
        assert_eq!(echo(&editor), "fix-login is done");
        tick(&mut clock, &mut editor, true, start + ms(5000));
        assert_eq!(echo(&editor), "");
        assert_eq!(clock.next_wake(), None);
        tick(&mut clock, &mut editor, true, start + ms(5001));
        assert_eq!(clock.next_wake(), None, "nor after it");
    }

    #[test]
    fn a_message_and_an_error_stay_with_no_wake() {
        let start = Instant::now();
        let (mut clock, mut editor) = (LineClock::new(SHOWN), Editor::default());
        for error in [false, true] {
            match error {
                true => editor.error("Cannot save"),
                false => editor.message("Wrote notes.txt"),
            }
            let said = echo(&editor);
            tick(&mut clock, &mut editor, true, start);
            assert_eq!(clock.next_wake(), None);
            tick(&mut clock, &mut editor, true, start + ms(60_000));
            assert_eq!(echo(&editor), said);
        }
    }

    #[test]
    fn a_notice_waits_while_out_of_sight_and_then_has_its_whole_while() {
        let start = Instant::now();
        let (mut clock, mut editor) = (LineClock::new(SHOWN), Editor::default());
        editor.notice("fix-login needs input");
        // The person is in another program.
        tick(&mut clock, &mut editor, false, start);
        assert_eq!(clock.next_wake(), None, "no wake while away");
        tick(&mut clock, &mut editor, false, start + ms(60_000));
        assert_eq!(echo(&editor), "fix-login needs input");
        tick(&mut clock, &mut editor, true, start + ms(60_000));
        assert_eq!(clock.next_wake(), Some(start + ms(65_000)));
        // Away again before it went, then keys in progress over it.
        tick(&mut clock, &mut editor, false, start + ms(63_000));
        editor.set_keys_in_progress("C-x-");
        tick(&mut clock, &mut editor, true, start + ms(64_000));
        assert_eq!(clock.next_wake(), None);
        editor.set_keys_in_progress("");
        tick(&mut clock, &mut editor, true, start + ms(66_000));
        assert_eq!(echo(&editor), "fix-login needs input");
        assert_eq!(clock.next_wake(), Some(start + ms(71_000)));
    }

    #[test]
    fn a_newer_notice_has_its_own_while() {
        let start = Instant::now();
        let (mut clock, mut editor) = (LineClock::new(SHOWN), Editor::default());
        editor.notice("fix-login is done");
        tick(&mut clock, &mut editor, true, start);
        editor.notice("fix-login is done");
        tick(&mut clock, &mut editor, true, start + ms(4000));
        tick(&mut clock, &mut editor, true, start + ms(5000));
        assert_eq!(echo(&editor), "fix-login is done");
        tick(&mut clock, &mut editor, true, start + ms(9000));
        assert_eq!(echo(&editor), "");
    }
}
