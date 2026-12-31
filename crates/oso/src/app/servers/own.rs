//! The person's own snippets in the completion list (ADR 0383): with a server's rows, and alone where
//! no server answers.
//!
//! Must not depend on: the window system or the drawing; the snippets come read, from the
//! configuration's thread.
//!
//! - They go after the server's items, so that an item's place in the answer stays the server's. The
//!   editor puts them first, and leaves them out after a `.`, `::` or `->`.
//! - With no server to ask, the typing opens the list of them alone as it would ask one, but not in
//!   prose, where only `C-M-i` does.
//! - An agent's ask has none of them: `C-M-i` puts in a sole match, which would show it one.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{AskAt, CompletionPopupAnswer, CompletionPopupItem, CompletionPopupKind};

use super::super::App;
use crate::config::SnippetsReport;

/// What a row says of a snippet with no description.
const MINE: &str = "snippet mine";

impl App {
    /// What a look at the person's snippets found: they are in force from the next list on.
    pub(in crate::app) fn own_snippets_reported(&mut self, report: SnippetsReport) {
        self.servers.own = report.snippets;
        for note in report.notes {
            self.editor.note(note);
        }
        self.request_redraw();
    }

    /// The person's snippets for `buffer`, as the list takes them.
    pub(super) fn own_items(&self, buffer: BufferId) -> Vec<CompletionPopupItem> {
        let Some(mode) = self.editor.buffer(buffer).map(|shown| shown.mode()) else {
            return Vec::new();
        };
        (self.servers.own.of(mode))
            .map(|own| CompletionPopupItem {
                label: own.word.clone(),
                annotation: match &own.description {
                    Some(description) => format!("snippet {description}").into(),
                    None => MINE.into(),
                },
                text: own.text.clone(),
                stops: own.stops.clone(),
                kind: CompletionPopupKind::Template,
                own: true,
                ..CompletionPopupItem::default()
            })
            .collect()
    }

    /// Whether the typing in `buffer`, whose completions no server gives, opens the list by itself: there
    /// are snippets for it, and it is no prose.
    pub(super) fn own_opens_by_itself(&self, buffer: BufferId) -> bool {
        (self.editor.buffer(buffer)).is_some_and(|shown| {
            let mode = shown.mode();
            !matches!(mode, Mode::Markdown | Mode::Org | Mode::Fundamental)
                && self.servers.own.of(mode).next().is_some()
        })
    }

    /// Opens the list of the person's snippets alone at `at`, unless `quiet` by `C-M-i`. Whether there are
    /// any for the buffer; a list with none that matches says so to `C-M-i`.
    pub(super) fn complete_own(&mut self, at: AskAt, quiet: bool) -> bool {
        let items = self.own_items(at.buffer);
        if items.is_empty() {
            return false;
        }
        self.servers.serial += 1;
        let answer = CompletionPopupAnswer {
            serial: self.servers.serial,
            at,
            revision: at.revision,
            items,
            incomplete: false,
            invoked: !quiet,
        };
        if let Err(Some(why)) = self.editor.open_completion_popup(answer)
            && !quiet
        {
            self.editor.message(why);
        }
        self.request_redraw();
        true
    }
}
