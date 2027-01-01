//! A shell command from a native session's composer (ADR 0374): whether a press runs it, what runs, and
//! its row in the conversation.
//!
//! Must not depend on: key presses or how a frame is drawn. The runner is `shell_command`'s, which
//! says what a command wrote and how it ended.
//!
//! - One press runs a draft whose `!` the person typed, if the composer shows all of it and it
//!   hides nothing. Any other is told first, and runs at a next press with the draft unchanged.
//! - Neither a held key nor a macro is that next press.
//! - What is said of a command is withheld from agents, and its buffer named after the session.
//! - A command stands at the transcript's end while it runs or a turn goes on, and gets a row once
//!   neither does, so that no row comes into a turn.
//! - Its buffer goes with the session. Of those that ended, the newest [`MAX_KEPT`] stay, and at
//!   most [`MAX_KEPT_BYTES`] of them; the row keeps its lines.

use std::ops::Range;
use std::path::PathBuf;
use std::time::Instant;

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::Editor;
use oso_core::window::WindowId;

use super::Composing;
use super::outputs::Waiting;
use crate::app::App;
use crate::app::sessions::hosting::native::{Native, draw, put_tail};
use crate::app::shell_command::text::{End, row_end};
use crate::commands::shell_command::in_background;
use crate::sessions::driver::event::command::may_hold_secret;
use crate::sessions::native::point::first_line;
use crate::sessions::native::render::{Rendered, shelled_rows};
use crate::sessions::native::rows::{Goes, How, Kind, Shelled};
use crate::sessions::native::tail::Part;
use crate::sessions::send::output::Output;
use crate::sessions::send::shell::{Press, SIGN, command, hides, spelled};
use crate::sessions::worker::SessionKey;

/// The most runs remembered that were handed over.
const MAX_RUNS: usize = 64;
/// The most buffers of a session's commands that ended kept.
const MAX_KEPT: usize = 8;
/// The most bytes they hold together.
const MAX_KEPT_BYTES: usize = 32 * 1024 * 1024;

/// A session's commands from its composer.
#[derive(Debug, Default)]
pub(super) struct Commands {
    next: u64,
    /// Those with no row yet, in the order they began.
    live: Vec<Live>,
    /// Some came back after a restart, and the session's earlier turns, which their rows stand below, are
    /// still to be read: a stopped session's are read only once its buffer is shown.
    before_past: bool,
    /// The buffers of all of them that are kept, by their numbers, the oldest first.
    buffers: Vec<(u64, BufferId)>,
    /// The draft that a press that ran nothing told, and what told it.
    told: Option<(BufferId, u64)>,
    /// What stands at the transcript's end is to be drawn again.
    stale: bool,
    /// Whether a blank line sets it apart, as drawn.
    gap: bool,
    /// Where each is there.
    places: Vec<(u64, Range<usize>)>,
    /// What they wrote, on its way to the session.
    pub(super) outputs: Vec<Waiting>,
    /// The runs of projects that the person handed over (ADR 0361, step 12), each by its number here.
    runs: Vec<(u64, Handed)>,
}

/// A run that was handed over: the buffer of its output, which run that was then, and whether all that it
/// wrote went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct Handed {
    pub(in crate::app) buffer: BufferId,
    pub(in crate::app) number: u64,
    pub(in crate::app) whole: bool,
}

#[derive(Debug)]
struct Live {
    shown: Shelled,
    began: Instant,
}

impl Commands {
    fn buffer(&self, number: u64) -> Option<BufferId> {
        (self.buffers.iter()).find_map(|(of, id)| (*of == number).then_some(*id))
    }

    /// Whether command `number` still runs.
    pub(super) fn runs(&self, number: u64) -> bool {
        (self.live.iter()).any(|live| live.shown.number == number && !live.shown.ended())
    }

    /// Command `number` as it stands at the transcript's end, if it has no row yet.
    pub(super) fn at_the_end(&self, number: u64) -> Option<&Shelled> {
        let live = self.live.iter().find(|live| live.shown.number == number);
        live.map(|live| &live.shown)
    }

    /// Takes `command`, which ended before a restart, as its newest, and gives its number. It gets its row as
    /// one that ended here does.
    pub(super) fn comes_back(&mut self, command: Shelled) -> u64 {
        self.next += 1;
        let shown = Shelled {
            number: self.next,
            ..command
        };
        let began = Instant::now();
        self.live.push(Live { shown, began });
        (self.stale, self.before_past) = (true, true);
        self.next
    }

