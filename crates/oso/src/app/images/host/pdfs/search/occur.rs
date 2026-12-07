//! A PDF's occur list (ADR 0231, step 6c), as pdf-tools' `pdf-occur`: `M-s o` reads a regexp, or
//! a string, in a prompt that offers the last one, and `*PDF-Occur*` lists each match in the
//! PDF's text with the line it is on, after its page, as the pages are searched; its keys show
//! a line's match, marked, in the PDF's window. `M-s o` in a search's prompt lists the search's
//! string, as its regex finds it.
//!
//! Must not depend on: the helper's client, or how a frame is drawn; the pages' texts are the
//! search's, which a view asks for.
//!
//! - One list, made once and written again for each pattern, as pdf-tools' is; it shows in
//!   another window, the PDF's staying selected, as Emacs's occur does.
//! - The pages are searched in order, through a view of the PDF, the search under way asking
//!   first, within the search's budget an event. The list is written again at most every
//!   [`WRITE_EVERY`] while they are, and once more when they are done; its windows' cursors
//!   stay on their lines.
//! - At most [`MOST_HITS`] matches are listed, and the header says when it stopped there.
//! - A pattern is compiled as query-replace's: the regex crate's syntax, its limits and smart
//!   case. A string is matched as it is.
//! - The list is kept from agents while the PDF's buffer is (5d-1's fix), as it holds the PDF's
//!   text. Nothing here logs the text or the pattern.
//! - The match shown stays marked while its page shows, until a search starts or another is
//!   shown. A list of a PDF changed since, or killed, shows nothing and says so.

use std::time::{Duration, Instant};

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{OccurAct, compile_regex};
use oso_core::minibuffer::{Kind, PromptId, cut_to};
use oso_core::selection::SelectionSet;
use oso_core::syntax::{Highlight, Highlights};
use oso_core::window::WindowId;
use regex::Regex;

use super::super::super::super::super::App;
use super::found::{Found, each_match};
use super::texts::Texts;
use super::{BUDGET, next_page};
use crate::commands::{PDF_OCCUR_ANSWER, PDF_OCCUR_HISTORY};

mod lines;

use lines::Listed;

/// The most matches a list holds.
const MOST_HITS: usize = 10_000;
/// The least time between two writes of the list while its pages are searched.
const WRITE_EVERY: Duration = Duration::from_millis(200);
/// The most cells of the last pattern the prompt says it offers.
const DEFAULT_CELLS: usize = 40;

/// The occur list, if any, and what `M-s o` reads.
#[derive(Default)]
pub(in crate::app::images) struct Occurs {
    /// The prompt open for a pattern, and the PDF's window and buffer it is for, and whether it
    /// reads a string.
    reading: Option<(PromptId, WindowId, BufferId, bool)>,
    /// The last pattern listed, which the prompt offers.
    last: Option<String>,
    list: Option<List>,
}

/// The list, and the PDF it lists.
struct List {
    buffer: BufferId,
    /// The PDF's window it last showed a match in, or the one `M-s o` was typed in.
    window: WindowId,
    pdf: BufferId,
    revision: u64,
    job: Job,
    /// The match shown in the PDF's window, and whether it is still to be scrolled into view.
    shown: Option<(usize, bool)>,
    /// When it was last written, and whether it changed since.
    written: Option<Instant>,
    changed: bool,
}

/// The pages being searched, and what they matched.
pub(super) struct Job {
    regex: Regex,
    pages: u32,
    /// The next page to search, from 0: none once all are, or the list stopped.
    next: Option<u32>,
    hits: Vec<(Found, Listed)>,
    stopped: bool,
}

impl Job {
    /// A search of `pages` pages for `regex`, from the first.
    pub(super) fn new(regex: Regex, pages: u32) -> Self {
        Self {
            regex,
            pages,
            next: (pages > 0).then_some(0),
            hits: Vec::new(),
            stopped: false,
        }
    }

    /// Searches the next pages of `pdf` at `revision` whose texts `texts` holds, until one's is
    /// to be read or `deadline` passes. Says whether it searched any.
    pub(super) fn go_on(
        &mut self,
        texts: &mut Texts,
        (pdf, revision): (BufferId, u64),
        deadline: Instant,
    ) -> bool {
        let mut searched = false;
        while let Some(page) = self.next {
            let Some(text) = texts.get(pdf, revision, page) else {
                break;
            };
            searched = true;
            let room = MOST_HITS - self.hits.len();
            let found = each_match(&self.regex, &text, room.saturating_add(1));
            self.stopped = found.len() > room;
            for (at, found) in found.into_iter().take(room) {
                let (line, mark) = lines::line_of(&text.text, at);
                self.hits.push((found, Listed { page, line, mark }));
            }
            self.next = next_page(page, false, self.pages).filter(|_| !self.stopped);
            if Instant::now() >= deadline {
                break;
            }
        }
        searched
    }

