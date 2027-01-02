//! Reading the indentation of a buffer's file from its own text (ADR 0392): which buffers are
//! read, the reading the host runs on a thread, and what a buffer does with its answer.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads: the host takes each
//! [`IndentJob`], runs it, and gives [`Editor::indent_read`] what it found. A command that comes
//! before the answer runs the job itself, as it may indent a line, or save and move the whole
//! file, by the wrong width.
//!
//! A buffer that may hold secrets is not read, as agents may ask where its indentation came
//! from. One read while it held none keeps the answer.

use super::{Rules, reindenting};
use crate::buffer::{Buffer, BufferId, Mode};
use crate::editor::Editor;
use crate::indent::{self, Settings};
use crate::rope::Rope;

/// Whether files are read, the readings to run, and those without an answer.
#[derive(Default)]
pub(in crate::editor) struct Readings {
    off: bool,
    next: u64,
    jobs: Vec<IndentJob>,
    waiting: Vec<IndentJob>,
}

/// The reading of one buffer's text, over an O(1) snapshot, for the host to run on a thread. It
/// has no `Debug`, so that its text cannot reach a log.
#[derive(Clone)]
pub struct IndentJob {
    serial: u64,
    buffer: BufferId,
    text: Rope,
    reader: Reader,
    /// The setting the buffer has without it.
    otherwise: Settings,
}

/// How a text is read.
#[derive(Clone, Copy)]
enum Reader {
    /// By its mode's rules, which move its lines.
    Rules(Rules),
    /// As YAML, whose lines no rules move.
    Yaml,
}

/// What an [`IndentJob`] found.
#[derive(Clone, Copy, Debug)]
pub struct IndentRead {
    serial: u64,
    buffer: BufferId,
    found: Option<Settings>,
}

impl IndentJob {
    /// Reads the text. It takes a few milliseconds at most, whatever the text's size.
    #[must_use]
    pub fn run(&self) -> IndentRead {
        IndentRead {
            serial: self.serial,
            buffer: self.buffer,
            found: match self.reader {
                Reader::Rules(rules) => indent::from_text(&self.text, rules, self.otherwise),
                Reader::Yaml => indent::yaml_from_text(&self.text, self.otherwise),
            },
        }
    }
}

/// How to read `buffer`'s text, or none if it is not read: one with no file, still
/// loading, that may hold secrets, whose EditorConfig gives a size, or whose mode's rules reindent no
/// line, but for YAML, and one in Go, Dart or dune, whose formatters allow one width.
fn reader_of(buffer: &Buffer) -> Option<Reader> {
    let one_width = matches!(buffer.mode(), Mode::Go | Mode::Dart | Mode::Dune);
    let may = buffer.path().is_some()
        && buffer.loading().is_none()
        && !buffer.is_secret()
        && !sized_by_editorconfig(buffer)
        && !buffer.withheld_from_agents();
    let reader = if buffer.mode() == Mode::Yaml && !buffer.is_internal() {
        Some(Reader::Yaml)
    } else {
        reindenting(buffer).map(Reader::Rules)
    };
    reader.filter(|_| may && !one_width)
}

/// Whether the EditorConfig files of `buffer` give it a size, over which its text says nothing.
fn sized_by_editorconfig(buffer: &Buffer) -> bool {
    (buffer.editorconfig()).is_some_and(|applied| applied.properties().indent_size().is_some())
}

impl Editor {
    /// Turns reading files' own indentation on, as it is at first, or off, `[indent] from-text`.
    /// Every buffer is read, or takes its mode's indentation back.
    pub fn set_indent_from_text(&mut self, on: bool) {
        if on != self.indents.readings.off {
            return;
        }
        self.indents.readings = Readings {
            off: !on,
            next: self.indents.readings.next,
            ..Readings::default()
        };
        let ids: Vec<BufferId> = self.buffers().map(|(id, _)| id).collect();
        for id in ids {
            if on {
                self.read_indent(id);
            } else {
                self.take_indent(id, None);
            }
        }
    }

    /// Has the indentation of `id` read from its text, as the host does once a file's whole text
    /// came from the disk and is judged. What an earlier reading found stays until the answer.
    pub fn read_indent(&mut self, id: BufferId) {
        let readings = &mut self.indents.readings;
        readings.jobs.retain(|job| job.buffer != id);
        readings.waiting.retain(|job| job.buffer != id);
        if readings.off {
            return;
        }
        let Some((buffer, reader)) = self
            .buffer(id)
            .and_then(|buffer| Some((buffer, reader_of(buffer)?)))
        else {
            return;
        };
        let text = buffer.text().clone();
        let otherwise = self.indent_of(buffer, None).0;
        let readings = &mut self.indents.readings;
        readings.next += 1;
        let job = IndentJob {
            serial: readings.next,
            buffer: id,
            text,
            reader,
            otherwise,
        };
        readings.jobs.push(job.clone());
        readings.waiting.push(job);
    }

    /// Has the indentation of `id` read, if nothing was found in its text before: once the
    /// EditorConfig files of a new name are read, which may give no size where the old ones did.
    pub(super) fn read_indent_unless_read(&mut self, id: BufferId) {
        if (self.buffer(id)).is_some_and(|buffer| buffer.indent_in_text().is_none()) {
            self.read_indent(id);
        }
    }

    /// The readings to run since the last call, for the host.
    pub fn take_indent_jobs(&mut self) -> Vec<IndentJob> {
        std::mem::take(&mut self.indents.readings.jobs)
    }

    /// Takes in what a reading found, unless a later one of its buffer was asked for, or a save
    /// did not wait for it.
    pub fn indent_read(&mut self, read: IndentRead) {
        let waiting = &mut self.indents.readings.waiting;
        let before = waiting.len();
        waiting.retain(|job| job.serial != read.serial);
        if waiting.len() < before {
            self.take_indent(read.buffer, read.found);
        }
    }

    /// Reads the indentation of `id` here and now, if its answer is still to come: before a command,
    /// which may indent by it, so that no file gets two widths, and as a mode is set by hand.
    pub fn settle_indent(&mut self, id: BufferId) {
        let waiting = &self.indents.readings.waiting;
        if let Some(job) = waiting.iter().find(|job| job.buffer == id) {
            let read = job.run();
            self.indent_read(read);
        }
    }

    /// Gives `id` the indentation `found` in its text, or none.
    fn take_indent(&mut self, id: BufferId, found: Option<Settings>) {
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_indent_in_text(found);
        }
        self.give_mode_indent(id);
    }
}

#[cfg(test)]
mod tests;
