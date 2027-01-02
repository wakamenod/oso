//! The messages the editor keeps, the echo area's line and `*Messages*` (ADR 0053,
//! ADR 0063). Going to and from that buffer is `internal_places`'.
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.
//!
//! [`Editor::message`] reaches the echo area, `*Messages*` and the log. [`Editor::echo`]
//! reaches the echo area alone, for what must stay out of the other two. So does a
//! message from a command run around a buffer that may hold secrets, whatever the command
//! is, since what it says can depend on the text, and one from a command that took such a
//! buffer off the screen goes nowhere. The dispatcher marks where a command begins and ends.
//! [`Editor::note`] reaches `*Messages*` and the log, and not the echo area, for lines one
//! message sums up; around such a buffer it goes nowhere.
//!
//! What a command run in a prompt says goes in the prompt instead of the echo area, as
//! the person looks there (ADR 0072). The echo area keeps its text until the next key. What was echoed around such a buffer,
//! or a file not yet judged, goes when the window moves on. A file judged ordinary keeps
//! it until the next key, as no text of it had arrived. What arrives behind keys in
//! progress waits for them to end, since they show in its place. So does news while oso reads
//! keys with words of its own there, such as a jump's (`behind`).

use super::follow::Selected;
use super::{Editor, Isearch};
use crate::buffer::{BufferId, Replacement};

mod behind;

/// The name of the internal buffer that keeps every message.
pub(crate) const MESSAGES: &str = "*Messages*";

/// The messages the editor keeps, as Emacs's `message-log-max`.
const MAX_MESSAGES: usize = 1000;

/// The longest message, in bytes, and the longest row of `*Messages*`: room for what
/// a message says and the longest path most systems have. Messages say what happened
/// before they name a path, so that a cut takes the path's end. Nothing can make the
/// log or `*Messages*` grow faster than this.
const MAX_MESSAGE_BYTES: usize = 4096;

/// What ends a text that was cut.
pub(super) const CUT: char = '…';

/// A message as the log and `*Messages*` show it: control and non-printable
/// characters are escaped, so that a name in it cannot move a terminal's cursor,
/// reorder the line, or add a line of its own. Quotes and backslashes stay as they
/// are, and so does a full-width space, which ordinary Japanese file names hold and which
/// looks like what it is. A no-break space stays escaped, as nothing tells it from a space.
fn log_text(text: &str) -> String {
    const AS_THEY_ARE: [char; 4] = ['\'', '"', '\\', '\u{3000}'];
    let mut shown = String::with_capacity(text.len());
    for part in text.split_inclusive(AS_THEY_ARE) {
        let (body, last) = match part.chars().next_back() {
            Some(last) if AS_THEY_ARE.contains(&last) => {
                (&part[..part.len() - last.len_utf8()], Some(last))
            }
            _ => (part, None),
        };
        shown.extend(body.escape_debug());
        shown.extend(last);
    }
    shown
}

/// `text`, cut to [`MAX_MESSAGE_BYTES`] on a character boundary.
fn capped(mut text: String) -> String {
    if text.len() > MAX_MESSAGE_BYTES {
        let end = text.floor_char_boundary(MAX_MESSAGE_BYTES - CUT.len_utf8());
        text.truncate(end);
        text.push(CUT);
    }
    text
}

/// The echo area's line, until the next key.
pub(super) struct Echo {
    pub(super) text: String,
    /// It was said around a buffer that may hold secrets, or a file not yet judged, so it
    /// goes when the window moves on, for good.
    goes_with_the_window: bool,
    /// It was said around such a buffer or by a command that got a passphrase, so the control
    /// socket leaves it out.
    pub(super) withheld: bool,
    /// Which kind of line it is, for how the host draws it.
    said: Said,
    /// Which line of the echo area it is, counted from the first: the host tells a done word
    /// from the same word said again by it (ADR 0301, as amended).
    pub(super) count: u64,
}

/// The echo area: its line, until the next key, and how many it has had, for
/// [`Editor::done_said`].
#[derive(Default)]
pub(super) struct EchoArea {
    pub(super) line: Option<Echo>,
    /// News that waits until oso reads no keys with words of its own (`behind`).
    pub(super) news: Option<Echo>,
    /// The letters of a page's or a device's hints are read.
    letters: bool,
    /// An input of the person's is being handled, so what is said answers it.
    answers: bool,
    count: u64,
}

/// Which kind of line the echo area was given, for how the host draws it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Said {
    /// A message, as most are.
    Plain,
    /// It says that something failed, so the host draws it as an error (ADR 0301).
    Error,
    /// It says what is being typed, as keys in progress do, so a toast shows it in the keys
    /// tell (ADR 0323, Q4).
    Tell,
    /// A done word, [`Editor::done`]: under toasts it shows quietly, and not for long
    /// (ADR 0301, as amended).
    Done,
    /// News from the background that no key of the person's caused, [`Editor::notice`]: it goes
    /// by itself after a while (ADR 0301, as amended).
    Notice,
    /// What is at point, a diagnostic or a link's target, which comes from outside oso's own
    /// words: under toasts its toast keeps to the narrower width (ADR 0301, as amended).
    AtPoint,
}

/// `text` as a row of an internal buffer shows it, escaped as in [`log_text`], so that a name
/// from anywhere stays on one row and cannot reorder it.
pub fn row_text(text: &str) -> String {
    log_text(text)
}

/// How much of an internal buffer's rows [`Editor::add_row`] keeps.
#[derive(Clone, Copy, Debug)]
pub(super) enum Keep {
    /// At most this many rows.
    Rows(usize),
    /// At most this many bytes, whole rows.
    Bytes(usize),
}

impl Editor {
    /// Adds a message, for the echo area and `*Messages*`, and writes it to the
    /// log. Save completion and recovery offers arrive outside commands, so it
    /// is here and not on [`Ctx`](crate::command::Ctx). Messages reach the log and
    /// a client of the control socket: they must never quote buffer text (ADR 0028).
    /// A long one is cut, so what it says comes before any path it names.
    ///
    /// From a command run around a buffer that may hold secrets, this only reaches the
    /// echo area, or nothing if the command took that buffer off the screen, as what a
    /// command says can depend on the text. So does the agent channel's around a buffer
    /// withheld from it, and the channel does not read that echo.
    pub fn message(&mut self, text: impl Into<String>) {
        self.say(text.into(), true, Said::Plain);
    }

    /// As [`Editor::message`], for a message that says something went wrong, such as a save that
    /// failed: the echo area draws it as an error (ADR 0301). A refusal, as at the end of a buffer,
    /// and a mistyped key or input are messages. The control socket and the agent channel read it as
    /// any message.
    pub fn error(&mut self, text: impl Into<String>) {
        self.say(text.into(), true, Said::Error);
    }

    /// As [`Editor::message`], with no log line: for text that comes from outside oso, such as
    /// a language server's, which may quote what it read and must not reach the log
    /// (ADR 0138).
    pub fn message_unlogged(&mut self, text: impl Into<String>) {
        self.say(text.into(), false, Said::Plain);
    }