    /// Takes `shown`, a run that ended and that `handed` tells, as its newest, and gives its number. It gets its
    /// row as a command that ended does.
    pub(super) fn takes_run(&mut self, shown: Shelled, handed: Handed) -> u64 {
        self.next += 1;
        let shown = Shelled {
            number: self.next,
            ..shown
        };
        let began = Instant::now();
        self.live.push(Live { shown, began });
        if self.runs.len() == MAX_RUNS {
            self.runs.remove(0);
        }
        self.runs.push((self.next, handed));
        self.stale = true;
        self.next
    }

    /// The numbers that the run `handed` has here.
    pub(super) fn numbers_of(&self, handed: Handed) -> impl Iterator<Item = u64> + '_ {
        (self.runs.iter()).filter_map(move |(number, it)| (*it == handed).then_some(*number))
    }

    /// The session's earlier turns are in, or will not be: rows can stand below them.
    fn past_is_in(&mut self) {
        self.before_past = false;
        self.stale = true;
    }

    /// Command `number` has no row yet: what stands for it says whether its output `goes`.
    pub(super) fn shows_goes(&mut self, number: u64, goes: Goes) {
        if let Some(live) = (self.live.iter_mut()).find(|live| live.shown.number == number) {
            live.shown.goes = goes;
            self.stale = true;
        }
    }

    /// Takes the buffers past what is kept out of it: the oldest of those that ended, but one that a
    /// window shows.
    fn let_go(&mut self, editor: &Editor) -> Vec<BufferId> {
        let size = |id| editor.buffer(id).map_or(0, |buffer| buffer.text().len());
        let (mut count, mut bytes, mut gone) = (0, 0, Vec::new());
        for &(number, id) in self.buffers.iter().rev() {
            if self.runs(number) {
                continue;
            }
            count += 1;
            bytes += size(id);
            let shown = (editor.windows()).any(|window| window.buffer() == id);
            if !shown && (count > MAX_KEPT || bytes > MAX_KEPT_BYTES) {
                gone.push(id);
            }
        }
        self.buffers.retain(|(_, id)| !gone.contains(id));
        gone
    }
}

impl Composing {
    /// The session's earlier turns are in, or will not be: its commands' rows can stand below them.
    pub(in crate::app::sessions::hosting::native) fn commands_past_is_in(&mut self) {
        self.shell.past_is_in();
    }

    /// The buffers of its session's commands.
    pub(in crate::app::sessions::hosting::native) fn command_buffers(&self) -> Vec<BufferId> {
        self.shell.buffers.iter().map(|(_, id)| *id).collect()
    }
}

/// The number of the command whose lines byte `offset` of `native`'s transcript is on.
fn command_on(native: &Native, offset: usize) -> Option<u64> {
    if let Some(row) = native.placed.row_at(offset) {
        return match &native.rows.rows().get(row)?.kind {
            Kind::Shelled(command) => Some(command.number),
            _ => None,
        };
    }
    let at = offset.checked_sub(native.part_place(Part::Shell).start)?;
    (native.composing.shell.places.iter())
        .find_map(|(number, place)| place.contains(&at).then_some(*number))
}

/// Where the first line of command `number` is in `native`'s transcript.
fn line_of(native: &Native, number: u64) -> Option<usize> {
    let shell = &native.composing.shell;
    if let Some((_, place)) = shell.places.iter().find(|(of, _)| *of == number) {
        let first = shell.gap || place.start > 0;
        return Some(native.part_place(Part::Shell).start + place.start + usize::from(first));
    }
    let rows = native.rows.rows();
    let row = rows
        .iter()
        .rposition(|row| matches!(&row.kind, Kind::Shelled(command) if command.number == number))?;
    Some(first_line(rows, &native.placed, row))
}

/// The windows whose point is on a command of `native`'s, and which: drawn again, point stays on it,
/// so that `d` never stops another.
fn windows_on(editor: &Editor, native: &Native) -> Vec<(WindowId, u64)> {
    (editor.windows())
        .filter(|window| window.buffer() == native.buffer)
        .filter_map(|window| {
            let at = window.selections.primary().cursor;
            Some((window.id(), command_on(native, at)?))
        })
        .collect()
}

