//! The files that programs in the terminals wait for (ADR 0394): showing them in the terminal's place,
//! one after another, and ending the wait as the person says or the program goes.
//!
//! Must not depend on: the socket, or how who asks is judged; a wait's end goes through its channel.
//!
//! - **The program is told "done" only once each file is saved.** A save that fails tells it nothing:
//!   the wait goes on, and the saver has said why.
//! - A buffer that the wait opened goes with it, so that the same file is read afresh when `git` asks
//!   for it again. One that was open before stays, as does one with unsaved text, however the wait
//!   ends: only the file that the person gives up goes with its text, which `C-c C-k` asked about.
//! - A terminal has one wait at most.

use std::path::Path;
use std::sync::{Weak, mpsc};

use oso_core::buffer::{Buffer, BufferId};
use oso_core::window::WindowId;

use super::super::App;
use crate::channel::edit::End;
use crate::channel::edit::wire::File;

/// One program's wait.
#[derive(Debug)]
pub(super) struct Wait {
    terminal: BufferId,
    /// The terminal's name, which outlives its buffer.
    name: String,
    /// The files still to do, the one shown first, each with whether the wait opened it.
    files: Vec<(BufferId, bool)>,
    ends: mpsc::Sender<End>,
    /// Dead once the program went.
    program: Weak<()>,
    /// The person was shown the first file, or went to it.
    seen: bool,
    /// The person was elsewhere since it began: the first file shows as they come back.
    away: bool,
    /// The file that is being saved because the person is done with it.
    saving: Option<BufferId>,
}

impl Wait {
    pub(super) fn of(
        terminal: BufferId,
        there: bool,
        ends: mpsc::Sender<End>,
        program: Weak<()>,
    ) -> Self {
        Self {
            terminal,
            name: String::new(),
            files: Vec::new(),
            ends,
            program,
            seen: false,
            away: !there,
            saving: None,
        }
    }

    fn holds(&self, buffer: BufferId) -> bool {
        self.files.iter().any(|(file, _)| *file == buffer)
    }
}

/// The longest list whose lines are read for commands, in bytes: some 15,000 commits.
const MAX_LIST: usize = 1 << 20;

/// How many lines of a rebase's `list` run a command.
fn execs(list: &str) -> usize {
    let first = |line: &str| line.split_whitespace().next().map(str::to_owned);
    (list.lines().filter_map(first))
        .filter(|word| word == "exec" || word == "x")
        .count()
}

/// What is said of the changed files `names`, which stay as their program waits no more.
fn stays(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [name] => Some(format!("{name} stays as an ordinary file")),
        names => Some(format!("{} stay as ordinary files", names.join(", "))),
    }
}

impl App {
    /// Whether a program in `terminal` waits already.
    pub(super) fn terminal_waits(&self, terminal: BufferId) -> bool {
        self.terminals
            .waits
            .iter()
            .any(|wait| wait.terminal == terminal)
    }

    /// Opens `files` for `wait`, and shows the first in the terminal's place if `show`. `false` if none
    /// could be opened.
    pub(super) fn begin_wait(&mut self, mut wait: Wait, files: Vec<File>, show: bool) -> bool {
        let terminal = self.name_of(wait.terminal);
        for File { path, place } in files {
            let open = (self.editor.buffers())
                .find(|(_, buffer)| buffer.path() == Some(&path) && !buffer.agent_pending())
                .map(|(buffer, _)| buffer);
            let Some(buffer) = open.or_else(|| self.visit(path, crate::loader::UNASKED)) else {
                continue;
            };
            if wait.holds(buffer) {
                continue;
            }
            if open.is_some() {
                self.wait_reads_again(buffer);
            }
            if let Some(buffer) = self.editor.buffer_mut(buffer) {
                buffer.set_waited_by(Some(terminal.clone()));
            }
            let message = self.editor.buffer(buffer).and_then(|buffer| buffer.path());
            if message.is_some_and(crate::vcs::commit::is_message) {
                self.note_waited_message(buffer);
            }
            let place = place.map(|place| (place.line, place.column.saturating_sub(1)));
            self.editor.go_once_shown(buffer, place);
            wait.files.push((buffer, open.is_none()));
        }
        let Some((first, _)) = wait.files.first().copied() else {
            return false;
        };
        if show {
            wait.seen = true;
            self.show_waited(first);
        } else {
            let said = format!("{terminal} waits: C-x b shows {}", self.name_of(first));
            self.editor.message(said);
        }
        wait.name = terminal;
        let terminal = wait.terminal;
        self.terminals.waits.push(wait);
        self.name_what_waits(terminal);
        self.request_redraw();
        true
    }