    pub(super) fn say(&mut self, text: String, logged: bool, said: Said) {
        if let Some(left_secret) = self.command_left_secret {
            if left_secret {
                return;
            }
            if self.shows_secret() || self.passphrase_command || self.agent_near_withheld() {
                self.set_echo_as(text, false, said);
                return;
            }
        }
        let text = capped(text);
        let shown = capped(log_text(&text));
        if logged {
            log::info!("{shown}");
        }
        self.put_echo(Echo {
            text,
            goes_with_the_window: false,
            withheld: false,
            said,
            count: 0,
        });
        // Last, so that the log and the echo area have it if this panics. Outside a command
        // that is a panic like any other: the hook writes the emergency copies, and the process
        // ends (ADR 0062). So nothing here may catch it. Inside one, the boundary catches it.
        self.add_to_messages_buffer(&shown);
    }

    /// Adds a message to `*Messages*` and the log, and not to the echo area: one of several
    /// that a single [`Editor::message`] sums up there, such as the problems in the
    /// configuration file (ADR 0108). Like a message, it must never quote buffer text. From a
    /// command run around a buffer that may hold secrets it goes nowhere, as a message would
    /// reach only the echo area.
    pub fn note(&mut self, text: impl Into<String>) {
        if let Some(left_secret) = self.command_left_secret
            && (left_secret
                || self.shows_secret()
                || self.passphrase_command
                || self.agent_near_withheld())
        {
            return;
        }
        let shown = capped(log_text(&capped(text.into())));
        log::info!("{shown}");
        self.add_to_messages_buffer(&shown);
    }

    /// As [`Editor::note`], with no log line: for a note that names what came from outside
    /// oso, such as a session's name taken from a Claude Code transcript (ADR 0145), which
    /// must not reach the log.
    pub fn note_unlogged(&mut self, text: impl Into<String>) {
        if let Some(left_secret) = self.command_left_secret
            && (left_secret
                || self.shows_secret()
                || self.passphrase_command
                || self.agent_near_withheld())
        {
            return;
        }
        let shown = capped(log_text(&capped(text.into())));
        self.add_to_messages_buffer(&shown);
    }

    /// Whether a command is running, between [`Editor::begin_command`] and
    /// [`Editor::end_command`].
    pub(super) fn in_command(&self) -> bool {
        self.command_left_secret.is_some()
    }

    /// Marks that a command begins. Until [`Editor::end_command`], what it says is
    /// held to what a buffer that may hold secrets allows.
    pub fn begin_command(&mut self) {
        self.command_left_secret = Some(false);
        // It may indent by what the buffer's text says, which may still be being read (ADR 0392).
        self.settle_indent(self.window().buffer());
        // What the command before changed of a dictation's span was not the person's, unless
        // it was seen to be (ADR 0175, step 3).
        self.dictation_command_begins();
        // A display's record that still waits for its buffer is settled (ADR 0245).
        self.settle_displays();
        // Layouts for `winner-undo`, one made between commands its own (ADR 0280).
        self.note_layout(false);
    }

    /// Marks that the command has ended, so that messages reach `*Messages*` and the log
    /// again, and the marks it pushed reach the global mark ring. What a panic leaves comes after this: it names only the command, and is
    /// a bug to find.
    pub fn end_command(&mut self) {
        self.command_left_secret = None;
        self.passphrase_command = false;
        // Where it pushed marks goes on the global mark ring (ADR 0190).
        self.note_pushed_marks();
        // A cursor it left inside a fold shows that fold (ADR 0229, 5).
        self.show_folds_at_cursors();
        // Org's markup hides again where the command edited, and shows as typed on the lines
        // that hold a cursor (ADR 0244, 3).
        self.conceal_after_command();
        // And a line that holds one shows no inlay hints (ADR 0369).
        self.hide_hints_at_cursors();
        self.note_layout(true);
    }

    /// Shows `text` in the echo area alone, for what must stay out of the log and
    /// `*Messages*`, such as keys the user typed (ADR 0056). Around a buffer that may hold
    /// secrets, it goes when the window moves on. A command that took one off the screen
    /// says nothing, and what waits behind keys in progress is not replaced by what
    /// they echo, such as "Quit", which says less.
    pub fn echo(&mut self, text: impl Into<String>) {
        self.echo_alone(text.into(), false, Said::Plain);
    }

    /// As [`Editor::echo`], for text that says what is being typed, as keys in progress do,
    /// such as a page's hint letters: under toasts it shows in the keys tell (ADR 0323, Q4).
    pub fn echo_as_tell(&mut self, text: impl Into<String>) {
        self.echo_alone(text.into(), false, Said::Tell);
    }

    /// [`Editor::echo_as_tell`], kept from the control socket and the agent channel, as
    /// [`Editor::echo_withheld_text`]'s is: such as the letters typed at a device's hints (ADR 0357).
    pub fn echo_as_withheld_tell(&mut self, text: impl Into<String>) {
        self.echo_alone(text.into(), true, Said::Tell);
    }

    /// Shows `text` in the echo area alone, as [`Editor::echo`] does, and leaves it out of
    /// what the control socket and the agent channel read: for text out of a buffer withheld
    /// from agents, such as a native session's recap (ADR 0165).
    pub fn echo_withheld_text(&mut self, text: impl Into<String>) {
        self.echo_alone(text.into(), true, Said::Plain);
    }

    /// [`Editor::echo`]'s rule, the echo `withheld` from the socket whatever it is around,
    /// `said` the kind of line it is.
    pub(super) fn echo_alone(&mut self, text: String, withheld: bool, said: Said) {
        let keys = !self.keys_in_progress.is_empty() && self.shown_echo().is_some();
        let waiting = keys || self.news_is_shown();
        if !waiting && self.command_left_secret != Some(true) {
            self.set_echo_as(text, withheld, said);
        }
    }

    fn set_echo_as(&mut self, text: String, withheld: bool, said: Said) {
        let secret = self.shows_secret() || self.passphrase_command;
        self.put_echo(Echo {
            text: capped(text),
            goes_with_the_window: self.shows_secret(),
            withheld: withheld || secret || self.agent_near_withheld(),
            said,
            count: 0,
        });
    }

    /// Whether the agent channel runs a command while a buffer withheld from it is shown
    /// (ADR 0121). What that command says can depend on the text, as with a secret's, so it
    /// reaches only the echo area, which the channel does not read. The person's commands
    /// say what they say.
    fn agent_near_withheld(&self) -> bool {
        self.runs_for_agent()
            && self
                .windows
                .iter()
                .any(|window| self.shown(window).withheld_from_agents())
    }

    /// Whether the echo area's line was said by a command that got a passphrase, so the
    /// control socket leaves it out (ADR 0072).
    pub fn echo_withheld(&self) -> bool {
        self.shown_echo().is_some_and(|echo| echo.withheld)
    }

