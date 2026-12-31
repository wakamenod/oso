//! What the agent channel does for a hosted session whose own windows are not in front (ADR 0292):
//! an open space's, or those of spaces off for a session in no space (ADR 0194). Its `open` and
//! the commands it runs act on that tree, put in the frame for a visit within the event
//! ([`crate::sessions::spaces::visit`]); its `state` and `screen`
//! read that tree, `screen` by `sight`'s rule as in front, and so do `text` of the region and
//! `diagnostics` with no buffer named; its `screenshot` is refused; and the front, as the person
//! sees it, stays as it was.
//!
//! Must not depend on: sockets, threads or the loader; the channel's own checks come first, as
//! for any request.
//!
//! - **Only what acts on the tree and buffers at once** runs away: the commands of [`AWAY`].
//!   Any other is refused, with [`refused`]'s words: one that may ask the person, start work
//!   that shows later, or act on the frame or the browser area.
//! - **The same refusals, on the space's tree:** a buffer there that may hold secrets. The
//!   person's waits hold as for any request.
//! - **The echo area stays the person's:** what a command says goes to the reply and
//!   `*Agent*`. A question a command opens is closed, and the command refused.
//! - **A file `open` brings** shows beside the session in the space's tree, its window selected
//!   there, and the echo area says so in one line.

use serde_json::json;

use oso_core::buffer::BufferId;
use oso_core::command::Reach;

use super::super::App;
use super::super::shell::Loop;
use crate::channel::protocol::Arg;
use crate::channel::{Connection, Reply};
use crate::dispatch::Given;
use crate::sessions::list::NO_SPACE;
use crate::sessions::spaces::Own;
use crate::sessions::spaces::beside::show_beside_session;

/// The commands a session whose space is away may run there, sorted: each acts on the space's
/// tree, its windows and the buffers they show at once, and asks no one.
const AWAY: &[&str] = &[
    "back-to-indentation",
    "backward-char",
    "backward-kill-sentence",
    "backward-kill-sexp",
    "backward-kill-word",
    "backward-list",
    "backward-page",
    "backward-paragraph",
    "backward-sentence",
    "backward-sexp",
    "backward-up-list",
    "backward-word",
    "balance-windows",
    "beginning-of-buffer",
    "beginning-of-defun",
    "capitalize-region",
    "capitalize-word",
    "comment-dwim",
    "comment-kill",
    "comment-line",
    "comment-or-uncomment-region",
    "comment-region",
    "cycle-spacing",
    "delete-backward-char",
    "delete-blank-lines",
    "delete-char",
    "delete-horizontal-space",
    "delete-indentation",
    "delete-other-windows",
    "delete-trailing-whitespace",
    "delete-window",
    "down-list",
    "downcase-region",
    "downcase-word",
    "electric-newline-and-maybe-indent",
    "end-of-buffer",
    "end-of-defun",
    "enlarge-window",
    "enlarge-window-horizontally",
    "exchange-point-and-mark",
    "forward-char",
    "forward-list",
    "forward-page",
    "forward-paragraph",
    "forward-sentence",
    "forward-sexp",
    "forward-word",
    "goto-char",
    "goto-line",
    "indent-for-tab-command",
    "indent-region",
    "indent-rigidly-left",
    "indent-rigidly-left-to-tab-stop",
    "indent-rigidly-right",
    "indent-rigidly-right-to-tab-stop",
    "insert",
    "insert-full-width-space",
    "just-one-space",
    "kill-line",
    "kill-region-or-backward-word",
    "kill-ring-save",
    "kill-sentence",
    "kill-sexp",
    "kill-word",
    "mark-defun",
    "mark-page",
    "mark-paragraph",
    "mark-sexp",
    "mark-whole-buffer",
    "mark-word",
    "markdown-insert-list-item",
    "markdown-table-align",
    "move-beginning-of-line",
    "move-end-of-line",
    "move-to-column",
    "move-to-window-line-top-bottom",
    "mwim-beginning-of-code-or-line",
    "mwim-end-of-code-or-line",
    "newline",
    "newline-and-indent",
    "next-buffer",
    "next-line",
    "open-line",
    "other-window",
    "pop-to-mark-command",
    "previous-buffer",
    "previous-line",
    "recenter-top-bottom",
    "reposition-window",
    "save-buffer",
    "scroll-down-command",
    "scroll-down-line",
    "scroll-left",
    "scroll-right",
    "scroll-up-command",
    "scroll-up-line",
    "set-mark-command",
    "shrink-window",
    "shrink-window-horizontally",
    "split-window-below",
    "split-window-below-and-select",
    "split-window-right",
    "split-window-right-and-select",
    "switch-to-buffer",
    "tab-to-tab-stop",
    "transpose-chars",
    "transpose-lines",
    "transpose-sexps",
    "transpose-words",
    "undo",
    "undo-redo",
    "up-list",
    "upcase-region",
    "upcase-word",
    "windmove-down",
    "windmove-left",
    "windmove-right",
    "windmove-up",
    "zap-to-char",
    "zap-up-to-char",
];

