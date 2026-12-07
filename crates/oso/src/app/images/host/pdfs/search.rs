//! A search in a PDF (ADR 0231, step 6b), as pdf-tools' isearch: `C-s` or `C-r` in a PDF's
//! window reads a string in a prompt, and as it is typed the window shows the nearest match,
//! marked apart from the others on its page; `C-s` and `C-r` in the prompt go to the next
//! match and the one before, on through the pages, `RET` ends the search there, and `C-g` ends
//! it as the window was.
//!
//! Must not depend on: the helper's client but its answers, or how a frame is drawn; a view
//! asks for the pages' texts, and the frame reads the marks.
//!
//! - What the string looks for is the editor's ([`oso_core::editor::Editor::page_find`]): the
//!   string, or with migemo, every string its pattern matches, with smart case; a space finds
//!   any run of white space, line breaks too. Its regex is built within the crate's limits.
//! - The first match is the nearest at or after the window's top left, or for `C-r` before its
//!   bottom right; a longer string keeps the match where it was if it still matches there.
//! - Past a page's last match, the pages after it are read one at a time, through a view of the
//!   buffer, until one has a match; past the last page the search fails, and the next `C-s`
//!   goes round from the first: the prompt says "Failing" and "Wrapped", and "Searching" after
//!   eight pages without a match.
//! - The pages' texts are untrusted: nothing here logs or shows them, and the state says only
//!   how many matches the page shown has and which is current.
//! - It ends with its prompt: with `RET` where it is, the page it ended on going in the
//!   window's history after the one it began on; otherwise as the window was, its page, fit
//!   and scroll. It ends at once when its window, buffer or view goes, or the buffer loads
//!   again.

use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::PdfSearch;
use oso_core::minibuffer::{Kind, PromptId};
use oso_core::window::WindowId;
use oso_render::{Face, ImageMark};
use oso_view::client::Answer;
use oso_view::message::PageText;
use regex::Regex;

use super::super::super::super::App;
use super::super::super::pages::{List, Mark, PdfView};
use crate::commands::{PDF_SEARCH_ANSWER, PDF_SEARCH_HISTORY};

mod clear;
mod found;
mod texts;

use found::{Found, from_match, matches, nearest};
use texts::Texts;

/// The most bytes of a string searched for: a longer one is not.
const MOST_TYPED: usize = 4096;
/// The longest one event spends looking through pages whose texts are read.
const BUDGET: Duration = Duration::from_millis(2);
/// The pages looked through without a match before the prompt says so.
const SAY_SEARCHING: u32 = 8;
/// The most steps asked while pages are looked through that are kept.
const MOST_STEPS: usize = 16;
/// The most pages whose matches a search keeps.
const MOST_FOUND: usize = 64;
/// The most marks drawn on a page, as the renderer draws.
const MOST_MARKS: usize = 192;

/// The search under way, if any, and the pages' texts read.
#[derive(Default)]
pub(in crate::app::images) struct Searches {
    texts: Texts,
    search: Option<Search>,
}

/// A search under way.
struct Search {
    window: WindowId,
    prompt: PromptId,
    /// Where the window was when it began, which `C-g` shows again.
    start: Mark,
    start_page: u32,
    /// The revision of the prompt's text when it was last read.
    read_at: Option<u64>,
    /// `RET` ended it.
    done: bool,
    /// What the prompt was last told.
    said: &'static str,
    /// Its prompt was floated low, clear of a match (step 6b-2).
    low: bool,
    finder: Finder,
}

/// What a search found, and where it looks next: of one buffer at one revision.
struct Finder {
    buffer: BufferId,
    revision: u64,
    /// The way it goes now.
    backward: bool,
    /// The string last read, and what it finds: `None` with nothing typed or past the limits.
    typed: String,
    regex: Option<Regex>,
    /// The matches of each page looked at, for the string last read.
    found: Vec<(u32, Arc<[Found]>)>,
    /// The page of the match current, from 0, and which of its matches it is.
    current: Option<(u32, usize)>,
    /// The current match is to be scrolled into view.
    reveal: bool,
    /// The pages being looked through.
    walk: Option<Walk>,
    /// The steps asked while pages are looked through, `true` for backward.
    steps: Vec<bool>,
    /// The page whose text it waits for.
    wanted: Option<u32>,
    failing: bool,
    wrapped: bool,
}