    /// Shows `echo` in the echo area, or in the innermost prompt if a command run there said
    /// it, where the person is looking (ADR 0072).
    fn put_echo(&mut self, echo: Echo) {
        if self.message_goes_in_prompt() {
            self.say_in_prompt(echo.text, echo.withheld);
        } else {
            self.echo.count += 1;
            let count = self.echo.count;
            self.take_echo(Echo { count, ..echo });
        }
    }

    /// Echoes `text` if the echo area is empty or still says `before`, so that a line that says
    /// how far something has come never covers news: a long run's time (ADR 0127).
    pub fn echo_unless_news(&mut self, before: &str, text: impl Into<String>) {
        self.echo_kind_unless_news(before, (text.into(), false), Said::Plain);
    }

    /// [`Self::echo_unless_news`] of a text, `withheld` from agents or not, as a line of the kind `said`.
    pub(super) fn echo_kind_unless_news(
        &mut self,
        before: &str,
        (text, withheld): (String, bool),
        said: Said,
    ) {
        let quiet = self.shown_echo().is_none_or(|echo| echo.text == before);
        if quiet && self.keys_in_progress.is_empty() && self.prompts.is_empty() {
            self.echo_alone(text, withheld, said);
        }
    }

    /// Empties the echo area, as the next key does in Emacs. While keys are in progress they
    /// show in its place, and what is there came after the key that began them and has not
    /// been seen, so it stays for when they end.
    pub fn clear_echo(&mut self) {
        if self.keys_in_progress.is_empty() {
            self.drop_shown_echo();
        }
        self.clear_prompt_message();
    }

    /// A window is about to stop showing its buffer: what was echoed around one that may hold
    /// secrets goes, and does not come back with the next such buffer, and a command
    /// running then has left it.
    pub(super) fn window_moves_on(&mut self) {
        for line in [&mut self.echo.line, &mut self.echo.news] {
            line.take_if(|echo| echo.goes_with_the_window);
        }
        if self.command_left_secret.is_some() && self.shows_secret() {
            self.command_left_secret = Some(true);
        }
    }

    /// Sets the keys in progress, a prefix argument and a prefix key, which the echo
    /// area shows ahead of anything else until they are empty again.
    pub fn set_keys_in_progress(&mut self, keys: &str) {
        self.keys_in_progress.clear();
        self.keys_in_progress.push_str(keys);
        if keys.is_empty() {
            self.keys_withheld = false;
        } else {
            self.note_secret_shown();
        }
    }

    /// Whether the keys in progress were typed, or stayed, while a buffer that may hold
    /// secrets was shown, so the control socket leaves them out until they end.
    pub fn keys_withheld(&self) -> bool {
        self.keys_withheld
    }

    /// Whether any window shows a buffer that may hold secrets (ADR 0044).
    pub fn shows_secret(&self) -> bool {
        self.windows
            .iter()
            .any(|window| self.shown(window).is_secret())
    }

    /// If a buffer that may hold secrets is shown, the keys in progress, the composition and
    /// the open prompts were around it: the control socket leaves them out, the keys and the
    /// composition until they end, and no answer of those prompts enters a history. Called
    /// before and after a window changes what it shows, when a shown buffer's verdict changes,
    /// and as keys and a composition come.
    pub(super) fn note_secret_shown(&mut self) {
        if self.shows_secret() {
            self.keys_withheld |= !self.keys_in_progress.is_empty();
            self.preedit_withheld |= self.preedit.is_some();
            for prompt in &mut self.prompts {
                prompt.around_secret = true;
            }
            if let Some(isearch) = &mut self.isearch {
                isearch.note_secret();
            }
            self.replace_note_secret();
            if let Some(jump) = &mut self.jump {
                jump.around_secret = true;
            }
        }
    }

    /// Whether anything the control socket would show was around a buffer that may hold
    /// secrets, as [`Editor::keys_withheld`], [`Editor::preedit_withheld`] and
    /// [`Prompt::around_secret`](crate::minibuffer::Prompt::around_secret) and a jump's
    /// [`Jump::around_secret`](crate::jump::Jump::around_secret) say, so that a picture of the
    /// screen is refused too.
    pub fn around_secret(&self) -> bool {
        self.keys_withheld
            || self.preedit_withheld
            || self.prompts.iter().any(|prompt| prompt.around_secret)
            || self.isearch.as_ref().is_some_and(Isearch::around_secret)
            || self.replace().is_some_and(super::Replace::around_secret)
            || self
                .jump
                .as_ref()
                .is_some_and(crate::jump::Jump::around_secret)
    }

    /// Whether the echo area shows keys in progress: a prefix key or argument being typed.
    pub fn shows_keys_in_progress(&self) -> bool {
        !self.keys_in_progress.is_empty()
    }

    /// What the echo area shows.
    pub(super) fn echo_text(&self) -> &str {
        if !self.keys_in_progress.is_empty() {
            return &self.keys_in_progress;
        }
        self.shown_echo().map_or("", |echo| &echo.text)
    }

    /// Whether `line`, what the echo row says, is a message that says something failed
    /// (ADR 0301): not keys in progress, nor an undo's progress, a jump's or isearch's line
    /// shown in its place.
    pub(super) fn echo_line_is_error(&self, line: &str) -> bool {
        self.echo_line_said(line) == Some(Said::Error)
    }

    /// The kind of line `line`, what the echo row says, was said as, while it is a message as
    /// [`Editor::echo_line_is_message`] says.
    pub(super) fn echo_line_said(&self, line: &str) -> Option<Said> {
        (self.echo_line_is_message(line))
            .then(|| self.shown_echo().map(|echo| echo.said))
            .flatten()
    }

    /// Whether `line`, what the echo row says, is a message (ADR 0301): not empty, and not keys
    /// in progress, an undo's progress, a jump's or isearch's line shown in its place.
    pub(super) fn echo_line_is_message(&self, line: &str) -> bool {
        !line.is_empty()
            && self.keys_in_progress.is_empty()
            && self
                .shown_echo()
                .is_some_and(|echo| echo.text == line && echo.said != Said::Tell)
    }

    /// Whether the echo line is a message said as a tell, [`Editor::echo_as_tell`].
    pub(super) fn echo_said_as_tell(&self) -> bool {
        self.keys_in_progress.is_empty()
            && self
                .shown_echo()
                .is_some_and(|echo| echo.said == Said::Tell)
    }

    /// The internal buffer that keeps every message, one per row, oldest first, as the
    /// log shows them.
    pub fn messages_buffer(&self) -> BufferId {
        self.messages_buffer
    }

    /// Adds a row to `*Messages*`, and takes the oldest one out once it holds
    /// [`MAX_MESSAGES`]. The text has no line break, as [`log_text`] escapes them, so each
    /// message is one row. Cursors at the end stay at the end, and the view follows the
    /// selected window's.
    fn add_to_messages_buffer(&mut self, shown: &str) {
        self.add_row(self.messages_buffer, shown, Keep::Rows(MAX_MESSAGES));
    }

