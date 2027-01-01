//! `run-send` (ADR 0361, step 12): the person hands the last run of a project to a session, with their next
//! message there.
//!
//! Must not depend on: how the session shows or keeps it, which `composer/handed.rs` does, or the words around
//! what goes, which `send/output.rs` has.
//!
//! - It is the person's key alone. No agent asks for a run, and none learns that one was handed to another.
//! - What goes is how the tests did and those that failed, else the errors of a run that failed, each with its
//!   place; all that the run wrote if that was asked for or there is neither. Nothing of a run that goes on goes.
//! - A command that a secret was yanked into never goes, nor what it wrote.
//! - What can be refused before a session is asked for, is. The run is looked at again once it was picked.

use std::collections::HashMap;
use std::time::Duration;

use oso_core::buffer::BufferId;
use oso_core::minibuffer::PromptId;
use oso_core::rope::Rope;

use super::ended::failures;
use super::list::said;
use super::view::KEYS;
use super::{App, End};
use crate::app::sessions::Handed;
use crate::app::shell_command::text::row_end;
use crate::commands::runs::SEND_TO;
use crate::git::printable;
use crate::sessions::native::rows::{How, MAX_LINES, Shelled};
use crate::sessions::send::output::{Output, RunPart};

/// The most errors that go, each on a line.
const MAX_ERRORS: usize = 200;
/// The most characters of a path that goes.
const MAX_PATH: usize = 400;

/// How a run ended, for the row of one that is handed over.
#[derive(Debug)]
struct Ended {
    /// Which run it was: its buffer is the next one's too.
    number: u64,
    how: How,
    /// The line that its output ends in, which is oso's own.
    line: String,
}

/// What is kept for handing runs over.
#[derive(Debug, Default)]
pub(super) struct Sending {
    /// How the last run ended in each buffer.
    ended: HashMap<BufferId, Ended>,
    /// The run that waits for a session to be picked, and the prompt that asks.
    asked: Option<(PromptId, Handed)>,
}

impl App {
    /// Notes how the run in `run` ended, after `took`, with `line` as its last; `passed` says whether it did well.
    pub(super) fn note_ended(
        &mut self,
        run: BufferId,
        (end, passed): (&End, bool),
        took: Duration,
        line: String,
    ) {
        let Some(number) = self.editor.run_number(run) else {
            return;
        };
        let (well, said) = match row_end(end) {
            // The program ended with 0, and its tests did not do well.
            (true, _) if !passed => (false, "failed".to_owned()),
            row => row,
        };
        let how = How::Ended {
            well,
            said,
            millis: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
        };
        let buffers = &self.editor;
        (self.runs.sending.ended).retain(|id, _| buffers.buffer(*id).is_some());
        (self.runs.sending.ended).insert(run, Ended { number, how, line });
    }

    /// `run-send`: asks which session gets the last run of the root of `buffer`, if it can be handed over.
    pub(super) fn ask_send(&mut self, buffer: BufferId, whole: bool) {
        let Some(run) = self.last_run(buffer) else {
            return self.no_run();
        };
        let number = match self.can_go(run) {
            Ok(number) => number,
            Err(why) => return self.editor.echo(why),
        };
        let Some(prompt) = self.open_host_prompt(SEND_TO) else {
            return;
        };
        let handed = Handed {
            buffer: run,
            number,
            whole,
        };
        self.runs.sending.asked = Some((prompt, handed));
    }

