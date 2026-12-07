//! What a PDF's searches share with the frame and the helper (ADR 0231, steps 6b and 6c): the
//! page whose text a view asks for next, the answers, the marks a page shows, and what agents
//! learn of them.
//!
//! Must not depend on: the helper's client but its answers, or how a frame is drawn.
//!
//! - The search under way asks first; the occur list's pages wait until it asks for none.
//! - The marks of the occur list's match shown come after the search's, in the current face.

use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::window::WindowId;
use oso_render::{Face, ImageMark};
use oso_view::client::Answer;
use oso_view::message::PageText;

use super::super::super::super::pages::{List, PdfView};
use super::found::Found;
use super::{MOST_MARKS, Searches};

impl Searches {
    /// Wants `view` to ask for the text of the page the search waits for, if it is of the
    /// search's buffer, asks for nothing, and no view of the buffer, `texting` says, asks for
    /// a page's text already.
    pub(in crate::app::images::host::pdfs) fn give(&self, view: &mut PdfView, texting: bool) {
        if texting || view.wants.is_some() || view.listing.is_some() {
            return;
        }
        let ours = |(buffer, revision, _): &(BufferId, u64, u32)| {
            view.buffer == *buffer && view.revision == *revision
        };
        let search = (self.search.as_ref().map(|search| &search.finder))
            .map(|search| (search.buffer, search.revision, search.wanted))
            .filter(|(buffer, revision, _)| ours(&(*buffer, *revision, 0)));
        let wanted = (search.and_then(|(buffer, revision, page)| Some((buffer, revision, page?))))
            .or_else(|| self.occur.wanted().filter(ours));
        if let Some((buffer, revision, page)) = wanted
            && !self.texts.holds(buffer, revision, page)
        {
            view.wants = Some(List::Text(page));
        }
    }

    /// Takes in `answer`, the text of `page` of `buffer` at `revision`: a page whose text could
    /// not be read is searched as one with none.
    pub(in crate::app::images::host::pdfs) fn answered(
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
    /// `revision` is of: the search's, the current one first and in its own face; then the
    /// occur list's match shown, in the current one's.
    pub(in crate::app::images::host::pdfs) fn mark(
        &self,
        shown: (WindowId, BufferId, u64),
        page: Option<u32>,
        marks: &mut Vec<ImageMark>,
    ) {
        let Some(page) = page else {
            return;
        };
        self.mark_search(shown, page, marks);
        if let Some(found) = self.occur.shown_on(shown, page) {
            let room = MOST_MARKS.saturating_sub(marks.len());
            marks.extend(areas(found, Face::SearchCurrent).take(room));
        }
    }

    /// Adds to `marks` the search's matches on `page` of `window`'s picture of `buffer` at
    /// `revision`, the current one first and in its own face.
    fn mark_search(
        &self,
        (window, buffer, revision): (WindowId, BufferId, u64),
        page: u32,
        marks: &mut Vec<ImageMark>,
    ) {
        let Some(search) = &self.search else {
            return;
        };
        let search = (search.window == window).then_some(&search.finder);
        let Some(search) =
            search.filter(|search| (search.buffer, search.revision) == (buffer, revision))
        else {
            return;
        };
        let Some((_, found)) = search.found.iter().find(|(each, _)| *each == page) else {
            return;
        };
        let current = search
            .current
            .and_then(|(on, at)| (on == page).then_some(at));
        let current = current.and_then(|at| found.get(at).map(|found| (at, found)));
        let first = current.map(|(_, found)| areas(found, Face::SearchCurrent));
        let rest = (found.iter().enumerate())
            .filter(|(at, _)| current.is_none_or(|(current, _)| current != *at))
            .flat_map(|(_, found)| areas(found, Face::SearchMatch));
        marks.extend(first.into_iter().flatten().chain(rest).take(MOST_MARKS));
    }

    /// What the agent channel says of the search of `buffer` on `page`, the page a window
    /// shows: how many matches it has and which is current, from 1; nothing of the string or
    /// of the text.
    pub(in crate::app::images::host::pdfs) fn counts(
        &self,
        buffer: BufferId,
        page: u32,
    ) -> serde_json::Value {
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
    pub(in crate::app::images::host::pdfs) fn forget(&mut self, alive: impl Fn(BufferId) -> bool) {
        self.texts.forget(alive);
    }
}

/// The marks of `found`'s areas in `face`.
fn areas(found: &Found, face: Face) -> impl Iterator<Item = ImageMark> + '_ {
    (found.areas.iter()).map(move |area| ImageMark { area: *area, face })
}