    /// Adds `row`, which has no line break, to the internal buffer `id`, and takes the oldest
    /// rows out past what `keep` says. Cursors at the end stay at the end, and the view
    /// follows the selected window's.
    pub(super) fn add_row(&mut self, id: BufferId, row: &str, keep: Keep) {
        self.add_rows(id, &format!("{row}\n"), keep);
    }

    /// Adds `rows`, whole rows each ending in a line break, to the internal buffer `id` in
    /// one edit, as [`Editor::add_row`] adds one. With [`Keep::Bytes`], rows more than it
    /// keeps leave only their last whole rows, and the buffer's go.
    pub(super) fn add_rows(&mut self, id: BufferId, rows: &str, keep: Keep) {
        let Some(buffer) = self.buffer(id) else {
            return;
        };
        let line = match keep {
            Keep::Bytes(max) if rows.len() > max => {
                let from = rows.len() - max;
                let start = rows[from..]
                    .find('\n')
                    .map_or(rows.len(), |at| from + at + 1);
                &rows[start..]
            }
            _ => rows,
        };
        let text = buffer.text();
        let end = text.len();
        let oldest = match keep {
            // The last line is the empty one after the newest row.
            Keep::Rows(max) if text.line_count() > max => text.line_start(1),
            Keep::Rows(_) => 0,
            Keep::Bytes(max) if end + line.len() > max => {
                // Whole rows go, up to the one the bound falls in.
                let cut = (end + line.len() - max).min(end);
                text.line_start(text.offset_to_point(cut).row + 1).min(end)
            }
            Keep::Bytes(_) => 0,
        };
        self.trim_and_append(id, oldest, line);
    }

    /// Takes the internal buffer `id`'s text before `oldest` out, and adds `text` at its end, as
    /// one edit with no undo. Cursors at the end stay at the end, and the view follows the
    /// selected window's.
    pub(super) fn trim_and_append(&mut self, id: BufferId, oldest: usize, text: &str) {
        let Some(buffer) = self.buffer(id) else {
            return;
        };
        let end = buffer.text().len();
        let edits = [
            Replacement {
                range: 0..oldest.min(end),
                text: "",
            },
            Replacement {
                range: end..end,
                text,
            },
        ];
        let Some(staged) = buffer.stage_internal(&edits) else {
            return;
        };
        let moved = self.moved_selections(
            id,
            &staged.display(),
            staged.steps(),
            staged.changed(),
            Selected::Logged,
        );
        let views = self.moved_views(id, &staged.drawn(), staged.steps(), staged.rewrap());
        // Nothing past this point can panic part way.
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.commit_internal(staged);
        }
        for (index, set) in moved {
            self.windows[index].selections = set;
        }
        self.commit_views(id, views);
        if self.window().buffer() == id {
            self.follow_cursor();
        }
        self.wrap_views_on(id);
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_buffers::secret_buffer;
    use super::*;
    use crate::buffer::{Buffer, EditError, ReadOnly};
    use crate::editor::{MESSAGES, Status};
    use crate::selection::{Goal, Selection, SelectionSet};
    use crate::window::{Scroll, ViewSize};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;

    fn messages_text(editor: &Editor) -> String {
        let id = editor.messages_buffer;
        editor.buffer(id).unwrap().text().to_string()
    }

    fn echo(editor: &Editor) -> &str {
        editor.echo_text()
    }

    /// An editor showing a file that may hold secrets.
    fn on_a_secret() -> Editor {
        Editor::with_buffer(secret_buffer())
    }

    /// The echo row's line and whether it is drawn as an error (ADR 0301).
    fn shown(editor: &Editor) -> (String, bool) {
        let mut status = Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        (status.echo, status.echo_error)
    }

    /// Whether the echo row's line is a message and whether it is a tell (ADR 0301, B2).
    fn kinds(editor: &Editor) -> (bool, bool) {
        let mut status = Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        (status.echo_is_message(), status.echo_is_tell())
    }

    /// Whether the echo row's line is a done word and whether it is what is at point (ADR 0301,
    /// as amended).
    fn done_or_at_point(editor: &Editor) -> (bool, bool) {
        let mut status = Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        (status.echo_is_done(), status.echo_is_at_point())
    }

    #[test]
    fn a_done_word_is_a_message_said_quietly_and_counted_each_time() {
        let mut editor = Editor::default();
        editor.done("Mark set");
        assert_eq!(done_or_at_point(&editor), (true, false));
        assert_eq!(kinds(&editor), (true, false), "a message");
        assert!(
            messages_text(&editor).contains("Mark set"),
            "kept as a message"
        );
        let first = editor.done_said().unwrap();
        editor.done("Mark set");
        let second = editor.done_said().unwrap();
        assert!(second > first, "said again, it is told apart");
        editor.echo_done("Quit");
        assert_eq!(done_or_at_point(&editor), (true, false));
        assert!(!messages_text(&editor).contains("Quit"), "echoed only");
        // Keys in progress show in its place, and it is none then.
        editor.set_keys_in_progress("C-x-");
        assert_eq!(editor.done_said(), None);
        assert_eq!(done_or_at_point(&editor), (false, false));
        editor.set_keys_in_progress("");
        editor.message("Mark set");
        assert_eq!(editor.done_said(), None, "a message is no done word");
        editor.echo_at_point("server: unused");
        assert_eq!(done_or_at_point(&editor), (false, true));
        editor.clear_echo();
        assert_eq!(editor.done_said(), None);
        assert_eq!(done_or_at_point(&editor), (false, false));
    }

    #[test]
    fn a_notice_is_a_message_that_goes_once_it_is_over() {
        let mut editor = Editor::default();
        editor.notice("fix-login is done");
        assert_eq!(kinds(&editor), (true, false), "a message, no error");
        assert_eq!(done_or_at_point(&editor), (false, false));
        assert_eq!(editor.done_said(), None);
        let first = editor.notice_said().unwrap();
        // Keys in progress show in its place: it is not in sight, and stays for when they end.
        editor.set_keys_in_progress("C-x-");
        assert_eq!(editor.notice_said(), None);
        editor.notice_over(first);
        editor.set_keys_in_progress("");
        assert_eq!(editor.notice_said(), Some(first));
        // An older one's end takes no newer line away.
        editor.notice("fix-login needs input");
        let second = editor.notice_said().unwrap();
        editor.notice_over(first);
        assert_eq!(editor.notice_said(), Some(second));
        editor.notice_over(second);
        assert_eq!(editor.echo_text(), "");
        let kept = messages_text(&editor);
        assert!(kept.contains("fix-login is done") && kept.contains("fix-login needs input"));
        // What answers a key, and an error, are none.
        editor.message("Wrote notes.txt");
        assert_eq!(editor.notice_said(), None);
        editor.notice_over(second);
        assert_eq!(editor.echo_text(), "Wrote notes.txt");
        editor.error("Cannot save");
        assert_eq!(editor.notice_said(), None);
        editor.notice("fix-login is done");
        editor.clear_echo();
        assert_eq!(editor.echo_text(), "", "the next key empties it too");
    }