/// Pages being looked through for a match.
#[derive(Clone, Copy, Debug)]
struct Walk {
    page: u32,
    backward: bool,
    /// Where on its first page it looks from; from the page's start or end with none.
    from: Option<(f32, f32)>,
    /// The pages looked through without a match.
    looked: u32,
}

impl Finder {
    /// A search of `buffer` at `revision` that goes backward if `backward`, with nothing typed.
    fn new(buffer: BufferId, revision: u64, backward: bool) -> Self {
        Self {
            buffer,
            revision,
            backward,
            typed: String::new(),
            regex: None,
            found: Vec::new(),
            current: None,
            reveal: false,
            walk: None,
            steps: Vec::new(),
            wanted: None,
            failing: false,
            wrapped: false,
        }
    }

    /// The matches of `page`, if its text is read.
    fn matches_on(&mut self, texts: &mut Texts, page: u32) -> Option<Arc<[Found]>> {
        if let Some((_, found)) = self.found.iter().find(|(each, _)| *each == page) {
            return Some(Arc::clone(found));
        }
        let text = texts.get(self.buffer, self.revision, page)?;
        let found: Arc<[Found]> = match &self.regex {
            Some(regex) => matches(regex, &text).into(),
            None => Arc::from([]),
        };
        if self.found.len() >= MOST_FOUND {
            self.found.clear();
        }
        self.found.push((page, Arc::clone(&found)));
        Some(found)
    }

    /// Takes in `typed`, which `regex` finds: a new string looks again from the match current,
    /// or with none, from `corner` of the window's page.
    fn retype(&mut self, typed: String, regex: Option<Regex>, corner: (u32, (f32, f32))) {
        let from = self.current.and_then(|(page, at)| {
            let found = self.found.iter().find(|(each, _)| *each == page)?;
            Some((page, from_match(found.1.get(at)?, self.backward)))
        });
        self.typed = typed;
        self.regex = regex;
        self.found.clear();
        self.current = None;
        self.steps.clear();
        self.failing = false;
        self.walk = self.regex.as_ref().map(|_| {
            let (page, from) = from.unwrap_or(corner);
            Walk {
                page,
                backward: self.backward,
                from: Some(from),
                looked: 0,
            }
        });
    }

    /// Goes to the next match, or the one before if `backward`, of a PDF of `pages` pages: the
    /// first step the other way only turns the search round, and one after a failure goes
    /// round from the first page or the last.
    fn step(&mut self, texts: &mut Texts, backward: bool, pages: u32) {
        if self.regex.is_none() {
            return;
        }
        if backward != self.backward {
            self.backward = backward;
            if self.current.is_some() && !self.failing {
                return;
            }
        }
        if self.failing {
            self.failing = false;
            self.wrapped = true;
            self.walk = Some(Walk {
                page: if backward { pages.saturating_sub(1) } else { 0 },
                backward,
                from: None,
                looked: 0,
            });
            return;
        }
        let Some((page, at)) = self.current else {
            return;
        };
        let count = self.matches_on(texts, page).map_or(0, |found| found.len());
        let next = if backward {
            at.checked_sub(1)
        } else {
            Some(at + 1).filter(|next| *next < count)
        };
        if let Some(next) = next {
            self.current = Some((page, next));
            self.reveal = true;
            return;
        }
        match next_page(page, backward, pages) {
            Some(page) => {
                self.walk = Some(Walk {
                    page,
                    backward,
                    from: None,
                    looked: 0,
                });
            }
            None => self.failing = true,
        }
    }