    /// Shows `file` in the selected window, which is its terminal's or that of the file before it, and
    /// says its keys.
    fn show_waited(&mut self, file: BufferId) {
        // A file in a float is step 3's: till then it shows in the window beside (ADR 0394).
        if self.float_shown().is_some() {
            self.select_window_beside();
        }
        self.editor.show(file);
        let path =
            (self.editor.buffer(file)).and_then(|buffer| buffer.path().map(Path::to_path_buf));
        let shown = path.map_or_else(String::new, |path| {
            crate::git::printable(&path.to_string_lossy(), super::edit::MAX_SHOWN)
        });
        // The keys first, as a long path is cut. Out of `*Messages*`, as a path may itself be a secret.
        let said = format!("C-c C-c when done, C-c C-k gives up: {shown}");
        self.editor.echo_withheld_text(said);
        if self.editor.buffer(file).is_some_and(Buffer::is_modified) {
            let name = self.name_of(file);
            self.editor.message(format!(
                "{name} has your unsaved changes from before: M-x revert-buffer takes the program's text"
            ));
        }
    }

    /// The text of `file` is all in: if it is a rebase's list with lines that run a command once the
    /// person is done, the echo area says how many.
    pub(in crate::app) fn waited_loaded(&mut self, file: BufferId) {
        let Some(buffer) = self.editor.buffer(file) else {
            return;
        };
        let list = buffer
            .path()
            .is_some_and(|path| path.ends_with("git-rebase-todo"));
        if buffer.waited_by().is_none() || !list || buffer.text().len() > MAX_LIST {
            return;
        }
        let runs = execs(&buffer.text().to_string());
        if runs > 0 {
            let lines = if runs == 1 {
                "1 exec line"
            } else {
                &format!("{runs} exec lines")
            };
            self.editor.message(format!("{lines}: done runs them"));
        }
    }

    /// The header of `terminal` says which file its program waits for, as long as it does.
    fn name_what_waits(&mut self, terminal: BufferId) {
        let wait = (self.terminals.waits.iter()).find(|wait| wait.terminal == terminal);
        let file = wait.and_then(|wait| wait.files.first().map(|(file, _)| self.name_of(*file)));
        if let Some(buffer) = self.editor.buffer_mut(terminal) {
            buffer.set_waits_for(file);
        }
    }

    fn name_of(&self, buffer: BufferId) -> String {
        (self.editor.buffer(buffer)).map_or_else(String::new, |buffer| buffer.name().to_owned())
    }

    /// The person is done with `file`: it is saved if it must be, and the wait goes on from there.
    pub(super) fn waited_done(&mut self, file: BufferId) {
        let Some(at) = self.wait_of(file) else { return };
        let unsaved = (self.editor.buffer(file))
            .is_some_and(|buffer| buffer.is_modified() || buffer.is_saving());
        if !unsaved {
            // It was open, and may show what it was before the program wrote it.
            if self.disk.busy(file) {
                self.editor
                    .message("The file is being read again: C-c C-c once it shows");
                return;
            }
            return self.next_waited(at, file);
        }
        self.terminals.waits[at].saving = Some(file);
        if self.editor.buffer(file).is_some_and(Buffer::is_saving) {
            return;
        }
        match self.editor.start_save_of(file) {
            Ok(_) => self.start_saves(),
            Err(refused) => {
                self.terminals.waits[at].saving = None;
                self.editor
                    .error(format!("{refused}: C-x C-s, then C-c C-c again"));
            }
        }
    }