    #[test]
    fn what_is_at_point_waits_for_news_as_any_echo() {
        let mut editor = Editor::default();
        editor.done("Mark set");
        editor.echo_at_point_unless_news("", "server: unused");
        assert_eq!(echo(&editor), "Mark set", "news stays");
        editor.clear_echo();
        editor.echo_at_point_unless_news("", "server: unused");
        assert_eq!(done_or_at_point(&editor), (false, true));
    }

    #[test]
    fn a_message_said_as_a_tell_is_a_tell() {
        let mut editor = Editor::default();
        editor.echo_as_tell("Hint: AB");
        assert_eq!(kinds(&editor), (false, true));
        editor.echo("Saved");
        assert_eq!(kinds(&editor), (true, false));
    }

    #[test]
    fn keys_in_progress_are_a_tell_and_a_message_and_a_search_are_not() {
        let mut editor = Editor::with_buffer(crate::buffer::Buffer::from_text("a.txt", "one"));
        assert_eq!(kinds(&editor), (false, false), "nothing");
        editor.message("Mark set");
        assert_eq!(kinds(&editor), (true, false));
        editor.set_keys_in_progress("C-x-");
        assert_eq!(kinds(&editor), (false, true), "over the message");
        editor.set_keys_in_progress("");
        editor.clear_echo();
        editor.isearch_begin(false, false);
        editor.isearch_add("one");
        assert_eq!(kinds(&editor), (false, false), "isearch's line");
    }

    #[test]
    fn an_error_is_drawn_as_one_until_the_next_key_and_a_message_is_not() {
        let mut editor = Editor::default();
        editor.error("Search failed");
        assert_eq!(shown(&editor), ("Search failed".into(), true));
        assert!(
            messages_text(&editor).contains("Search failed"),
            "logged as a message"
        );
        editor.clear_echo();
        assert_eq!(shown(&editor), (String::new(), false));
        editor.message("Mark set");
        assert_eq!(shown(&editor), ("Mark set".into(), false));
        editor.error("No such file");
        assert_eq!(shown(&editor), ("No such file".into(), true));
        editor.echo("plain");
        assert_eq!(shown(&editor), ("plain".into(), false));
        // Keys in progress show in its place, and are no error; it comes back once they end.
        editor.error("Not saved");
        editor.set_keys_in_progress("C-x-");
        assert_eq!(shown(&editor), ("C-x-".into(), false));
        editor.set_keys_in_progress("");
        assert_eq!(shown(&editor), ("Not saved".into(), true));
        // Taken out and put back, it is still one.
        let kept = editor.keep_echo();
        editor.put_back_echo(kept);
        assert!(shown(&editor).1);
    }

    #[test]
    fn a_kept_echo_comes_back_and_what_was_said_meanwhile_is_given_unless_withheld() {
        let mut editor = Editor::default();
        editor.echo("the person's line");
        let kept = editor.keep_echo();
        assert_eq!(echo(&editor), "");
        editor.message("Mark set");
        let said = editor.put_back_echo(kept);
        assert_eq!(said.as_deref(), Some("Mark set"));
        assert_eq!(echo(&editor), "the person's line");
        // Nothing said meanwhile; and a withheld line is not given.
        let kept = editor.keep_echo();
        assert_eq!(editor.put_back_echo(kept), None);
        let kept = editor.keep_echo();
        editor.echo_withheld_text("a recap");
        assert_eq!(editor.put_back_echo(kept), None);
        assert_eq!(echo(&editor), "the person's line");
    }

    #[test]
    fn the_log_shows_control_characters_as_escapes() {
        let shown = log_text("a\u{1b}[2J\u{9b}\u{202e}\n日本語e\u{301}");
        assert_eq!(shown, "a\\u{1b}[2J\\u{9b}\\u{202e}\\n日本語e\u{301}");
    }

    #[test]
    fn the_log_leaves_quotes_and_backslashes_alone() {
        let message = r#"Can't open "a\b.txt" 'x'\"#;
        assert_eq!(log_text(message), message);
        assert_eq!(log_text("'\u{1b}'"), "'\\u{1b}'");
        assert_eq!(log_text(""), "");
    }

    #[test]
    fn the_log_keeps_a_full_width_space_and_escapes_what_can_hide() {
        assert_eq!(log_text("メモ\u{3000}2.txt"), "メモ\u{3000}2.txt");
        assert_eq!(log_text("\u{3000}"), "\u{3000}");
        assert_eq!(
            log_text("a\u{a0}b"),
            "a\\u{a0}b",
            "a no-break space looks like a space"
        );
        assert_eq!(log_text("a\u{3000}\n\u{202e}"), "a\u{3000}\\n\\u{202e}");
    }

    #[test]
    fn a_full_width_space_stays_in_one_row_of_messages() {
        let mut editor = Editor::default();
        editor.message("Wrote メモ\u{3000}2.txt");
        editor.message("Wrote a\u{3000}\nb");
        assert_eq!(
            messages_text(&editor),
            "Wrote メモ\u{3000}2.txt\nWrote a\u{3000}\\nb\n"
        );
    }

    #[test]
    fn every_message_is_a_row_of_messages() {
        let mut editor = Editor::default();
        editor.message("Saved");
        editor.message("cannot open a\nb\u{202e}c");
        assert_eq!(
            messages_text(&editor),
            "Saved\ncannot open a\\nb\\u{202e}c\n"
        );
        let id = editor.messages_buffer;
        let buffer = editor.buffer(id).unwrap();
        assert_eq!(buffer.name(), MESSAGES);
        assert_eq!(buffer.display().row_count(), 3);
        assert!(
            !buffer.display().has_bidi_controls(),
            "a name's are escaped"
        );
        assert_eq!(
            echo(&editor),
            "cannot open a\nb\u{202e}c",
            "the echo area escapes them as it draws"
        );
    }

    #[test]
    fn a_note_from_a_command_around_a_secret_goes_nowhere() {
        let mut editor = on_a_secret();
        let before = messages_text(&editor);
        editor.begin_command();
        editor.note("about the secret");
        editor.end_command();
        assert_eq!(messages_text(&editor), before);
        assert_eq!(echo(&editor), "");
    }

    #[test]
    fn a_note_goes_to_the_messages_buffer_and_not_the_echo_area() {
        let mut editor = Editor::default();
        editor.message("first");
        editor.note("a\u{202e}b");
        assert_eq!(echo(&editor), "first");
        assert_eq!(
            messages_text(&editor),
            "first\na\\u{202e}b\n",
            "escaped as a message is"
        );
    }