    /// Looks through the pages of its walk, of `pages` pages, until one has a match, or one's
    /// text is to be read, or `deadline` passes; then the steps asked meanwhile.
    fn go_on(&mut self, texts: &mut Texts, pages: u32, deadline: Instant) {
        while let Some(mut walk) = self.walk {
            let Some(found) = self.matches_on(texts, walk.page) else {
                self.wanted = Some(walk.page);
                return;
            };
            let at = match walk.from {
                Some(point) => nearest(&found, point, walk.backward),
                None if walk.backward => found.len().checked_sub(1),
                None => (!found.is_empty()).then_some(0),
            };
            if let Some(at) = at {
                self.current = Some((walk.page, at));
                self.reveal = true;
                self.walk = None;
                break;
            }
            match next_page(walk.page, walk.backward, pages) {
                Some(page) => {
                    walk.page = page;
                    walk.from = None;
                    walk.looked += 1;
                    self.walk = Some(walk);
                }
                None => {
                    self.walk = None;
                    self.failing = true;
                }
            }
            if Instant::now() >= deadline {
                return;
            }
        }
        self.wanted = None;
        while self.walk.is_none() && !self.steps.is_empty() {
            let backward = self.steps.remove(0);
            self.step(texts, backward, pages);
        }
        if self.walk.is_some() && Instant::now() < deadline {
            self.go_on(texts, pages, deadline);
        }
    }

    /// What the prompt says of it.
    fn says(&self) -> &'static str {
        if self.regex.is_none() && !self.typed.is_empty() {
            "The string is too long to search"
        } else if self.failing {
            "Failing"
        } else if self.walk.is_some_and(|walk| walk.looked >= SAY_SEARCHING) {
            "Searching…"
        } else if self.wrapped {
            "Wrapped"
        } else {
            ""
        }
    }
}

/// The page after `page`, or before if `backward`, of `pages` pages, if any.
fn next_page(page: u32, backward: bool, pages: u32) -> Option<u32> {
    if backward {
        page.checked_sub(1)
    } else {
        page.checked_add(1).filter(|next| *next < pages)
    }
}

impl Searches {
    /// Wants `view` to ask for the text of the page the search waits for, if it is of the
    /// search's buffer, asks for nothing, and no view of the buffer, `texting` says, asks for
    /// a page's text already.
    pub(super) fn give(&self, view: &mut PdfView, texting: bool) {
        let Some(search) = self.search.as_ref().map(|search| &search.finder) else {
            return;
        };
        let ours = view.buffer == search.buffer && view.revision == search.revision;
        if !ours || texting || view.wants.is_some() || view.listing.is_some() {
            return;
        }
        if let Some(page) = search.wanted
            && !self.texts.holds(search.buffer, search.revision, page)
        {
            view.wants = Some(List::Text(page));
        }
    }

    /// Takes in `answer`, the text of `page` of `buffer` at `revision`: a page whose text could
    /// not be read is searched as one with none.
    pub(super) fn answered(
        &mut self,
        (buffer, revision, page): (BufferId, u64, u32),
        answer: Answer,
    ) {
        let text = match answer {
            Answer::Text(text) => text,
            _ => PageText::default(),
        };
        self.texts.put((buffer, revision, page), Arc::new(text));
    }

