//! News from the background that comes while oso reads keys with words of its own in the echo area
//! (ADR 0063): a jump, a search or a replace with no card, and the letters of a page's or a
//! device's hints. It waits behind those words, as what comes behind keys in progress does, and shows once oso reads no
//! such keys, until the key after that. `*Messages*` and the log have it at once.
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.
//!
//! - News is what is said while no input is handled and no command runs. What answers a key shows at once.
//! - The hints are the host's, so their own words come outside both: a tell, or nothing.
//! - What ends such a state says, such as `No such candidate`, does not replace news that waited, and a newer
//!   message does.
//! - A jump that a change ended reads no label: what says so shows at once, and no news waits for it.

use super::{Echo, Said};
use crate::editor::Editor;

impl Editor {
    /// Says whether the host reads the letters of a page's or a device's hints, whose line in the echo area
    /// is [`Editor::echo_as_tell`]'s. Told before what the hints say as they end.
    pub fn set_reads_letters(&mut self, reads: bool) {
        self.echo.letters = reads;
    }

    /// Says whether an input of the person's is being handled, and returns what was so before, to be put
    /// back: what is said meanwhile answers it, and is no news.
    pub fn set_answers_input(&mut self, answers: bool) -> bool {
        std::mem::replace(&mut self.echo.answers, answers)
    }

    /// Whether oso reads keys with words of its own in the echo area, for which news waits.
    fn reads_keys_there(&self) -> bool {
        let searches = self.isearch().is_some() || self.replace().is_some();
        self.echo.letters
            || self.jump().is_some_and(|jump| jump.ended.is_none())
            || (searches && self.search_card().is_none())
    }

    /// The echo area's line: the news that waited, once nothing holds it back.
    pub(in crate::editor) fn shown_echo(&self) -> Option<&Echo> {
        let news = (self.echo.news.as_ref()).filter(|_| !self.reads_keys_there());
        news.or(self.echo.line.as_ref())
    }

    /// Whether the echo area shows news that waited, which no key has followed yet.
    pub(super) fn news_is_shown(&self) -> bool {
        self.echo.news.is_some() && !self.reads_keys_there()
    }

    /// Puts `echo` in the echo area, or behind what oso says there as it reads keys.
    pub(super) fn take_echo(&mut self, echo: Echo) {
        let answers = self.echo.answers || self.in_command();
        let own = answers || echo.said == Said::Tell || echo.text.is_empty();
        if self.reads_keys_there() {
            if own {
                self.echo.line = Some(echo);
            } else {
                self.echo.news = Some(echo);
            }
        } else {
            self.echo.news = None;
            self.echo.line = Some(echo);
        }
    }

    /// Empties the echo area of what it shows; news that still waits stays.
    pub(in crate::editor) fn drop_shown_echo(&mut self) {
        if !self.reads_keys_there() {
            self.echo.news = None;
        }
        self.echo.line = None;
    }