    /// What a configuration load with problems writes on the UI thread, 22 notes and one
    /// message into a full `*Messages*`, stays well under a millisecond (ADR 0110). Run it by
    /// hand in release: `cargo test --release -p oso-core notes_of_a -- --ignored`.
    #[test]
    #[ignore = "a timing to read, run by hand in release"]
    fn notes_of_a_configuration_load_take_well_under_a_millisecond() {
        use std::time::{Duration, Instant};
        let mut editor = Editor::default();
        for index in 0..MAX_MESSAGES {
            editor.message(format!("{index}"));
        }
        let problem = format!(
            "config.toml:3:11: \"C-c x\": no command is named \"{}\"",
            "x".repeat(80)
        );
        let mut best = Duration::MAX;
        for _ in 0..20 {
            let start = Instant::now();
            for _ in 0..22 {
                editor.note(problem.as_str());
            }
            editor.message("Configuration: 22 problems, see *Messages*");
            best = best.min(start.elapsed());
        }
        // A debug build is several times slower; the budget is a release build's.
        assert!(
            cfg!(debug_assertions) || best.as_micros() < 1000,
            "22 notes and a message in {best:?}"
        );
    }

    #[test]
    fn the_messages_buffer_keeps_as_many_rows_as_there_are_messages() {
        let mut editor = Editor::default();
        for index in 0..MAX_MESSAGES + 3 {
            editor.message(format!("{index}"));
        }
        let text = messages_text(&editor);
        assert_eq!(text.lines().count(), MAX_MESSAGES);
        assert_eq!(text.lines().next(), Some("3"));
        assert_eq!(text.lines().last(), Some("1002"));
    }

    #[test]
    fn an_internal_buffer_is_nobodys_work() {
        let mut editor = Editor::default();
        editor.message("Saved");
        assert_eq!(editor.buffers().count(), 1, "only *scratch*");
        let id = editor.messages_buffer;
        let buffer = editor.buffer(id).unwrap();
        assert!(buffer.is_internal());
        assert!(!buffer.is_modified());
        assert_eq!(buffer.read_only(), Some(ReadOnly::Internal));
        assert_eq!(editor.confirm_exit(false), Ok(()));
    }

    #[test]
    fn a_key_cannot_edit_it_or_undo_it_or_kill_it() {
        let mut editor = Editor::default();
        editor.message("Saved");
        let id = editor.messages_buffer;
        let edit = Replacement {
            range: 0..0,
            text: "x",
        };
        assert_eq!(
            editor.apply_edits(id, &[edit]),
            Err(EditError::ReadOnly(ReadOnly::Internal))
        );
        editor.toggle_messages();
        assert_eq!(editor.undo(), Err(EditError::ReadOnly(ReadOnly::Internal)));
        editor.kill_buffer(id);
        assert_eq!(messages_text(&editor), "Saved\n", "it stays");
        assert_eq!(editor.window().buffer(), id);
    }

    #[test]
    fn a_window_that_shows_it_follows_a_new_message_or_stays_where_it_was() {
        let mut editor = Editor::default();
        editor.message("one");
        editor.toggle_messages();
        assert_eq!(editor.window().selections.primary().cursor, 4);
        editor.message("two");
        assert_eq!(editor.window().selections.primary().cursor, 8);
        editor.current_mut().0.selections = SelectionSet::new(1);
        editor.message("three");
        assert_eq!(editor.window().selections.primary().cursor, 1);
    }

    #[test]
    fn an_echo_stays_out_of_the_messages() {
        let mut editor = Editor::default();
        editor.echo("C-x a is undefined");
        assert_eq!(echo(&editor), "C-x a is undefined");
        assert_eq!(messages_text(&editor), "");
        editor.clear_echo();
        assert_eq!(echo(&editor), "");
    }

    #[test]
    fn what_was_echoed_around_a_secret_goes_for_good_when_the_window_moves_on() {
        let mut editor = on_a_secret();
        let secret = editor.window().buffer();
        editor.echo("Said around it");
        assert_eq!(
            echo(&editor),
            "Said around it",
            "for the person at the screen"
        );
        let other = editor.add_buffer(Buffer::new("other"));
        editor.show(other);
        assert_eq!(echo(&editor), "", "with the secret out of view");
        editor.show(secret);
        assert_eq!(echo(&editor), "", "it does not come back");
    }

    #[test]
    fn what_was_echoed_around_a_secret_goes_with_a_killed_buffer() {
        let mut editor = on_a_secret();
        let secret = editor.window().buffer();
        editor.echo("Said around it");
        editor.kill_buffer(secret);
        assert_eq!(echo(&editor), "");
    }

    #[test]
    fn a_message_from_a_command_around_a_secret_stays_in_the_echo_area() {
        let mut editor = on_a_secret();
        editor.begin_command();
        editor.message("Said around it");
        editor.end_command();
        assert_eq!(echo(&editor), "Said around it");
        assert_eq!(messages_text(&editor), "");
    }

    #[test]
    fn a_message_from_a_command_that_left_a_secret_goes_nowhere() {
        let mut editor = on_a_secret();
        let other = editor.add_buffer(Buffer::new("other"));
        editor.begin_command();
        editor.show(other);
        editor.message("Said around it");
        editor.echo("Said around it");
        editor.end_command();
        assert_eq!(echo(&editor), "");
        assert_eq!(messages_text(&editor), "");
    }

    #[test]
    fn a_message_from_a_command_that_showed_a_secret_and_left_it_goes_nowhere() {
        let mut editor = Editor::default();
        let plain = editor.window().buffer();
        let secret = editor.add_buffer(secret_buffer());
        editor.begin_command();
        editor.show(secret);
        editor.show(plain);
        assert!(!editor.shows_secret());
        editor.message("Said around it");
        editor.echo("Said around it");
        editor.end_command();
        assert_eq!(echo(&editor), "");
        assert_eq!(messages_text(&editor), "");
    }

    #[test]
    fn keys_in_progress_around_a_secret_stay_withheld_until_they_end() {
        let mut editor = Editor::default();
        let plain = editor.window().buffer();
        let secret = editor.add_buffer(secret_buffer());
        // Typed on a plain buffer, they show.
        editor.set_keys_in_progress("C-u 4-");
        assert!(!editor.keys_withheld());
        // Still there when a secret comes, and typed while it is shown.
        editor.show(secret);
        assert!(editor.keys_withheld());
        editor.set_keys_in_progress("C-u 42-");
        editor.show(plain);
        assert!(editor.keys_withheld(), "after it went");
        editor.set_keys_in_progress("C-u 421-");
        assert!(editor.keys_withheld(), "while they go on");
        editor.set_keys_in_progress("");
        assert!(!editor.keys_withheld());
        editor.set_keys_in_progress("C-x-");
        assert!(!editor.keys_withheld(), "new ones on a plain buffer");
    }

