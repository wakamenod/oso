//! Done words and what is at point (ADR 0301, as amended): lines of the echo area said as
//! [`Editor::message`] and [`Editor::echo`] say theirs, of a kind the host draws otherwise under
//! `[ui] messages = "toast"`. A done word shows dim in the selected window's header, and not for
//! long; what is at point keeps its toast to the narrower width, as it is not oso's own words.
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.

use super::Editor;
use super::messages::Said;

impl Editor {
    /// As [`Editor::message`], for a done word: under `[ui] messages = "toast"` it shows dim in
    /// the selected window's header, and goes after 1.5 s or at the next key, whichever is first
    /// (ADR 0301, as amended). Everything else is as a message's: the echo area keeps it until
    /// the next key, `*Messages*`, the log, the control socket and the agent channel have it.
    ///
    /// A word may be said so only if all three hold, and in doubt it is a message:
    ///
    /// 1. It answers the person's own key at once; it is not news that comes later.
    /// 2. The command did exactly what it always does: no refusal, failure, limit or partial act.
    /// 3. Nothing is lost if it is never read: it names no key to press next and no choice, and
    ///    says nothing of secrets, trust, agents, saving or restarting.
    pub fn done(&mut self, text: impl Into<String>) {
        self.say(text.into(), true, Said::Done);
    }

    /// As [`Editor::done`], with no log line, as [`Editor::message_unlogged`].
    pub fn done_unlogged(&mut self, text: impl Into<String>) {
        self.say(text.into(), false, Said::Done);
    }

    /// As [`Editor::echo`], for a done word, such as `Quit`: it shows as [`Editor::done`]'s do,
    /// and follows the same rule.
    pub fn echo_done(&mut self, text: impl Into<String>) {
        self.echo_alone(text.into(), false, Said::Done);
    }

    /// As [`Editor::echo`], for what is at point, a diagnostic or a link's target: under toasts
    /// its toast keeps to the narrower width, as it is not oso's own words (ADR 0301, as
    /// amended).
    pub fn echo_at_point(&mut self, text: impl Into<String>) {
        self.echo_alone(text.into(), false, Said::AtPoint);
    }

    /// As [`Editor::echo_unless_news`], for what is at point, as [`Editor::echo_at_point`].
    pub fn echo_at_point_unless_news(&mut self, before: &str, text: impl Into<String>) {
        self.echo_kind_unless_news(before, text.into(), Said::AtPoint);
    }

    /// While the echo line is a done word, [`Editor::done`], which line of the echo area it
    /// is: the host shows it for a while from when this changes (ADR 0301, as amended).
    pub fn done_said(&self) -> Option<u64> {
        let echo = self.echo.line.as_ref()?;
        (self.echo_line_said(self.echo_text()) == Some(Said::Done)).then_some(echo.count)
    }
}