/// The most characters of a buffer's or a space's name the echo area and a reply say.
const MOST_NAMED: usize = 80;

/// What the agent hears of a file it opened in its space away.
const OPENED_AWAY: &str = "your session's space is not in front: the file is shown in that \
                           space, its window selected there, and what you run next acts on it; \
                           the person sees it on going to that space";

/// The same where its session is in no space: its own windows are those of spaces off.
const OPENED_IN_NONE: &str = "your session is in no space, and its windows are not in front: the \
                              file is shown there, its window selected, and what you run next \
                              acts on it; the person sees it on showing your session";

/// Why an agent whose session is in no space gets no picture while a space is in front.
const PICTURE_IN_NONE: &str = "your session is in no space, and its windows are not in front: a \
                               picture shows only what is in front; read them with state or text";

/// What the agent hears of a visit that could not be made.
const NO_VISIT: &str = "your session's space cannot be reached now; try again in a moment";

/// What a session's own windows are called: those of its space, or of none.
fn called(space: Option<&str>) -> String {
    space.map_or_else(|| NO_SPACE.to_owned(), |space| format!("space {space}"))
}

/// What the agent hears of a command it may not run while its space is away, spaces `off` or on;
/// `space` is none for a session in no space.
fn refused(name: &str, space: Option<&str>, off: bool) -> String {
    let Some(space) = space else {
        return format!(
            "your session is in no space, and {name} runs only while its windows are in front: it \
             may ask the person, start work that shows later, or act on the frame or the browser \
             area; use `open` for files, or ask the person to show your session"
        );
    };
    let on = if off { " and turn spaces on" } else { "" };
    format!(
        "{name} runs only while space {space} is in front: it may ask the person, start work \
         that shows later, or act on the frame or the browser area; use `open` for files, or \
         ask the person to go to space {space}{on}"
    )
}

impl App {
    /// Whose windows `connection`'s session has, while they are away (ADR 0253, ADR 0292).
    pub(super) fn away_space(&self, connection: Connection) -> Option<Own> {
        self.session_space_away(connection).map(|(_, own)| own)
    }

    /// Whose windows `connection`'s session has, while they are away, if the command `name` may run
    /// there (ADR 0292).
    ///
    /// # Errors
    ///
    /// What the agent hears of a command that runs only while its space is in front.
    pub(super) fn runs_away(
        &mut self,
        connection: Connection,
        name: &str,
    ) -> Result<Option<Own>, String> {
        let Some(own) = self.away_space(connection) else {
            return Ok(None);
        };
        if AWAY.binary_search(&name).is_ok() {
            return Ok(Some(own));
        }
        self.agent_log(&format!("run: refused: {name} away"));
        Err(refused(
            name,
            self.away_label(own).as_deref(),
            self.watch.spaces().is_off(),
        ))
    }

    /// The name of `own`'s space, as the echo area and a reply say it; none for no space.
    fn away_label(&self, own: Own) -> Option<String> {
        match own {
            Own::Space(at) => Some(crate::git::printable(&self.space_label(at), MOST_NAMED)),
            Own::Plain => None,
        }
    }