    #[test]
    fn a_composition_around_a_secret_stays_withheld_until_it_ends() {
        let mut editor = Editor::default();
        let plain = editor.window().buffer();
        let secret = editor.add_buffer(secret_buffer());
        let preedit = || Some(crate::display_map::Preedit::new("にほ".into(), None));
        editor.set_preedit(preedit());
        assert!(!editor.preedit_withheld());
        editor.show(secret);
        editor.show(plain);
        assert!(editor.preedit_withheld() && editor.around_secret());
        editor.set_preedit(preedit());
        assert!(editor.preedit_withheld(), "while it goes on");
        editor.set_preedit(None);
        assert!(!editor.preedit_withheld() && !editor.around_secret());
    }

    #[test]
    fn a_prompt_a_secret_kill_is_yanked_into_is_around_a_secret() {
        let mut editor = Editor::default();
        let kind = crate::minibuffer::Kind::Number { history: None };
        editor.open_prompt("Go to line: ", kind).unwrap();
        let fingerprint = crate::kill::Fingerprint { len: 3, hash: 1 };
        editor.take_from_clipboard(crate::rope::Rope::from("KEY"), true, fingerprint);
        editor.yank(0, false).unwrap();
        assert!(editor.prompt().unwrap().around_secret());
        assert!(editor.around_secret());
    }

    #[test]
    fn a_message_from_a_command_that_killed_a_secret_goes_nowhere() {
        let mut editor = on_a_secret();
        let secret = editor.window().buffer();
        editor.begin_command();
        editor.kill_buffer(secret);
        editor.message("Said around it");
        editor.end_command();
        assert_eq!(echo(&editor), "");
        assert_eq!(messages_text(&editor), "");
    }

    #[test]
    fn a_message_after_a_command_ends_is_kept_whatever_order_the_group_closes_in() {
        let mut editor = on_a_secret();
        editor.begin_command();
        editor.begin_undo_group();
        editor.end_undo_group();
        editor.message("Said around it");
        assert_eq!(
            messages_text(&editor),
            "",
            "the group's end changes nothing"
        );
        editor.end_command();
        editor.message("Wrote /tmp/.env");
        assert_eq!(messages_text(&editor), "Wrote /tmp/.env\n");
    }

    #[test]
    fn a_message_from_outside_a_command_is_kept_around_a_secret() {
        let mut editor = on_a_secret();
        editor.message("Wrote /tmp/.env");
        assert_eq!(messages_text(&editor), "Wrote /tmp/.env\n");
    }

    #[test]
    fn a_message_and_its_row_are_capped_on_a_character_boundary() {
        let mut editor = Editor::default();
        editor.message("日".repeat(MAX_MESSAGE_BYTES));
        let newest = messages_text(&editor);
        assert!(newest.len() <= MAX_MESSAGE_BYTES + 1, "{}", newest.len());
        assert!(newest.ends_with("…\n"));
        editor.echo("x".repeat(MAX_MESSAGE_BYTES * 2));
        assert_eq!(echo(&editor).len(), MAX_MESSAGE_BYTES);

        // A control character takes six bytes as it is escaped.
        let mut editor = Editor::default();
        editor.message("\u{7f}".repeat(MAX_MESSAGE_BYTES));
        let text = messages_text(&editor);
        assert!(text.len() <= MAX_MESSAGE_BYTES + 1, "{}", text.len());
    }

    #[test]
    fn the_view_follows_a_message_from_outside_a_command() {
        let mut editor = Editor::default();
        editor.set_view_size(ViewSize::new(3, 40));
        editor.toggle_messages();
        for index in 0..10 {
            editor.message(format!("{index}"));
        }
        assert_eq!(editor.top_row(), 8, "the empty last row in view");
    }

