//! Done words, notices and what is at point (ADR 0301, as amended): lines of the echo area said as
//! [`Editor::message`] and [`Editor::echo`] say theirs, of a kind the host draws otherwise under
//! `[ui] messages = "toast"`. A done word shows dim in the selected window's header, and not for
//! long; a notice looks as a message does, and goes by itself after a while under either
//! setting; what is at point keeps its toast to the narrower width, as it is not oso's own words.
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

    /// As [`Editor::message`], for a notice: news from the background, such as a session that is
    /// done. The host empties the echo area of it, with [`Editor::notice_over`], once the person
    /// has had it in sight for 5 s, or the next key does, whichever is first; `*Messages*` keeps it
    /// (ADR 0301, as amended).
    ///
    /// A line may be said so only if all three hold, and in doubt it is a message, which stays:
    ///
    /// 1. No key of the person's caused it: it is not the answer to one, however late, nor to
    ///    what they said to a question.
    /// 2. It says of no failure, refusal or loss. The one exception is the end of a run of a
    ///    project's build or tests ([`Editor::notice_withheld_text`]): the headers keep that it
    ///    failed in view until the person looks at its output (ADR 0361).
    /// 3. Nothing is lost if it goes unread: what the person must act on shows elsewhere too, as a
    ///    session that needs input does in `*Spaces*`, and it says nothing of secrets or trust, nor
    ///    that the person's text changed.
    pub fn notice(&mut self, text: impl Into<String>) {
        self.say(text.into(), true, Said::Notice);
    }

    /// Says how what the person started a while ago ended, as [`Editor::notice`] does, but in the
    /// echo area alone and withheld from the control socket and the agent channel, as
    /// [`Editor::echo_withheld_text`] is: the end of a run (ADR 0361), and what a session tells the person (ADR
    /// 0393), the exceptions to [`Editor::notice`]'s second rule: a header keeps both in view. Nothing else may be
    /// said so.
    pub fn notice_withheld_text(&mut self, text: impl Into<String>) {
        self.echo_alone(text.into(), true, Said::Notice);
    }

    /// While the echo line is a notice, [`Editor::notice`], which line of the echo area it is:
    /// `None` also while keys in progress show in its place.
    pub fn notice_said(&self) -> Option<u64> {
        self.said_as(Said::Notice)
    }

    /// Empties the echo area if its line is still the notice `count`, as
    /// [`Editor::notice_said`] gave it: its while is over.
    pub fn notice_over(&mut self, count: u64) {
        if self.notice_said() == Some(count) {
            self.drop_shown_echo();
        }
    }

    /// As [`Editor::echo`], for what is at point, a diagnostic or a link's target: under toasts
    /// its toast keeps to the narrower width, as it is not oso's own words (ADR 0301, as
    /// amended).
    pub fn echo_at_point(&mut self, text: impl Into<String>) {
        self.echo_alone(text.into(), false, Said::AtPoint);
    }

    /// As [`Editor::echo_unless_news`], for what is at point, as [`Editor::echo_at_point`].
    pub fn echo_at_point_unless_news(&mut self, before: &str, text: impl Into<String>) {
        self.echo_kind_unless_news(before, (text.into(), false), Said::AtPoint);
    }

    /// As [`Editor::echo_at_point_unless_news`], left out of what agents read, as
    /// [`Editor::echo_withheld_text`] is: why a breakpoint was not placed (ADR 0371).
    pub fn echo_withheld_at_point_unless_news(&mut self, before: &str, text: impl Into<String>) {
        self.echo_kind_unless_news(before, (text.into(), true), Said::AtPoint);
    }

    /// While the echo line is a done word, [`Editor::done`], which line of the echo area it
    /// is: the host shows it for a while from when this changes (ADR 0301, as amended).
    pub fn done_said(&self) -> Option<u64> {
        self.said_as(Said::Done)
    }

    /// Which line of the echo area its line is, while that was said as `said`.
    fn said_as(&self, said: Said) -> Option<u64> {
        let echo = self.shown_echo()?;
        (self.echo_line_said(self.echo_text()) == Some(said)).then_some(echo.count)
    }
}