    /// The pages still to be searched.
    pub(super) fn left(&self) -> u32 {
        self.next.map_or(0, |next| self.pages - next)
    }
}

impl Occurs {
    /// The page whose text the list waits for: of its PDF, at its revision.
    pub(super) fn wanted(&self) -> Option<(BufferId, u64, u32)> {
        let list = self.list.as_ref()?;
        Some((list.pdf, list.revision, list.job.next?))
    }

    /// The areas of the match shown in `window`'s view of `pdf` at `revision` on `page`, if any.
    pub(super) fn shown_on(
        &self,
        (window, pdf, revision): (WindowId, BufferId, u64),
        page: u32,
    ) -> Option<&Found> {
        let list = self.list.as_ref()?;
        let (hit, _) = list.shown?;
        let (found, listed) = list.job.hits.get(hit)?;
        let ours = (list.window, list.pdf, list.revision) == (window, pdf, revision);
        (ours && listed.page == page).then_some(found)
    }

    /// Marks no match: a search started.
    pub(super) fn hide_shown(&mut self) {
        if let Some(list) = &mut self.list {
            list.shown = None;
        }
    }
}

impl App {
    /// What a key of the occur list asked, from `window`, which shows `buffer`: the PDF's for
    /// `M-s o` and its prompt, the list's for the rest.
    pub(in super::super) fn occur_act(
        &mut self,
        window: WindowId,
        buffer: BufferId,
        act: OccurAct,
    ) {
        match act {
            OccurAct::Read { literal } => self.read_occur(window, buffer, literal),
            OccurAct::Start { pattern } => self.start_occur(window, buffer, pattern),
            OccurAct::FromSearch => self.occur_from_search(),
            OccurAct::Goto => self.show_occurrence(window, buffer, true),
            OccurAct::View => self.show_occurrence(window, buffer, false),
            OccurAct::Again => self.occur_again(buffer),
        }
    }

    /// Opens `M-s o`'s prompt over `window`'s view of `pdf`, offering the last pattern.
    fn read_occur(&mut self, window: WindowId, pdf: BufferId, literal: bool) {
        let occurs = &self.images.kept.searches.occur;
        let label = if literal {
            "List lines containing string"
        } else {
            "List lines matching regexp"
        };
        let label = match &occurs.last {
            Some(last) => {
                let (shown, cut) = cut_to(last, DEFAULT_CELLS);
                format!("{label} (default {shown}{cut}): ")
            }
            None => format!("{label}: "),
        };
        let default = occurs.last.clone();
        let kind = Kind::Text {
            history: Some(PDF_OCCUR_HISTORY),
        };
        let opened = self
            .dispatcher
            .read_for_host(&mut self.editor, PDF_OCCUR_ANSWER, |editor| {
                let prompt = editor.open_prompt(label, kind)?;
                if !literal {
                    // A regexp that does not compile keeps the prompt open, saying why.
                    editor.prompt_takes_regexp();
                }
                Ok(prompt)
            });
        let Some(prompt) = opened else {
            return;
        };
        if let Some(default) = default {
            self.editor.offer_prompt_default(prompt, default);
        }
        self.images.kept.searches.occur.reading = Some((prompt, window, pdf, literal));
        self.request_redraw();
    }

    /// Lists the lines of `window`'s PDF `pdf` that match `pattern`, read in `M-s o`'s prompt,
    /// or the last pattern if empty.
    fn start_occur(&mut self, window: WindowId, pdf: BufferId, pattern: String) {
        let occurs = &mut self.images.kept.searches.occur;
        let literal = (occurs.reading.take())
            .is_some_and(|(_, read_in, of, literal)| (read_in, of) == (window, pdf) && literal);
        let pattern = match (pattern.is_empty(), &occurs.last) {
            (false, _) => pattern,
            (true, Some(last)) => last.clone(),
            (true, None) => return self.editor.message("No pattern given"),
        };
        let compiled = if literal {
            compile_regex(&regex::escape(&pattern))
        } else {
            compile_regex(&pattern)
        };
        match compiled {
            Ok(regex) => {
                self.images.kept.searches.occur.last = Some(pattern);
                self.list_occur(window, pdf, regex);
            }
            Err(why) => self.editor.message(why),
        }
    }