    #[test]
    fn it_comes_back_to_where_the_window_was_with_every_cursor() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", "abcdef"));
        let cursors = vec![Selection::at(1), Selection::at(3), Selection::at(5)];
        let set = SelectionSet::from_parts(cursors, 1).unwrap();
        editor.current_mut().0.selections = set.clone();
        editor.message("one");
        editor.toggle_messages();
        assert_eq!(editor.current().1.name(), MESSAGES);
        assert_eq!(editor.window().selections.primary().cursor, 4, "at the end");
        editor.toggle_messages();
        assert_eq!(editor.current().1.name(), "t");
        assert_eq!(editor.window().selections, set);
    }

    #[test]
    fn it_comes_back_to_scratch_if_the_buffer_has_gone() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", "abc"));
        let id = editor.window().buffer();
        editor.toggle_messages();
        editor.kill_buffer(id);
        assert_eq!(editor.place_behind_internal_of(editor.window().id()), None);
        editor.toggle_messages();
        assert_eq!(editor.current().1.name(), crate::editor::SCRATCH);
    }

    #[test]
    fn the_place_behind_internal_is_what_it_goes_back_to() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", "abcdef"));
        let id = editor.window().buffer();
        editor.current_mut().0.selections = SelectionSet::new(3);
        assert_eq!(editor.place_behind_internal_of(editor.window().id()), None);
        editor.toggle_messages();
        let selections = SelectionSet::new(3);
        assert_eq!(
            editor.place_behind_internal_of(editor.window().id()),
            Some((id, &selections, Scroll::default()))
        );
    }

    #[test]
    fn what_was_said_around_an_unjudged_file_stays_once_it_is_ordinary() {
        let plain = PathBuf::from("/tmp/plain.txt");
        let mut editor = Editor::with_buffer(Buffer::visiting(plain.clone()));
        let id = editor.window().buffer();
        editor.begin_command();
        editor.message("Cannot save a file that is still loading");
        editor.end_command();
        assert_eq!(echo(&editor), "Cannot save a file that is still loading");
        assert_eq!(
            messages_text(&editor),
            "",
            "nothing leaves before it is judged"
        );

        editor.buffer_mut(id).unwrap().judge_secret(Some(&[plain]));
        assert_eq!(echo(&editor), "Cannot save a file that is still loading");
        assert_eq!(
            messages_text(&editor),
            "",
            "it did not reach them at the time"
        );
        editor.clear_echo();
        assert_eq!(echo(&editor), "");
    }

    #[test]
    fn what_was_said_around_an_unjudged_file_is_withheld_once_it_is_secret() {
        let env = PathBuf::from("/tmp/.env");
        let mut editor = Editor::with_buffer(Buffer::visiting(env.clone()));
        let id = editor.window().buffer();
        editor.echo("Cannot save a file that is still loading");
        editor.buffer_mut(id).unwrap().judge_secret(Some(&[env]));
        assert_eq!(echo(&editor), "Cannot save a file that is still loading");
        let other = editor.add_buffer(Buffer::new("other"));
        editor.show(other);
        assert_eq!(echo(&editor), "");
    }

    #[test]
    fn what_was_said_around_an_unjudged_file_goes_when_the_window_moves_on() {
        let mut editor = Editor::with_buffer(Buffer::visiting(PathBuf::from("/tmp/plain.txt")));
        editor.echo("Cannot save a file that is still loading");
        let other = editor.add_buffer(Buffer::new("other"));
        editor.show(other);
        assert_eq!(echo(&editor), "");
    }

    #[test]
    fn what_was_said_before_an_unjudged_file_was_shown_stays_when_the_window_moves_on() {
        let mut editor = Editor::default();
        editor.echo("Opened plain.txt");
        let file = editor.add_buffer(Buffer::visiting(PathBuf::from("/tmp/plain.txt")));
        editor.show(file);
        let other = editor.add_buffer(Buffer::new("other"));
        editor.show(other);
        assert_eq!(echo(&editor), "Opened plain.txt");
        // Said once it was shown, it goes.
        editor.show(file);
        editor.echo("Opened plain.txt");
        editor.show(other);
        assert_eq!(echo(&editor), "");
    }

    #[test]
    fn a_message_behind_keys_in_progress_waits_for_them_to_end() {
        let mut editor = Editor::default();
        editor.set_keys_in_progress("C-x-");
        editor.message("Not saved");
        assert_eq!(echo(&editor), "C-x-");
        editor.clear_echo();
        editor.echo("Quit");
        editor.set_keys_in_progress("");
        assert_eq!(echo(&editor), "Not saved", "not yet seen");
        editor.clear_echo();
        assert_eq!(echo(&editor), "", "the next key takes it");
    }

    #[test]
    fn going_back_keeps_the_goal_of_a_cursor_that_stays_and_clears_that_of_one_that_moves() {
        let text = "ab\ncde\u{301}f\n";
        let mut editor = Editor::with_buffer(Buffer::from_text("t", text));
        let goal = Some(Goal::Column(9));
        let at = |cursor| Selection {
            cursor,
            mark: None,
            goal,
        };
        let set = SelectionSet::from_parts(vec![at(1), at(6)], 0).unwrap();
        editor.current_mut().0.selections = set;
        editor.toggle_messages();
        editor.toggle_messages();
        let cursors: Vec<_> = editor.window().selections.iter().copied().collect();
        // Offset 6 is the middle of the cluster that starts at 5, a letter with its mark.
        assert_eq!(cursors, [at(1), Selection::at(5)]);
    }

    #[test]
    fn going_back_puts_marks_where_a_cursor_can_be_and_hides_the_region() {
        let text = "ab\ncde\u{301}f\n";
        let mut editor = Editor::with_buffer(Buffer::from_text("t", text));
        let set = SelectionSet::from_parts(vec![Selection::at(1)], 0).unwrap();
        editor.current_mut().0.selections = set;
        let selections = &mut editor.current_mut().0.selections;
        selections.push_marks();
        selections.update(|selection| {
            selection.mark = Some(6);
            Ok::<(), ()>(())
        });
        selections.push_marks();
        selections.update(|selection| {
            selection.mark = Some(6);
            Ok::<(), ()>(())
        });
        selections.set_mark_active(crate::selection::MarkActive::Active);
        editor.toggle_messages();
        editor.toggle_messages();
        let selections = &editor.window().selections;
        // Offset 6 is the middle of the cluster that starts at 5.
        assert_eq!(selections.primary().mark, Some(5));
        assert_eq!(
            selections.mark_ring().iter().collect::<Vec<_>>(),
            [5],
            "the 6 pushed"
        );
        assert!(!selections.mark_active().is_active());
    }

    #[test]
    fn a_panic_adding_a_row_is_not_caught_and_the_echo_area_and_the_row_before_it_stay() {
        let mut editor = Editor::default();
        editor.message("one");
        // Nothing else in a message looks at the selected window.
        editor.selected = usize::MAX;
        let added = catch_unwind(AssertUnwindSafe(|| editor.message("two")));
        assert!(
            added.is_err(),
            "the hook must see an ending, and get one (ADR 0062)"
        );
        editor.selected = 0;
        assert_eq!(echo(&editor), "two");
        assert_eq!(
            messages_text(&editor),
            "one\ntwo\n",
            "the row went in first"
        );
    }

    #[test]
    fn what_a_command_says_after_leaving_a_secret_for_an_unjudged_file_goes_nowhere() {
        let mut editor = on_a_secret();
        let plain = PathBuf::from("/tmp/plain.txt");
        let unjudged = editor.add_buffer(Buffer::visiting(plain.clone()));
        editor.begin_command();
        editor.show(unjudged);
        editor.message("Said around it");
        editor.echo("Said around it");
        editor.end_command();
        editor
            .buffer_mut(unjudged)
            .unwrap()
            .judge_secret(Some(&[plain]));
        assert_eq!(echo(&editor), "");
        assert_eq!(messages_text(&editor), "");
    }

    #[test]
    fn what_a_command_says_after_passing_through_a_secret_goes_nowhere() {
        let mut editor = Editor::with_buffer(Buffer::new("plain"));
        let plain = editor.window().buffer();
        let secret = editor.add_buffer(Buffer::visiting(PathBuf::from("/tmp/.env")));
        editor.begin_command();
        editor.show(secret);
        editor.show(plain);
        editor.message("Said around it");
        editor.end_command();
        assert_eq!(echo(&editor), "");
        assert_eq!(messages_text(&editor), "");
    }

    #[test]
    fn a_message_about_a_secret_buffer_stays_when_it_goes() {
        let mut editor = on_a_secret();
        editor.message("Wrote /tmp/.env");
        let other = editor.add_buffer(Buffer::new("other"));
        editor.show(other);
        assert_eq!(echo(&editor), "Wrote /tmp/.env");
    }

    #[test]
    fn what_the_agents_command_says_around_a_buffer_withheld_from_it_stays_in_the_echo_area() {
        let mut editor = Editor::with_buffer(Buffer::new("notes"));
        let id = editor.add_internal_buffer("*Report*", crate::buffer::Mode::Fundamental);
        editor.buffer_mut(id).unwrap().withhold_from_agents();
        editor.show(id);
        editor.for_agent(|editor| {
            editor.begin_command();
            editor.message("Char: s");
            editor.note("noted");
            editor.end_command();
        });
        assert_eq!(echo(&editor), "Char: s");
        assert!(editor.echo_withheld());
        assert!(!messages_text(&editor).contains("Char: s"));
        assert!(!messages_text(&editor).contains("noted"));
        editor.begin_command();
        editor.message("Mark set");
        editor.end_command();
        assert!(!editor.echo_withheld(), "the person's");
        assert!(messages_text(&editor).contains("Mark set"));
    }

    #[test]
    fn text_echoed_withheld_reaches_neither_the_socket_nor_the_messages() {
        let mut editor = Editor::with_buffer(Buffer::new("notes"));
        editor.echo_withheld_text("proj: Done.");
        assert_eq!(echo(&editor), "proj: Done.");
        assert!(editor.echo_withheld());
        assert!(!messages_text(&editor).contains("Done."));
        editor.message("Mark set");
        assert!(!editor.echo_withheld(), "the next message is read again");
    }
}