    /// The number of the run in `run`, if it ended and may go; else why not.
    fn can_go(&self, run: BufferId) -> Result<u64, &'static str> {
        let goes_on =
            (self.shells.runs.iter()).any(|of| of.buffer == run && of.compiling.is_some());
        if goes_on {
            return Err("The run goes on: send it once it ended");
        }
        let number = self.editor.run_number(run);
        let ended = self.runs.sending.ended.get(&run);
        let number = (number.filter(|number| ended.is_some_and(|ended| ended.number == *number)))
            .ok_or("This run did not start: there is nothing to send")?;
        let (_, _, secret) =
            (self.editor.run_command(&self.editor.run_root(run))).ok_or("This run is gone")?;
        let withheld = self.editor.buffer(run).is_none_or(|of| of.is_secret());
        if secret || withheld {
            return Err("Not sent: a secret was yanked into this run's command");
        }
        Ok(number)
    }

    /// The person picked the session `name` for the run that waits.
    pub(super) fn send_picked(&mut self, name: &str) {
        let Some((_, handed)) = self.runs.sending.asked.take() else {
            return;
        };
        if let Err(why) = self.send_run(name, handed) {
            self.editor.echo(why);
        }
    }

    fn send_run(&mut self, name: &str, handed: Handed) -> Result<(), String> {
        let run = handed.buffer;
        if self.can_go(run)? != handed.number {
            return Err("Another run began meanwhile: send that one".to_owned());
        }
        let key = (self.session_named(name)).ok_or_else(|| format!("No session {name}"))?;
        if !self.hosting.natives.has(key) {
            let name = self.hosting.table().get(key).map_or(name, |of| &of.name);
            return Err(format!(
                "Not sent: {name} runs in a terminal, and a run waits only in a composer of oso's"
            ));
        }
        let root = self.editor.run_root(run);
        let (directory, command, _) = self.editor.run_command(&root).ok_or("This run is gone")?;
        let command = command.trim_end().to_owned();
        let elsewhere = self.hosting.table().directory(key) != Some(directory);
        let place = elsewhere.then(|| printable(&directory.to_string_lossy(), MAX_PATH));
        let (part, text) = self.part_of(handed, &command);
        let how = (self.runs.sending.ended.get(&run)).map(|ended| ended.how.clone());
        let Some(how @ How::Ended { .. }) = how else {
            return Err("This run is gone".to_owned());
        };
        let said = match &how {
            How::Ended { said, .. } => said.clone(),
            How::Running | How::Stopping => String::new(),
        };
        let output = Output::of_run(&command, (part, &text), said, place);
        let row = Shelled::of_run(command, first_lines(&text), how);
        self.hand_run_to(key, handed, (row, &output))?;
        Ok(())
    }

    /// What goes of the run that `handed` tells, whose command is `command`, and which part of it that is.
    fn part_of(&self, handed: Handed, command: &str) -> (RunPart, Rope) {
        let run = handed.buffer;
        if !handed.whole {
            if let Some(tests) = self.tests_of(run, command) {
                return (RunPart::Tests, tests);
            }
            // One that did well may have written what reads as an error: that is no failure of its.
            let how = (self.runs.sending.ended.get(&run)).map(|ended| &ended.how);
            let failed = matches!(how, Some(How::Ended { well: false, .. }));
            let errors = if failed {
                self.errors_of(run)
            } else {
                String::new()
            };
            if !errors.is_empty() {
                return (RunPart::Errors, Rope::from(errors.as_str()));
            }
        }
        let text = (self.editor.buffer(run)).map_or_else(Rope::default, |of| of.text().clone());
        let line = (self.runs.sending.ended.get(&run)).map_or("", |ended| ended.line.as_str());
        (
            RunPart::Whole,
            without(&text, &format!("$ {command}\n"), line),
        )
    }

    /// How the tests of the run in `run` did and those that failed, as `*tests: NAME*` has them: without the
    /// command above them, and the keys below.
    fn tests_of(&self, run: BufferId, command: &str) -> Option<Rope> {
        let view = self.editor.buffer(self.editor.run_view(run)?)?.text();
        Some(without(view, &format!("{command}\n"), KEYS))
    }

    /// The errors of the run in `run`, a line for each: its place, and what was said of it.
    fn errors_of(&self, run: BufferId) -> String {
        let places = self.editor.run_places(run);
        let Some(text) = self.editor.buffer(run).map(|of| of.text()) else {
            return String::new();
        };
        let errors = failures(places);
        let mut out = String::new();
        for error in errors.iter().take(MAX_ERRORS) {
            let Some(place) = error.first().and_then(|at| places.get(*at)) else {
                continue;
            };
            let path = match &place.directory {
                Some(of) if !place.path.starts_with('/') => format!("{of}/{}", place.path),
                _ => place.path.clone(),
            };
            out.push_str(&printable(&path, MAX_PATH));
            out.push_str(&format!(":{}", place.line));
            if let Some(column) = place.column {
                out.push_str(&format!(":{column}"));
            }
            out.push_str(&format!(": {}\n", said(text, place)));
        }
        let more = errors.len().saturating_sub(MAX_ERRORS);
        if more > 0 {
            out.push_str(&format!("{more} more errors\n"));
        }
        out
    }

    /// Lets go of the run that waits once the prompt that asks for its session closed.
    pub(super) fn drop_send(&mut self) {
        let closed = |(prompt, _): &(PromptId, Handed)| !self.is_open(*prompt);
        if self.runs.sending.asked.as_ref().is_some_and(closed) {
            self.runs.sending.asked = None;
        }
    }
}

/// The first lines of `text`, as many as a row holds and one more.
fn first_lines(text: &Rope) -> impl Iterator<Item = String> + '_ {
    let rows = text.max_point().row + usize::from(text.max_point().column > 0);
    (0..rows.min(MAX_LINES + 1)).map(|row| {
        // No more of a long line than a row can show.
        let start = text.line_start(row);
        let end = text.line_end(row).min(start + 4096);
        let end = text.clip_offset(end, oso_core::sum_tree::Bias::Left);
        text.slice(start..end).to_string()
    })
}

/// `text` without `head`, if it starts with that, and without `line`, if that is its last.
fn without(text: &Rope, head: &str, line: &str) -> Rope {
    let is = |from: usize, what: &str| {
        let to = from + what.len();
        to <= text.len() && text.chunks_in_range(from..to).collect::<String>() == what
    };
    let start = if is(0, head) { head.len() } else { 0 };
    let ends = |tail: &str| {
        let from = text.len().checked_sub(tail.len())?;
        (!tail.trim().is_empty() && from >= start && is(from, tail)).then_some(from)
    };
    let end = ends(line).or_else(|| ends(&format!("{line}\n")));
    text.slice(start..end.unwrap_or(text.len()))
}

#[cfg(test)]
mod tests;