fn stay_on(editor: &mut Editor, native: &Native, windows: Vec<(WindowId, u64)>) {
    for (id, number) in windows {
        let Some(window) = editor.window_by_id(id) else {
            continue;
        };
        if command_on(native, window.selections.primary().cursor) == Some(number) {
            continue;
        }
        let (mut selections, scroll) = (window.selections.clone(), window.scroll());
        if let Some(line) = line_of(native, number) {
            selections.move_primary(line);
            editor.restore_positions_in(id, selections, scroll);
        }
    }
}

/// The last lines of `buffer`, the newest first, read from its end.
fn last_lines(buffer: &Buffer) -> impl Iterator<Item = String> + '_ {
    let text = buffer.text();
    let end = text.offset_to_point(text.len());
    // Its last row is empty after a line break.
    let rows = if end.column == 0 {
        end.row
    } else {
        end.row + 1
    };
    (0..rows).rev().map(move |row| {
        let line = text.line_start(row)..text.line_start(row + 1);
        let line = text.slice(line).to_string();
        line.trim_end_matches('\n').to_owned()
    })
}

impl App {
    /// Whether `typed`, the draft of native session `key` in composer `id`, is a shell command, which
    /// then runs, or is told, or refused with why. `waited` for a dictation's fix, it is told: what
    /// the fix changed was not there at the press.
    pub(super) fn command_from_composer(
        &mut self,
        key: SessionKey,
        id: BufferId,
        typed: &str,
        waited: bool,
    ) -> bool {
        let Some(command) = command(typed) else {
            return false;
        };
        if let Err(why) = self.run_or_tell(key, id, command, waited) {
            // It may quote the command.
            self.editor.echo_withheld_text(why);
        }
        true
    }

    fn run_or_tell(
        &mut self,
        key: SessionKey,
        id: BufferId,
        command: &str,
        waited: bool,
    ) -> Result<(), String> {
        if cfg!(windows) {
            return Err("Shell commands are not supported on Windows yet".to_owned());
        }
        // It runs beside the conversation as it is.
        let command = in_background(command).unwrap_or_else(|| command.to_owned());
        if command.is_empty() {
            return Err("Type a command after the !".to_owned());
        }
        let directory = (self.hosting.table.directory(key).map(PathBuf::from))
            .ok_or("The session has no directory")?;
        let whole = self.composer_shows_all(id);
        let (send, pressed) = (
            (self.dispatcher).where_is(&self.editor, "native-composer-send"),
            self.dispatcher.pressed(),
        );
        let revision = (self.editor.buffer(id)).map_or(0, Buffer::revision);
        let typed = self.editor.is_chosen(id, &SIGN);
        let native = (self.hosting.natives.map.get_mut(&key)).ok_or("The session is gone")?;
        if native.composing.queue.editing().is_some() {
            return Err("A queued message is edited here: a space before ! keeps it text".into());
        }
        let shell = &mut native.composing.shell;
        let press = Press {
            typed,
            whole,
            hides: hides(&command),
            told: shell.told == Some((id, revision)),
            pressed,
            waited,
        };
        if !press.runs() {
            shell.told = Some((id, revision));
            let but = match (press.hides, whole) {
                (true, _) => ", with characters that do not show",
                (false, false) => ", more than the composer shows",
                (false, true) => "",
            };
            let home = self.editor.home();
            let place = crate::dispatch::abbreviated(&directory, home);
            return Err(format!(
                "{send} runs this in {place}{but}, a space before ! sends it as text: {}",
                spelled(&command)
            ));
        }
        self.run_command(key, command, directory);
        Ok(())
    }

    /// Whether the window that has the keys shows all of composer `id`'s text.
    fn composer_shows_all(&self, id: BufferId) -> bool {
        let (window, buffer) = self.editor.tiled();
        let mut screen = oso_core::window::Screen::default();
        self.editor.text_screen(&mut screen);
        let rows = screen.rows();
        window.buffer() == id
            && window.scroll().left == 0
            && rows.first().is_some_and(|row| row.start == 0)
            && rows
                .last()
                .is_some_and(|row| row.end == buffer.text().len())
    }