    /// Empties the echo area if it still says `text`, for what said it was only until something
    /// ended, as anything said since is news.
    pub fn clear_echo_saying(&mut self, text: &str) {
        if self.shown_echo().is_some_and(|echo| echo.text == text) {
            self.drop_shown_echo();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::jump_tests::{editor, jump_for, line};
    use crate::editor::{Chose, Editor};

    const NEWS: &str = "marksman: not started";

    #[test]
    fn news_waits_behind_a_jump_and_shows_once_a_label_is_chosen() {
        let mut editor = editor("ab ab\nxx ab\n");
        jump_for(&mut editor, "ab");
        editor.message_unlogged(NEWS);
        assert_eq!(line(&editor), "Jump: ab");
        // The label's key empties the echo area first, as each key does.
        editor.clear_echo();
        assert_eq!(editor.jump_choose('s'), Ok(Chose::Jumped));
        assert_eq!(line(&editor), NEWS);
        editor.clear_echo();
        assert_eq!(line(&editor), "", "until the key after");
    }

    #[test]
    fn news_shows_once_a_jump_is_left_and_what_ended_it_does_not_cover_it() {
        for refused in [false, true] {
            let mut editor = editor("ab ab\n");
            jump_for(&mut editor, "ab");
            editor.notice(NEWS);
            assert_eq!(
                editor.notice_said(),
                None,
                "not in sight: its time has not begun"
            );
            editor.clear_echo();
            if refused {
                editor.jump_refuse();
            } else {
                editor.jump_end();
                editor.echo_done("Quit");
            }
            assert_eq!(line(&editor), NEWS);
            let count = editor.notice_said().unwrap();
            editor.notice_over(count);
            assert_eq!(line(&editor), "");
        }
    }

    #[test]
    fn what_a_command_says_in_a_jump_shows_at_once() {
        let mut editor = editor("ab ab\n");
        jump_for(&mut editor, "ab");
        editor.begin_command();
        editor.message("Cannot do that here");
        editor.end_command();
        assert_eq!(line(&editor), "Cannot do that here");
        editor.clear_echo();
        assert_eq!(line(&editor), "Jump: ab");
    }

    /// As the dispatcher answers a key that does nothing there.
    #[test]
    fn what_answers_a_key_outside_a_command_shows_at_once() {
        let mut editor = editor("ab ab\n");
        jump_for(&mut editor, "ab");
        assert!(!editor.set_answers_input(true));
        editor.echo("C-> does nothing here");
        assert!(editor.set_answers_input(false));
        assert_eq!(line(&editor), "C-> does nothing here");
        editor.message(NEWS);
        editor.clear_echo();
        assert_eq!(line(&editor), "Jump: ab", "the news still waits");
        editor.jump_end();
        assert_eq!(line(&editor), NEWS);
    }

    #[test]
    fn a_newer_message_takes_the_place_of_news_that_waits() {
        let mut editor = editor("ab ab\n");
        jump_for(&mut editor, "ab");
        editor.message_unlogged(NEWS);
        editor.message("Wrote notes.txt");
        editor.jump_end();
        assert_eq!(line(&editor), "Wrote notes.txt");
        editor.message(NEWS);
        assert_eq!(line(&editor), NEWS);
    }

    #[test]
    fn news_waits_behind_a_search_only_where_its_line_is_on_the_echo_row() {
        let mut editor = editor("one\n");
        editor.isearch_begin(false, false);
        editor.isearch_add("one");
        let own = line(&editor);
        assert!(own.contains("one"), "{own}");
        editor.message(NEWS);
        assert_eq!(line(&editor), own);
        // Under toasts the search has its card, and the message its toast.
        editor.set_toasts(true);
        assert!(editor.search_card().is_some());
        assert_eq!(line(&editor), NEWS);
    }

    #[test]
    fn news_waits_for_the_letters_of_hints() {
        let mut editor = editor("one\n");
        editor.set_reads_letters(true);
        editor.echo_as_tell("Hint: type a label");
        editor.message(NEWS);
        assert_eq!(line(&editor), "Hint: type a label");
        editor.clear_echo();
        editor.echo_as_tell("Hint: A");
        assert_eq!(line(&editor), "Hint: A");
        // The host's `nothing`, as it looks again, takes its own line away alone.
        editor.echo("");
        assert_eq!(line(&editor), "");
        editor.clear_echo();
        editor.set_reads_letters(false);
        editor.echo("");
        assert_eq!(line(&editor), NEWS);
        editor.clear_echo();
        assert_eq!(line(&editor), "");
    }

    #[test]
    fn news_is_kept_from_agents_once_it_shows_and_not_what_shows_before() {
        let mut editor = editor("ab ab\n");
        jump_for(&mut editor, "ab");
        editor.notice_withheld_text("make: ended");
        assert!(!editor.echo_withheld(), "the jump's line shows");
        editor.jump_end();
        assert_eq!(line(&editor), "make: ended");
        assert!(editor.echo_withheld());
    }

    #[test]
    fn what_waits_is_taken_out_and_put_back_with_the_line() {
        let mut editor: Editor = editor("ab ab\n");
        jump_for(&mut editor, "ab");
        editor.message(NEWS);
        let kept = editor.keep_echo();
        assert_eq!(editor.put_back_echo(kept), None);
        editor.jump_end();
        assert_eq!(line(&editor), NEWS);
    }

    #[test]
    fn with_nothing_read_news_shows_at_once() {
        let mut editor = editor("ab\n");
        editor.message_unlogged(NEWS);
        assert_eq!(line(&editor), NEWS);
        editor.clear_echo();
        assert_eq!(line(&editor), "");
    }
}