    /// `M-s o` in a search's prompt, which its command ends as `RET` does: ends the search
    /// where it is, and lists what its string finds, as the search last read it.
    fn occur_from_search(&mut self) {
        let Some(search) = &mut self.images.kept.searches.search else {
            return;
        };
        search.done = true;
        let (window, pdf) = (search.window, search.finder.buffer);
        let found = (search.finder.regex.clone()).map(|regex| (regex, search.finder.typed.clone()));
        self.end_pdf_search(true);
        let Some((regex, typed)) = found else {
            return self.editor.message("No string to list");
        };
        self.images.kept.searches.occur.last = Some(typed);
        self.list_occur(window, pdf, regex);
    }

    /// `g` in the list: lists its pattern again, in the PDF as it is now.
    fn occur_again(&mut self, buffer: BufferId) {
        let Some(list) = self.occur_list(buffer) else {
            return;
        };
        let (pdf, window, regex) = (list.pdf, list.window, list.job.regex.clone());
        if self.editor.buffer(pdf).is_none() {
            return self.editor.message("PDF buffer was killed");
        }
        let Some(window) = self.pdf_window_for((pdf, window), true) else {
            return;
        };
        self.list_occur(window, pdf, regex);
    }

    /// Starts the list of what `regex` finds in `window`'s view of `pdf`, written into the list
    /// buffer made once, shown but not selected.
    fn list_occur(&mut self, window: WindowId, pdf: BufferId, regex: Regex) {
        let revision = self
            .editor
            .buffer(pdf)
            .map(oso_core::buffer::Buffer::revision);
        let pages = (self.images.pdfs.iter())
            .find(|view| view.buffer == pdf && Some(view.revision) == revision)
            .and_then(|view| view.pages);
        let (Some(revision), Some(pages)) = (revision, pages) else {
            return self.editor.message("The PDF's pages are not read yet");
        };
        let occurs = &mut self.images.kept.searches.occur;
        let kept = (occurs.list.as_ref().map(|list| list.buffer))
            .filter(|buffer| self.editor.buffer(*buffer).is_some());
        let buffer = kept.unwrap_or_else(|| {
            let buffer = (self.editor).add_internal_buffer("*PDF-Occur*", Mode::PdfOccur);
            self.editor.set_wraps(buffer, false);
            buffer
        });
        super::super::lists::follow_pdf_for_agents(&mut self.editor, pdf, buffer);
        self.images.kept.searches.occur.list = Some(List {
            buffer,
            window,
            pdf,
            revision,
            job: Job::new(regex, pages),
            shown: None,
            written: None,
            changed: true,
        });
        self.display_list(buffer, false);
        self.sync_pdf_occur();
        self.request_redraw();
    }

    /// The list, if `buffer` is its buffer; else says so.
    fn occur_list(&mut self, buffer: BufferId) -> Option<&List> {
        let ours = |list: &&List| list.buffer == buffer;
        if !(self.images.kept.searches.occur.list.as_ref()).is_some_and(|list| ours(&list)) {
            self.editor.message("Not in a PDF's occur list");
        }
        self.images.kept.searches.occur.list.as_ref().filter(ours)
    }

    /// `RET`, `C-o` or `SPC` in `window`, the list's: shows its line's match in the PDF's window,
    /// marked, and selects that window if `select`.
    fn show_occurrence(&mut self, window: WindowId, buffer: BufferId, select: bool) {
        let Some(list) = self.occur_list(buffer) else {
            return;
        };
        let (pdf, last, revision, count) =
            (list.pdf, list.window, list.revision, list.job.hits.len());
        let current = self
            .editor
            .buffer(pdf)
            .map(oso_core::buffer::Buffer::revision);
        match current {
            None => return self.editor.message("PDF buffer was killed"),
            Some(current) if current != revision => {
                return self
                    .editor
                    .message("The PDF changed since it was listed: g lists it again");
            }
            Some(_) => {}
        }
        // The header is the first line; each line after it is a match.
        let Some(hit) = (self.point_row(window).checked_sub(1)).filter(|hit| *hit < count) else {
            return self.editor.message("No match on this line");
        };
        let Some(pdf_window) = self.pdf_window_for((pdf, last), true) else {
            return;
        };
        let Some(list) = &mut self.images.kept.searches.occur.list else {
            return;
        };
        list.window = pdf_window;
        list.shown = Some((hit, true));
        let page = list.job.hits[hit].1.page;
        self.show_pdf_page(pdf_window, pdf, page);
        if select {
            self.editor.select_window(pdf_window);
        }
        self.sync_pdf_occur();
        self.request_redraw();
    }