    /// A save of `file` ended, `failed` or not: if the person was done with it, the wait goes on, or
    /// stays as it was.
    pub(in crate::app) fn waited_saved(&mut self, file: BufferId, failed: bool) {
        let done = |wait: &Wait| wait.saving == Some(file);
        let Some(at) = self.terminals.waits.iter().position(done) else {
            return;
        };
        self.terminals.waits[at].saving = None;
        // Typed on while it was saved, it is not what they are done with.
        let whole = (self.editor.buffer(file)).is_some_and(|buffer| !buffer.is_modified());
        if !failed && whole {
            self.next_waited(at, file);
        }
    }

    fn wait_of(&self, file: BufferId) -> Option<usize> {
        self.terminals
            .waits
            .iter()
            .position(|wait| wait.holds(file))
    }

    /// `file` is done: shows the next, or tells the program.
    fn next_waited(&mut self, at: usize, file: BufferId) {
        let wait = &mut self.terminals.waits[at];
        let opened = (wait.files.iter()).any(|(other, opened)| *other == file && *opened);
        wait.files.retain(|(other, _)| *other != file);
        let (terminal, next) = (wait.terminal, wait.files.first().map(|(next, _)| *next));
        if next.is_none() {
            let wait = self.terminals.waits.swap_remove(at);
            let _ = wait.ends.send(End::Done);
        }
        self.name_what_waits(terminal);
        self.leave_waited(file, opened, next.unwrap_or(terminal));
        if let Some(next) = next
            && self.editor.window().buffer() == next
        {
            self.show_waited(next);
        }
        self.request_redraw();
    }

    /// The person gives up `file`, and with it the program's other files. Another one that they changed
    /// stays as an ordinary file, as they were asked only about `file`.
    pub(super) fn waited_given_up(&mut self, file: BufferId) {
        let Some(at) = self.wait_of(file) else { return };
        let mut wait = self.terminals.waits.swap_remove(at);
        let _ = wait.ends.send(End::GaveUp);
        self.terminals.gave_up.push(wait.terminal);
        self.name_what_waits(wait.terminal);
        let changed = self.editor.buffer(file).is_some_and(Buffer::is_modified);
        let message = self.keep_given_up(file);
        let mut said = match message {
            Some(true) => "Gave up; M-p in the next message brings it back".to_owned(),
            _ => "Gave up".to_owned(),
        };
        // A message that the ring does not take, as it holds a secret, would be lost unasked.
        let lost = message.is_none() && changed && self.is_message(file);
        if !lost {
            let given_up = wait.files.iter().position(|(other, _)| *other == file);
            if let Some((file, opened)) = given_up.map(|at| wait.files.remove(at)) {
                self.leave_waited(file, opened, wait.terminal);
            }
        }
        if let Some(stays) = self.leave_all(wait.files, wait.terminal) {
            said.push_str("; ");
            said.push_str(&stays);
        }
        self.editor.message(said);
        self.request_redraw();
    }

    fn is_message(&self, file: BufferId) -> bool {
        let path = self.editor.buffer(file).and_then(Buffer::path);
        path.is_some_and(crate::vcs::commit::is_message)
    }

    /// `files` are waited for no more: an unchanged one that the wait opened goes, and a changed one
    /// stays as an ordinary file of the person's. Returns what to say of those.
    fn leave_all(&mut self, files: Vec<(BufferId, bool)>, terminal: BufferId) -> Option<String> {
        let mut stay = Vec::new();
        for (file, opened) in files {
            let changed = self.editor.buffer(file).is_some_and(Buffer::is_modified);
            if changed {
                stay.push(self.name_of(file));
            }
            self.leave_waited(file, opened && !changed, terminal);
        }
        stays(&stay)
    }

