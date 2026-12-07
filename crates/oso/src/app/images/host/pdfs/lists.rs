//! What the helper read of each PDF buffer beside its pages (ADR 0231, step 5d): its page
//! labels, asked for once a view counted its pages, which `M-g l`'s prompt completes; its
//! outline, asked for when `o` wants it; and the outline buffers built from it.
//!
//! Must not depend on: the viewer or the editor's windows; a view asks for a list through its
//! own slot and hands back the answer.
//!
//! - Both are kept by buffer and revision: a revert reads them again.
//! - A list a view asked for whose view went away is asked for again by another.
//! - Each label is listed once, at its first page, with that page from 1 as its annotation.
//! - A buffer that lists a PDF's text, as its outline does, is kept from the agent channel
//!   while the PDF's own buffer is: it may hold secrets, or it is withheld.

use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::editor::Editor;
use oso_core::window::WindowId;
use oso_view::client::Answer;
use oso_view::message::OutlineEntry;

use super::super::super::pages::{List, PdfView};

/// Where one of a PDF's lists is.
#[derive(Clone, Debug, Default)]
enum Read<T> {
    #[default]
    Unasked,
    /// To be asked for, by the next view of its buffer that may ask.
    Wanted,
    /// Asked for by the view of this slot.
    Asked(u64),
    In(T),
    /// The helper read none.
    Failed,
}

/// What the helper read of one revision of one PDF buffer.
struct Listed {
    buffer: BufferId,
    revision: u64,
    labels: Read<Arc<[Candidate]>>,
    outline: Read<Arc<[OutlineEntry]>>,
    /// The window `o` was typed in, and whether the outline is selected once shown, while it is
    /// read.
    show: Option<(WindowId, bool)>,
}

/// One line of an outline buffer: the page its entry goes to, from 0, and its depth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Line {
    pub(super) page: Option<u32>,
    pub(super) depth: u8,
}

/// An outline buffer and the PDF it lists.
#[derive(Clone, Debug)]
pub(super) struct OutlineBuffer {
    pub(super) buffer: BufferId,
    pub(super) pdf: BufferId,
    /// The PDF's window it goes to, as last chosen.
    pub(super) window: WindowId,
    /// The PDF's revision it was built from.
    pub(super) revision: u64,
    pub(super) lines: Vec<Line>,
}

/// The lists of every PDF buffer, and the outline buffers.
#[derive(Default)]
pub(in crate::app::images) struct Lists {
    of: Vec<Listed>,
    pub(super) buffers: Vec<OutlineBuffer>,
}

impl Lists {
    /// The lists of `buffer` at `revision`, made empty if new; those of its other revisions go.
    fn entry(&mut self, buffer: BufferId, revision: u64) -> &mut Listed {
        self.of
            .retain(|listed| listed.buffer != buffer || listed.revision == revision);
        let at = match self.of.iter().position(|listed| listed.buffer == buffer) {
            Some(at) => at,
            None => {
                self.of.push(Listed {
                    buffer,
                    revision,
                    labels: Read::Unasked,
                    outline: Read::Unasked,
                    show: None,
                });
                self.of.len() - 1
            }
        };
        &mut self.of[at]
    }

    fn find(&self, buffer: BufferId, revision: u64) -> Option<&Listed> {
        self.of
            .iter()
            .find(|listed| listed.buffer == buffer && listed.revision == revision)
    }

    /// Says what `view` should ask for next, if its buffer wants a list read and it asks for
    /// none: the outline first, then the labels once its pages are counted.
    pub(super) fn give(&mut self, view: &mut PdfView) {
        if view.wants.is_some() || view.listing.is_some() {
            return;
        }
        let counted = view.pages.is_some();
        let listed = self.entry(view.buffer, view.revision);
        if let Read::Wanted = listed.outline {
            listed.outline = Read::Asked(view.slot);
            view.wants = Some(List::Outline);
        } else if counted && let Read::Unasked = listed.labels {
            listed.labels = Read::Asked(view.slot);
            view.wants = Some(List::Labels);
        }
    }

    /// Takes in `answer` to the request for `list` of `buffer` at `revision`.
    pub(super) fn answered(
        &mut self,
        (buffer, revision): (BufferId, u64),
        list: List,
        answer: Answer,
    ) {
        let listed = self.entry(buffer, revision);
        match (list, answer) {
            (List::Labels, Answer::Labels(labels)) => {
                listed.labels = Read::In(candidates(&labels));
            }
            (List::Outline, Answer::Outline(entries)) => {
                listed.outline = Read::In(entries.into());
            }
            (List::Labels, _) => listed.labels = Read::Failed,
            (List::Outline, _) => listed.outline = Read::Failed,
            // A page's text goes to the search.
            (List::Text(_), _) => {}
        }
    }