    /// After each event and each answer: searches the pages it can, writes the list when it
    /// may, and scrolls the match shown into view; a list whose PDF changed or went stops.
    pub(in crate::app::images) fn sync_pdf_occur(&mut self) {
        let super::Searches { texts, occur, .. } = &mut self.images.kept.searches;
        let Some(list) = &mut occur.list else {
            return;
        };
        if self.editor.buffer(list.buffer).is_none() {
            occur.list = None;
            return;
        }
        let current =
            (self.editor.buffer(list.pdf)).is_some_and(|pdf| pdf.revision() == list.revision);
        if !current {
            list.shown = None;
            if list.job.next.take().is_some() {
                list.changed = true;
            }
        } else if list
            .job
            .go_on(texts, (list.pdf, list.revision), Instant::now() + BUDGET)
        {
            list.changed = true;
        }
        let done = list.job.next.is_none();
        let due = (list.written).is_none_or(|written| written.elapsed() >= WRITE_EVERY);
        let write = list.changed && (done || due);
        let mut redraw = list.changed;
        if let Some((hit, reveal)) = &mut list.shown {
            let page = list
                .job
                .hits
                .get(*hit)
                .map(|(found, listed)| (found.start(), listed.page));
            let view = (self.images.pdfs.iter_mut()).find(|view| {
                (view.window, view.buffer, view.revision) == (list.window, list.pdf, list.revision)
            });
            match (page, view) {
                (Some((area, page)), Some(view)) if view.page == page => {
                    if *reveal && view.reveal(area) {
                        *reveal = false;
                        redraw = true;
                    }
                }
                // Its page or its view is not shown yet.
                (Some(_), _) if *reveal => {}
                _ => list.shown = None,
            }
        }
        if write {
            self.write_occur();
        }
        if redraw {
            self.request_redraw();
        }
    }

    /// Writes the list into its buffer, its windows' cursors kept on their lines, and its
    /// matches highlighted; and says when its pages are all searched.
    fn write_occur(&mut self) {
        let Some(list) = &mut self.images.kept.searches.occur.list else {
            return;
        };
        let name = self.editor.buffer(list.pdf).map_or("", |pdf| pdf.name());
        let listed: Vec<Listed> = list
            .job
            .hits
            .iter()
            .map(|(_, listed)| listed.clone())
            .collect();
        let (text, marks) = lines::lay_out(
            name,
            list.job.pages,
            &listed,
            list.job.left(),
            list.job.stopped,
        );
        let finished = list.job.next.is_none();
        list.written = Some(Instant::now());
        list.changed = false;
        let buffer = list.buffer;
        let count = listed.len();
        let row = |cursor: usize| {
            (self.editor.buffer(buffer)).map_or(0, |shown| shown.text().offset_to_point(cursor).row)
        };
        let rows: Vec<(WindowId, usize)> = (self.editor.windows())
            .filter(|window| window.buffer() == buffer)
            .map(|window| (window.id(), row(window.selections.primary().cursor)))
            .collect();
        self.editor.set_internal_text(buffer, &text);
        let mut highlights = Highlights::new(text.len());
        for mark in marks.into_iter().filter(|mark| !mark.is_empty()) {
            highlights.replace(mark.clone(), [(mark.len(), Some(Highlight::Match))]);
        }
        let _ = self.editor.set_internal_highlights(buffer, highlights);
        for (window, row) in rows {
            let Some((shown, of)) = self.editor.window_mut_of(window) else {
                continue;
            };
            let rows = of.text().line_count();
            let start = of.text().line_start(row.min(rows.saturating_sub(1)));
            shown.selections = SelectionSet::new(start);
        }
        if finished {
            let plural = if count == 1 { "" } else { "es" };
            self.editor
                .message(format!("Occur search finished with {count} match{plural}"));
        }
    }
}

#[cfg(test)]
mod tests;