    /// Ends the waits whose program went: an unchanged file goes, and a changed one stays as an ordinary
    /// file of the person's.
    pub(super) fn waited_gone(&mut self) {
        while let Some(at) =
            (self.terminals.waits.iter()).position(|wait| wait.program.strong_count() == 0)
        {
            let wait = self.terminals.waits.swap_remove(at);
            self.name_what_waits(wait.terminal);
            let stays = self.leave_all(wait.files, wait.terminal);
            self.editor.message(match stays {
                Some(stays) => format!("{} waits no more; {stays}", wait.name),
                None => format!("{} waits no more", wait.name),
            });
            self.request_redraw();
        }
    }

    /// `file` is waited for no more: each window that showed it shows `then`, and its buffer goes if
    /// the wait had opened it.
    fn leave_waited(&mut self, file: BufferId, goes: bool, then: BufferId) {
        if let Some(buffer) = self.editor.buffer_mut(file) {
            buffer.set_waited_by(None);
        }
        if self.editor.buffer(then).is_some() && (goes || self.editor.window().buffer() == file) {
            let showing: Vec<WindowId> = (self.editor.windows())
                .filter(|window| window.buffer() == file)
                .map(oso_core::window::Window::id)
                .collect();
            for window in showing {
                self.editor.show_in(window, then);
            }
        }
        if goes {
            self.editor.kill_buffer(file);
            self.forget_killed();
        } else {
            self.forget_waited_message(file);
        }
    }

    /// After each event: a file that opened unseen shows once the person comes back to its terminal, and a
    /// wait whose file went, as its load failed, ends as given up.
    pub(super) fn sync_waits(&mut self) {
        let here = self.editor.current().0.buffer();
        for wait in &mut self.terminals.waits {
            wait.away |= wait.terminal != here;
        }
        let editor = &self.editor;
        (self.terminals.gave_up).retain(|terminal| editor.buffer(*terminal).is_some());
        let back = (self.terminals.waits.iter()).position(|wait| {
            !wait.seen && (wait.holds(here) || (wait.away && wait.terminal == here))
        });
        if let Some(at) = back {
            self.terminals.waits[at].seen = true;
            let first = self.terminals.waits[at]
                .files
                .first()
                .map(|(file, _)| *file);
            if let Some(first) = first.filter(|_| self.terminals.waits[at].terminal == here) {
                self.show_waited(first);
            }
        }
        while let Some(at) = self.lost_wait() {
            let wait = self.terminals.waits.swap_remove(at);
            let _ = wait.ends.send(End::GaveUp);
            self.name_what_waits(wait.terminal);
            let stays = self.leave_all(wait.files, wait.terminal);
            let said = format!("{} waits no more", wait.name);
            self.editor
                .message(stays.map_or_else(|| said.clone(), |stays| format!("{said}; {stays}")));
        }
    }

    /// A wait one of whose files has no buffer any more.
    fn lost_wait(&self) -> Option<usize> {
        let gone = |(file, _): &(BufferId, bool)| self.editor.buffer(*file).is_none();
        (self.terminals.waits.iter()).position(|wait| wait.files.iter().any(gone))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_lines_of_a_rebases_list_that_run_a_command_are_counted() {
        let list = "pick 1 exec\nexec make test\n  x true\n# exec = run command\nedit 2 x\n\n";
        assert_eq!(super::execs(list), 2);
    }

    #[test]
    fn the_changed_files_that_stay_are_named() {
        let said = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
            super::stays(&names)
        };
        assert_eq!(said(&[]), None);
        assert_eq!(said(&["a"]).unwrap(), "a stays as an ordinary file");
        assert_eq!(said(&["a", "b"]).unwrap(), "a, b stay as ordinary files");
    }
}