    /// `buffer`'s labels at `revision`, once read.
    pub(super) fn labels(&self, buffer: BufferId, revision: u64) -> Option<&Arc<[Candidate]>> {
        match &self.find(buffer, revision)?.labels {
            Read::In(labels) => Some(labels),
            _ => None,
        }
    }

    /// `buffer`'s outline at `revision`: `Some(Ok)` once read, `Some(Err)` if it could not be.
    pub(super) fn outline(
        &self,
        buffer: BufferId,
        revision: u64,
    ) -> Option<Result<Arc<[OutlineEntry]>, ()>> {
        match &self.find(buffer, revision)?.outline {
            Read::In(entries) => Some(Ok(Arc::clone(entries))),
            Read::Failed => Some(Err(())),
            _ => None,
        }
    }

    /// Asks for `buffer`'s outline at `revision`, to show from `window`, selected if `select`,
    /// once read; again if it could not be read before.
    pub(super) fn want_outline(
        &mut self,
        (buffer, revision): (BufferId, u64),
        show: (WindowId, bool),
    ) {
        let listed = self.entry(buffer, revision);
        if let Read::Unasked | Read::Failed = listed.outline {
            listed.outline = Read::Wanted;
        }
        listed.show = Some(show);
    }

    /// The outlines read, or not, since `o` asked to show them: each buffer, its revision, its
    /// outline or `Err`, and where to show it.
    #[expect(clippy::type_complexity, reason = "a list of plain tuples, taken once")]
    pub(super) fn take_shown(
        &mut self,
    ) -> Vec<(
        BufferId,
        u64,
        Result<Arc<[OutlineEntry]>, ()>,
        (WindowId, bool),
    )> {
        let mut shown = Vec::new();
        for listed in &mut self.of {
            let read = match &listed.outline {
                Read::In(entries) => Ok(Arc::clone(entries)),
                Read::Failed => Err(()),
                _ => continue,
            };
            if let Some(show) = listed.show.take() {
                shown.push((listed.buffer, listed.revision, read, show));
            }
        }
        shown
    }

    /// Lets go of the lists of buffers or revisions `current` says are gone, and of outline
    /// buffers `alive` says are, and asks again for what a view asked for that `asking` says
    /// is gone. An outline buffer stays while its PDF's is gone, to say so, as pdf-tools does.
    pub(super) fn forget(
        &mut self,
        current: impl Fn(BufferId, u64) -> bool,
        alive: impl Fn(BufferId) -> bool,
        asking: impl Fn(u64) -> bool,
    ) {
        self.of
            .retain(|listed| current(listed.buffer, listed.revision));
        for listed in &mut self.of {
            if let Read::Asked(slot) = listed.outline
                && !asking(slot)
            {
                listed.outline = Read::Wanted;
            }
            if let Read::Asked(slot) = listed.labels
                && !asking(slot)
            {
                listed.labels = Read::Unasked;
            }
        }
        self.buffers.retain(|outline| alive(outline.buffer));
    }
}

/// Keeps `list`, a buffer built from the PDF `pdf`'s text, from the agent channel while the
/// PDF's own buffer is kept from it, as one that may hold secrets or one withheld; else lets
/// the channel read it. With the PDF's buffer gone, it stays as it was.
pub(super) fn follow_pdf_for_agents(editor: &mut Editor, pdf: BufferId, list: BufferId) {
    let Some(withheld) = editor
        .buffer(pdf)
        .map(|pdf| pdf.is_secret() || pdf.withheld_from_agents())
    else {
        return;
    };
    if let Some(buffer) = editor.buffer_mut(list) {
        buffer.set_withheld_from_agents(withheld);
    }
}

/// The labels as `M-g l` lists them: each once, at its first page, with that page from 1.
fn candidates(labels: &[String]) -> Arc<[Candidate]> {
    let mut seen = std::collections::HashSet::new();
    labels
        .iter()
        .zip(1_u32..)
        .filter(|(label, _)| seen.insert(label.as_str()))
        .map(|(label, page)| Candidate::new(label.as_str(), "", page.to_string()))
        .collect()
}

#[cfg(test)]
mod tests;