    /// Adds to `marks` the matches on `page`, the page `window`'s picture of `buffer` at
    /// `revision` is of, the current one first and in its own face.
    pub(super) fn mark(
        &self,
        (window, buffer, revision): (WindowId, BufferId, u64),
        page: Option<u32>,
        marks: &mut Vec<ImageMark>,
    ) {
        let Some(search) = &self.search else {
            return;
        };
        let ours = search.window == window;
        let search = &search.finder;
        let ours = ours && search.buffer == buffer && search.revision == revision;
        let Some(page) = page.filter(|_| ours) else {
            return;
        };
        let Some((_, found)) = search.found.iter().find(|(each, _)| *each == page) else {
            return;
        };
        let current = search
            .current
            .and_then(|(on, at)| (on == page).then_some(at));
        let current = current.and_then(|at| found.get(at).map(|found| (at, found)));
        fn areas(found: &Found, face: Face) -> impl Iterator<Item = ImageMark> + '_ {
            (found.areas.iter()).map(move |area| ImageMark { area: *area, face })
        }
        let first = current.map(|(_, found)| areas(found, Face::SearchCurrent));
        let rest = (found.iter().enumerate())
            .filter(|(at, _)| current.is_none_or(|(current, _)| current != *at))
            .flat_map(|(_, found)| areas(found, Face::SearchMatch));
        marks.extend(first.into_iter().flatten().chain(rest).take(MOST_MARKS));
    }

    /// What the agent channel says of the search of `buffer` on `page`, the page a window
    /// shows: how many matches it has and which is current, from 1; nothing of the string or
    /// of the text.
    pub(super) fn counts(&self, buffer: BufferId, page: u32) -> serde_json::Value {
        let search = self.search.as_ref().map(|search| &search.finder);
        let Some(search) = search.filter(|search| search.buffer == buffer) else {
            return serde_json::Value::Null;
        };
        let found = search.found.iter().find(|(each, _)| *each == page);
        let current = search
            .current
            .and_then(|(on, at)| (on == page).then_some(at + 1));
        serde_json::json!({
            "matches": found.map(|(_, found)| found.len()),
            "current": current,
            "failing": search.failing,
        })
    }

    /// Lets go of the texts of buffers `alive` says are gone.
    pub(super) fn forget(&mut self, alive: impl Fn(BufferId) -> bool) {
        self.texts.forget(alive);
    }
}

impl App {
    /// What a PDF's search command asked of `window`'s view of `buffer`.
    pub(super) fn pdf_search(&mut self, window: WindowId, buffer: BufferId, asked: PdfSearch) {
        match asked {
            PdfSearch::Start { backward } => self.start_pdf_search(window, buffer, backward),
            PdfSearch::Step { backward } => {
                // What was typed before the key is read first: a new string drops the steps
                // asked before it, not this one.
                self.sync_pdf_search();
                if let Some(search) = &mut self.images.kept.searches.search
                    && search.finder.steps.len() < MOST_STEPS
                {
                    search.finder.steps.push(backward);
                }
            }
            PdfSearch::Done => {
                if let Some(search) = &mut self.images.kept.searches.search {
                    search.done = true;
                }
            }
        }
        self.sync_pdf_search();
    }

    /// Opens the search's prompt over `window`'s view of the PDF `buffer`, once its pages are
    /// counted.
    fn start_pdf_search(&mut self, window: WindowId, buffer: BufferId, backward: bool) {
        self.end_pdf_search(false);
        let view = (self.images.pdfs.iter())
            .find(|view| view.window == window && view.buffer == buffer && view.pages.is_some());
        let Some((revision, start, start_page)) =
            view.map(|view| (view.revision, view.mark(), view.page))
        else {
            return self.editor.message("The PDF's pages are not read yet");
        };
        let label = if backward {
            "I-search backward: "
        } else {
            "I-search: "
        };
        let kind = Kind::Text {
            history: Some(PDF_SEARCH_HISTORY),
        };
        let opened = self
            .dispatcher
            .read_for_host(&mut self.editor, PDF_SEARCH_ANSWER, |editor| {
                editor.open_prompt(label, kind)
            });
        let Some(prompt) = opened else {
            return;
        };
        self.images.kept.searches.search = Some(Search {
            window,
            prompt,
            start,
            start_page,
            read_at: None,
            done: false,
            said: "",
            low: false,
            finder: Finder::new(buffer, revision, backward),
        });
        self.dispatcher.set_pdf_search(Some(prompt));
        self.request_redraw();
    }