    /// Runs `command` in `directory`, with a hidden buffer of its own, and empties the composer.
    fn run_command(&mut self, key: SessionKey, command: String, directory: PathBuf) {
        let Some(session) = self.hosting.table.get(key).map(|s| s.name.clone()) else {
            return;
        };
        // Never the command: an agent whose restart is refused is told the buffer's name.
        let name = (1..)
            .map(|n| match n {
                1 => format!("*! {session}*"),
                n => format!("*! {session}*<{n}>"),
            })
            .find(|name| self.editor.shell_output_named(name).is_none())
            .unwrap_or_default();
        let output = self.editor.add_shell_output_buffer(name);
        if !self.start_composer_command(command.clone(), directory, output) {
            self.editor.remove_internal_buffer(output);
            return;
        }
        // One that may hold a secret is not written to the history's file.
        if may_hold_secret(&command) {
            self.set_composer_text(key, "");
        } else {
            self.sent_from_composer(key, &format!("! {command}"));
        }
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            let shell = &mut native.composing.shell;
            shell.next += 1;
            shell.told = None;
            shell.stale = true;
            shell.buffers.push((shell.next, output));
            shell.live.push(Live {
                shown: Shelled::new(shell.next, command),
                began: Instant::now(),
            });
        }
        self.sync_composer_commands();
        self.transcript_to_end(key);
        self.request_redraw();
    }

    /// The command in `buffer` wrote more, if a session's composer ran it, and with `end` ended so.
    pub(in crate::app) fn composer_command_wrote(&mut self, buffer: BufferId, end: Option<&End>) {
        // Also of a session that a terminal goes on with.
        let natives = &mut self.hosting.natives;
        for native in natives.map.values_mut().chain(natives.aside.values_mut()) {
            let shell = &mut native.composing.shell;
            let number = (shell.buffers.iter()).find_map(|(n, id)| (*id == buffer).then_some(*n));
            let live = (shell.live.iter_mut()).find(|live| Some(live.shown.number) == number);
            let Some(live) = live else {
                continue;
            };
            let buffer = self.editor.buffer(buffer);
            // Killed, it shows what it last did.
            if let Some(buffer) = buffer {
                live.shown.wrote(last_lines(buffer));
            }
            let mut output = None;
            if let Some(end) = end {
                let (well, said) = row_end(end);
                // A buffer killed took what goes with it.
                output = buffer.map(|it| Output::of(&live.shown.command, it.text(), said.clone()));
                live.shown.how = How::Ended {
                    well,
                    said,
                    millis: u64::try_from(live.began.elapsed().as_millis()).unwrap_or(u64::MAX),
                };
            }
            if let Some((number, output)) = number.zip(output) {
                let goes = shell.output_waits(number, &output, native.driver);
                shell.shows_goes(number, goes);
                (self.editor).set_session_outputs_held(native.buffer, shell.held());
            }
            shell.stale = true;
        }
    }

    /// After each event: the commands that ended get their rows once no turn goes on, the others are
    /// drawn at the transcript's end if they changed, and buffers past what is kept go.
    pub(in crate::app::sessions::hosting::native) fn sync_composer_commands(&mut self) {
        let mut gone = Vec::new();
        let mut drew = false;
        let natives = &mut self.hosting.natives;
        for native in natives.map.values_mut().chain(natives.aside.values_mut()) {
            let shell = &mut native.composing.shell;
            if shell.live.is_empty() && !shell.stale {
                continue;
            }
            if self.editor.buffer(native.buffer).is_none() {
                continue;
            }
            // Its earlier turns come before.
            let waits = native.composing.busy
                || shell.before_past
                || native.notes_after_past.is_some()
                || native.rows.sending().len() > 0;
            let ended: Vec<Shelled> = match waits {
                true => Vec::new(),
                false => (shell.live.extract_if(.., |live| live.shown.ended()))
                    .map(|live| live.shown)
                    .collect(),
            };
            shell.stale |= !ended.is_empty();
            let changes: Vec<_> = ended.into_iter().map(|c| native.rows.shelled(c)).collect();
            let gap = native.rows.gap_next() || native.rows.sending().len() > 0;
            let shell = &mut native.composing.shell;
            if !shell.stale && shell.gap == gap {
                continue;
            }
            (shell.stale, shell.gap) = (false, gap);
            let (rendered, places) = match shell.live.is_empty() {
                true => (Rendered::default(), Vec::new()),
                false => shelled_rows(shell.live.iter().map(|live| &live.shown), gap),
            };
            gone.extend(shell.let_go(&self.editor));
            let on = windows_on(&self.editor, native);
            native.composing.shell.places = places;
            // Out of the end before its row stands above it.
            let runs = rendered.runs();
            put_tail(&mut self.editor, native, Part::Shell, rendered.text, runs);
            draw(&mut self.editor, native, changes);
            stay_on(&mut self.editor, native, on);
            drew = true;
        }
        for id in gone {
            self.editor.remove_internal_buffer(id);
        }
        if drew {
            self.request_redraw();
        }
    }

    /// The number of the command whose lines byte `offset` of native session `key`'s transcript is on.
    pub(super) fn command_at(&self, key: SessionKey, offset: usize) -> Option<u64> {
        command_on(self.hosting.natives.map.get(&key)?, offset)
    }

    /// `RET` on a command's row shows all it wrote. Whether point is on one.
    pub(super) fn shell_row_opens(&mut self, key: SessionKey, offset: Option<usize>) -> bool {
        let Some(number) = offset.and_then(|at| self.command_at(key, at)) else {
            return false;
        };
        let shell = (self.hosting.natives.map.get(&key)).map(|native| &native.composing.shell);
        let run = shell.and_then(|shell| shell.runs.iter().find(|(of, _)| *of == number));
        if let Some(&(_, run)) = run {
            let kept = self.editor.buffer(run.buffer).is_some();
            if kept && self.editor.run_number(run.buffer) == Some(run.number) {
                self.show_run(run.buffer);
            } else {
                (self.editor).message("The run is no longer kept");
            }
            return true;
        }
        let output = (shell.and_then(|shell| shell.buffer(number)))
            .filter(|id| self.editor.buffer(*id).is_some());
        match output {
            Some(output) => self.show_output(output),
            None => (self.editor).message("The whole output is no longer kept"),
        }
        true
    }

    /// `d` on a command's row stops it, and a second one kills it; of one that ended, it takes the output
    /// out of the next message. Whether point is on one.
    pub(super) fn shell_row_stops(&mut self, key: SessionKey, offset: Option<usize>) -> bool {
        let Some(number) = offset.and_then(|at| self.command_at(key, at)) else {
            return false;
        };
        let shell =
            (self.hosting.natives.map.get_mut(&key)).map(|native| &mut native.composing.shell);
        if shell.as_ref().is_none_or(|shell| !shell.runs(number)) {
            self.output_out(key, number);
            return true;
        }
        let Some((shell, buffer)) = shell.and_then(|s| s.buffer(number).map(|id| (s, id))) else {
            self.editor.message("The command ended");
            return true;
        };
        let live = (shell.live.iter_mut()).find(|live| live.shown.number == number);
        match live.map(|live| &mut live.shown.how) {
            Some(how @ How::Running) => {
                *how = How::Stopping;
                shell.stale = true;
                self.stop_command_in(buffer, false);
                self.sync_composer_commands();
            }
            Some(How::Stopping) => self.stop_command_in(buffer, true),
            Some(How::Ended { .. }) | None => self.editor.message("The command ended"),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_buffers_that_ended_stay_and_those_that_run_do_not_count() {
        let mut editor = Editor::default();
        let mut commands = Commands::default();
        for number in 1..=12 {
            let id = editor.add_shell_output_buffer(format!("*! s*<{number}>"));
            commands.buffers.push((number, id));
            let mut shown = Shelled::new(number, "true".into());
            if number > 2 {
                shown.how = How::Ended {
                    well: true,
                    said: "done".into(),
                    millis: 1,
                };
            }
            let began = Instant::now();
            commands.live.push(Live { shown, began });
        }
        let gone = commands.let_go(&editor).len();
        let kept: Vec<u64> = commands.buffers.iter().map(|(number, _)| *number).collect();
        assert_eq!(gone, 2);
        assert_eq!(kept, [1, 2, 5, 6, 7, 8, 9, 10, 11, 12]);
        // One more ends, and a window shows the oldest: it stays while it does.
        let shown = commands.buffers[2].1;
        editor.show(shown);
        let id = editor.add_shell_output_buffer("*! s*<13>");
        commands.buffers.push((13, id));
        assert!(commands.let_go(&editor).is_empty());
        editor.show(id);
        assert_eq!(commands.let_go(&editor), [shown]);
    }

    #[test]
    fn the_last_lines_are_read_from_the_end() {
        for (text, last) in [("a\nb\n", ["b", "a"]), ("a\nb", ["b", "a"])] {
            let buffer = Buffer::from_text("x", text);
            assert_eq!(last_lines(&buffer).collect::<Vec<_>>(), last);
        }
        assert_eq!(last_lines(&Buffer::from_text("x", "")).count(), 0);
    }
}
