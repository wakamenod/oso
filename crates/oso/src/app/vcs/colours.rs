//! Syntax colours in status buffers' hunks from the app (ADR 0127, step 1d): each status's
//! thread gets a handle on the syntax threads while highlighting is on, the reports of its
//! hunks' sides go back to it, and the lines its windows show are told to it when they change.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here parses, decodes or
//! lays out: the status's thread does, and the UI thread hands reports and lines on, and puts
//! a paint in at O(1).
//!
//! - A thread gets a handle only while highlighting is on, and loses it when it turns off,
//!   which closes every document it opened and paints its hunks back in their diff faces.
//! - What windows show is told as the lines of the text put in, found with two seeks a window,
//!   only when they or the text changed, and never while a text waits to go in.
//! - A paint goes in only over the text it was laid over: one of an older text is dropped, and
//!   one of a text that waits replaces that text's highlights.

use std::ops::Range;

use oso_core::rope::Rope;
use oso_core::syntax::Highlights;
use oso_syntax::{Language, Refused, Report};

use super::super::App;
use super::super::syntax::{Documents, SyntaxKey};
use crate::review::view::Highlighter;
use crate::vcs::Request;
use crate::vcs::colours::Colour;

/// What a status's thread was last told of colours.
#[derive(Default)]
pub(super) struct Told {
    /// Whether highlighting was on at the last look.
    lock: bool,
    /// Whether it has a highlighter.
    on: bool,
    /// The generation of the text and the lines of it that windows show.
    shown: Option<(u64, Vec<Range<usize>>)>,
}

/// A status's handle on the syntax threads: its hunks' keys are its own.
struct HunkHighlighter {
    documents: Documents<SyntaxKey>,
    /// The start of the status's thread the keys are of.
    serial: u64,
}

impl Highlighter for HunkHighlighter {
    fn open(
        &self,
        key: u64,
        language: Language,
        verdict: oso_core::buffer::Verdict,
        text: Rope,
        shown: Vec<Range<usize>>,
    ) -> Result<(), Refused> {
        let key = SyntaxKey::Hunk(self.serial, key);
        self.documents.open(key, language, verdict, text, shown)
    }

    fn show(&self, key: u64, shown: Vec<Range<usize>>) {
        self.documents
            .show(SyntaxKey::Hunk(self.serial, key), shown);
    }

    fn close(&self, key: u64) {
        self.documents.close(SyntaxKey::Hunk(self.serial, key));
    }
}

impl App {
    /// Hands each status's thread a highlighter while highlighting is on, or takes it back,
    /// and tells it the lines its windows show when they changed.
    pub(super) fn sync_git_colours(&mut self) {
        if self.gits.open.is_empty() {
            return;
        }
        let on = self.editor.font_lock();
        let mut ranges = std::mem::take(&mut self.gits.ranges);
        self.editor.shown_ranges(&mut ranges);
        for index in 0..self.gits.open.len() {
            if self.gits.open[index].worker.is_none() {
                continue;
            }
            if on != self.gits.open[index].colours.lock {
                let documents = if on { self.unowned_documents() } else { None };
                let open = &mut self.gits.open[index];
                let serial = open.serial;
                let highlighter = documents.map(|documents| {
                    Box::new(HunkHighlighter { documents, serial }) as Box<dyn Highlighter>
                });
                open.colours = Told {
                    lock: on,
                    on: highlighter.is_some(),
                    shown: None,
                };
                ask(open, Colour::Highlighter(highlighter));
            }
            let open = &mut self.gits.open[index];
            if !open.colours.on || open.waiting.is_some() {
                continue;
            }
            let Some(buffer) = self.editor.buffer(open.buffer) else {
                continue;
            };
            let text = buffer.text();
            let lines: Vec<Range<usize>> = (ranges.iter())
                .filter(|(shown, _)| *shown == open.buffer)
                .map(|(_, range)| {
                    let first = text.offset_to_point(range.start).row;
                    first..text.offset_to_point(range.end).row + 1
                })
                .collect();
            let generation = open.shown_generation;
            let same = (open.colours.shown.as_ref())
                .is_some_and(|(of, told)| *of == generation && *told == lines);
            if !same {
                open.colours.shown = Some((generation, lines.clone()));
                ask(open, Colour::Shown { generation, lines });
            }
        }
        self.gits.ranges = ranges;
    }

    /// Hands a report of a status's hunk to its thread; one of a thread gone is dropped.
    pub(in crate::app) fn git_hunk_reported(&mut self, serial: u64, report: Report<u64>) {
        let open = self.gits.open.iter().find(|open| open.serial == serial);
        let Some(worker) = open.and_then(|open| open.worker.as_ref()) else {
            // Its highlights may be a large hunk's: freed off the UI thread.
            return self.freer.free(report);
        };
        worker.ask(Request::Colour(Colour::Syntax(report)));
    }

    /// Puts in a paint of the status at `index`'s text of `generation`.
    pub(super) fn git_painted(&mut self, index: usize, generation: u64, highlights: Highlights) {
        let open = &mut self.gits.open[index];
        if generation != open.shown_generation {
            return self.freer.free(highlights);
        }
        if let Some(waiting) = open.waiting.as_mut() {
            let replaced = std::mem::replace(&mut waiting.highlights, highlights);
            return self.freer.free(replaced);
        }
        let buffer = open.buffer;
        let refused = self.editor.set_git_highlights(buffer, highlights);
        self.freer.free(refused);
        if self
            .editor
            .windows()
            .any(|window| window.buffer() == buffer)
        {
            self.request_redraw();
        }
    }
}

/// Tells the status's thread `colour`.
fn ask(open: &super::Open, colour: Colour) {
    if let Some(worker) = &open.worker {
        worker.ask(Request::Colour(colour));
    }
}