    /// After each event and each answer: the search ends with its prompt, its window, its
    /// buffer or its view; else it reads a new string, takes the steps asked, looks on through
    /// the pages it can, and shows the match current.
    pub(in crate::app) fn sync_pdf_search(&mut self) {
        let Some(search) = &self.images.kept.searches.search else {
            return;
        };
        let (window, buffer, revision) =
            (search.window, search.finder.buffer, search.finder.revision);
        let shown =
            (self.editor.windows()).any(|each| each.id() == window && each.buffer() == buffer);
        let current = (self.editor.buffer(buffer)).is_some_and(|each| each.revision() == revision);
        let view = (self.images.pdfs.iter()).position(|view| {
            view.window == window && view.buffer == buffer && view.revision == revision
        });
        let (true, true, Some(view)) = (shown, current, view) else {
            self.images.kept.searches.search = None;
            self.dispatcher.set_pdf_search(None);
            return;
        };
        let prompt = (self.editor.prompts().iter()).find(|p| p.id() == search.prompt);
        let Some(prompt) = prompt else {
            let done = search.done;
            return self.end_pdf_search(done);
        };
        let read = (self.editor.buffer(prompt.buffer())).map(|text| (text.revision(), text));
        let typed = read
            .filter(|(at, _)| Some(*at) != search.read_at)
            .map(|(at, text)| (at, text.text().to_string()));
        if let Some(typed) = typed {
            self.search_typed(typed, view);
        }
        let pages = self.images.pdfs[view].pages.unwrap_or(0);
        let Searches { texts, search } = &mut self.images.kept.searches;
        let Some(Search {
            prompt: own,
            said: told,
            finder: search,
            ..
        }) = search
        else {
            return;
        };
        let wanted = search.wanted;
        search.go_on(texts, pages, Instant::now() + BUDGET);
        let pdf = &mut self.images.pdfs[view];
        let mut moved = false;
        if let Some((page, at)) = search.current
            && search.reveal
        {
            pdf.show_found(page);
            let area = (search.found.iter())
                .find(|(each, _)| *each == page)
                .and_then(|(_, found)| found.get(at).map(Found::start));
            search.reveal = area.is_some_and(|area| !pdf.reveal(area));
            moved = true;
        }
        let said = search.says();
        let tell = (said != *told).then_some(said);
        *told = said;
        // A walk paused within its budget goes on after the next frame.
        let more = search.walk.is_some() && search.wanted.is_none();
        let asks = search.wanted != wanted;
        let own = *own;
        if let Some(said) = tell
            && self.editor.prompt().map(|prompt| prompt.id()) == Some(own)
        {
            self.editor.prompt_says(said);
        }
        if moved {
            self.clear_found(view);
        }
        if moved || more || asks || tell.is_some() {
            self.request_redraw();
        }
    }

    /// Takes in `typed`, the prompt's text at its revision `at`, if it changed, where the PDF's
    /// view `view` shows the window's page.
    fn search_typed(&mut self, (at, typed): (u64, String), view: usize) {
        let Some(search) = &self.images.kept.searches.search else {
            return;
        };
        let changed = typed != search.finder.typed;
        let regex = if changed && typed.len() <= MOST_TYPED {
            self.editor.page_find(&typed).and_then(|find| find.regex())
        } else {
            None
        };
        let pdf = &self.images.pdfs[view];
        let corner = (pdf.page, pdf.corner(search.finder.backward));
        let Some(search) = &mut self.images.kept.searches.search else {
            return;
        };
        search.read_at = Some(at);
        if changed {
            search.finder.retype(typed, regex, corner);
        }
    }

    /// Ends the search under way, if any: with `keep` where it is, the page it ended on in the
    /// window's history after the one it began on; else as the window was when it began.
    fn end_pdf_search(&mut self, keep: bool) {
        let Some(search) = self.images.kept.searches.search.take() else {
            return;
        };
        self.dispatcher.set_pdf_search(None);
        let pair = (search.window, search.finder.buffer);
        let revision = search.finder.revision;
        let view = (self.images.pdfs.iter_mut())
            .find(|view| (view.window, view.buffer) == pair && view.revision == revision);
        if let Some(view) = view {
            if !keep {
                // The page it began on is one of the PDF's.
                let _ = view.jump(search.start);
            } else if view.page != search.start_page {
                view.searched_to();
            }
        }
        if let Some(path) = self.editor.buffer(pair.1).and_then(|buffer| buffer.path()) {
            let path = path.to_path_buf();
            self.images.note_place(pair, &path);
        }
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests;