    /// Runs `work` with `own`'s tree in the frame, then puts the front back: what `work`
    /// gives, and what was said in the echo area meanwhile, which the person does not see.
    pub(in crate::app) fn in_space_away<R>(
        &mut self,
        own: Own,
        work: impl FnOnce(&mut Self) -> R,
    ) -> Result<(R, Option<String>), &'static str> {
        if own == Own::Plain {
            self.ready_plain_windows();
        }
        let kept = self.editor.keep_echo();
        let visit = match (self.watch.spaces_mut()).visit(&mut self.editor, own) {
            Ok(visit) => visit,
            Err(_) => {
                let _ = self.editor.put_back_echo(kept);
                return Err(NO_VISIT);
            }
        };
        let out = work(self);
        (self.watch.spaces_mut()).end_visit(&mut self.editor, visit);
        let said = self.editor.put_back_echo(kept);
        // The questions closed with the visit are no one's now.
        let caused = std::mem::take(&mut self.agent.caused);
        self.agent.caused = (caused.into_iter())
            .filter(|&(id, _)| self.editor_asks(id))
            .collect();
        self.request_redraw();
        Ok((out, said))
    }

    /// Runs the command `name` for `connection` in its space `away` if it is away, else in
    /// front.
    pub(super) fn agent_run_in(
        &mut self,
        event_loop: &Loop<'_>,
        connection: Connection,
        away: Option<Own>,
        (name, arg, reach): (&str, Option<&Arg>, Reach),
    ) -> (Reply, Vec<BufferId>) {
        match away {
            Some(own) => self.agent_run_away(event_loop, connection, own, (name, arg, reach)),
            None => self.agent_run_now(event_loop, connection, name, arg, reach),
        }
    }

    /// Runs the command `name` for `connection` in `own`'s windows, away, as
    /// [`App::agent_run_now`] runs one in front. Returns the reply, and the buffers whose saves
    /// it started.
    fn agent_run_away(
        &mut self,
        event_loop: &Loop<'_>,
        connection: Connection,
        own: Own,
        (name, arg, reach): (&str, Option<&Arg>, Reach),
    ) -> (Reply, Vec<BufferId>) {
        let space = self.away_label(own);
        let place = called(space.as_deref());
        let ran = self.in_space_away(own, |app| {
            if app.editor.shows_secret() {
                let why = "a buffer that may hold secrets is shown in your space; ask the person";
                return (Err(why.to_owned()), Vec::new());
            }
            let asked = app.editor.prompts().len();
            let waited = app.editor.waiting_prompts().len();
            let ran = app.agent_run_now(event_loop, connection, name, arg, reach);
            // A question it asked waits for the person, and goes with the visit (ADR 0315).
            let parked: Vec<_> = (app.editor.waiting_prompts().iter().skip(waited))
                .map(|prompt| prompt.id())
                .collect();
            for &id in &parked {
                app.editor.withdraw_agent_question(id);
            }
            if app.editor.prompts().len() > asked || !parked.is_empty() {
                let why = format!("{name} asks the person, which needs {place} in front");
                return (Err(why), Vec::new());
            }
            ran
        });
        let ((reply, saves), said) = match ran {
            Ok(ran) => ran,
            Err(why) => return (Err(why.to_owned()), Vec::new()),
        };
        self.agent_log(&format!("run {name} in {place}: done away"));
        let reply = reply.map(|mut answer| {
            answer["space"] = json!(space);
            answer["in_front"] = json!(false);
            if let Some(said) = said {
                answer["said"] = json!(said);
            }
            answer
        });
        (reply, saves)
    }

    /// What `read` gives for `connection`: of its space's tree while that space is away, with
    /// the space named and `"in_front": false`, else of the frame (ADR 0292). `state` and
    /// `screen` read so; in a visit the frame holds the space's tree, so `screen` follows
    /// `sight`'s rule of what that tree shows, as in front (ADR 0294).
    fn agent_read_for(
        &mut self,
        connection: Connection,
        read: impl FnOnce(&mut Self) -> Reply,
    ) -> Reply {
        let Some(own) = self.away_space(connection) else {
            return read(self);
        };
        let space = self.away_label(own);
        let (read, _) = self.in_space_away(own, read)?;
        read.map(|mut value| {
            value["space"] = json!(space);
            value["in_front"] = json!(false);
            value
        })
    }

    /// What `read` gives for `connection`: in its space's tree while that space is away, if it
    /// reads what is `selected` there, else in the frame.
    pub(super) fn of_selected_for<R>(
        &mut self,
        connection: Connection,
        selected: bool,
        read: impl FnOnce(&mut Self) -> Result<R, String>,
    ) -> Result<R, String> {
        match self.away_space(connection).filter(|_| selected) {
            Some(own) => self.in_space_away(own, read)?.0,
            None => read(self),
        }
    }

    /// `state` for `connection`, as [`Self::agent_read_for`] reads it.
    pub(super) fn agent_state_for(&mut self, connection: Connection, offset: usize) -> Reply {
        self.agent_read_for(connection, |app| app.agent_state(offset))
    }

    /// `screen` for `connection`, as [`Self::agent_read_for`] reads it: while its space is
    /// away, its text's first line says which space it shows, as `screen`'s tool gives the
    /// text alone.
    pub(super) fn agent_screen_for(&mut self, connection: Connection) -> Reply {
        let mut screen = self.agent_read_for(connection, Self::agent_screen)?;
        if screen["in_front"] == false
            && let Some(text) = screen["text"].as_str()
        {
            let place = called(screen["space"].as_str());
            let text = format!("{place}, not in front: its own windows\n{text}");
            screen["text"] = json!(text);
        }
        Ok(screen)
    }

    /// Why `connection` may not have a picture of the window, if it may not: its space is away.
    pub(super) fn picture_away(&self, connection: Connection) -> Option<String> {
        let own = self.away_space(connection)?;
        let Some(space) = self.away_label(own) else {
            return Some(PICTURE_IN_NONE.to_owned());
        };
        Some(format!(
            "your session's space {space} is not in front: a picture shows only the space in \
             front; read it with state or text"
        ))
    }

    /// The session that shows first as the person goes to the windows of `own`, which `connection`'s session
    /// has.
    pub(in crate::app) fn lead_in(&mut self, connection: Connection, own: Own) -> Option<BufferId> {
        match own {
            Own::Space(at) => self.switch_session_buffer(at),
            // What shows it is its own row, not a space's.
            Own::Plain => (self.hosting.table().by_connection(connection))
                .and_then(|session| session.buffer)
                .filter(|&id| self.editor.buffer(id).is_some()),
        }
    }

    /// What the windows of `own` are called: `space NAME`, or those of no space.
    #[cfg(target_os = "macos")]
    pub(in crate::app) fn windows_called(&self, own: Own) -> String {
        called(self.away_label(own).as_deref())
    }

    /// Shows `buffer`, a file the channel opened and judged for `connection`, in the windows of
    /// `own`, which are away, beside its session and at `line`, and replies (ADR 0292).
    pub(super) fn open_in_space(
        &mut self,
        connection: Connection,
        own: Own,
        buffer: BufferId,
        line: Option<usize>,
    ) -> Reply {
        let lead = self.lead_in(connection, own);
        let shown = self.in_space_away(own, |app| {
            let table = app.hosting.table();
            let is_session = |id: BufferId| table.by_buffer(id).is_some();
            show_beside_session(&mut app.editor, buffer, lead, is_session);
            if let Some(line) = line {
                let line = isize::try_from(line).unwrap_or(isize::MAX);
                let _ = app.dispatcher.run_for_agent(
                    &mut app.editor,
                    "goto-line",
                    Given::Count(line),
                    Reach::Look,
                );
            }
        });
        if let Err(why) = shown {
            self.agent_log("open: refused, its space could not be reached");
            return Err(why.into());
        }
        let name = (self.editor.buffer(buffer)).map(|b| b.name().to_owned());
        let shown_name = crate::git::printable(name.as_deref().unwrap_or(""), MOST_NAMED);
        let space = self.away_label(own);
        let place = called(space.as_deref());
        let way = self.way_to_spaces();
        self.editor
            .message(format!("Opened {shown_name} in {place}{way}"));
        self.agent_log(&format!("open {shown_name}: ok, in {place}"));
        // What opening it would have started waits for the person, as for a file shown in
        // front (ADR 0118, Q6).
        self.starting.ask();
        self.settle_opens();
        let mut reply = json!({
            "buffer": buffer.get(),
            "name": name,
            "space": space,
            "shown": false,
            "note": if space.is_some() { OPENED_AWAY } else { OPENED_IN_NONE },
        });
        if let Some(note) = self.waits_note(buffer, false) {
            reply["waits"] = json!(note);
        }
        Ok(reply)
    }
}

#[cfg(test)]
#[path = "away_tests.rs"]
mod tests;
