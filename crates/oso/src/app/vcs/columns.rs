//! The width and the icons a git status is laid out for (ADR 0355): the narrowest window that shows
//! it, and when a change of either lays its text out again.
//!
//! Must not depend on: key presses or how a frame is drawn. No git runs for a width.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;

use super::Ask;
use crate::app::App;
use crate::vcs::layout::{IconOf, Numbers};

/// Whether a status laid out for lines of `were` columns, with its counts at `numbers`, would be
/// laid out no otherwise for lines of `now` columns: its counts still fit and no more of them do,
/// or, where all follow their paths, a line is no wider than it was.
pub(super) fn still_fits(
    numbers: Option<Numbers>,
    were: Option<usize>,
    now: Option<usize>,
) -> bool {
    match (numbers, now) {
        _ if now == were => true,
        (Some(numbers), Some(now)) => {
            numbers.least() <= now && numbers.next.is_none_or(|next| now < next)
        }
        (None, Some(now)) => were.is_some_and(|were| now <= were),
        (_, None) => true,
    }
}

/// The columns a line of `buffer` has in the narrowest window that shows it, if one does.
pub(super) fn narrowest(editor: &Editor, buffer: BufferId) -> Option<usize> {
    (editor.windows())
        .filter(|window| window.buffer() == buffer)
        .filter_map(|window| editor.regions(window.id()))
        // The last column is the wrap mark's.
        .map(|regions| regions.text.columns.saturating_sub(1))
        .min()
}

impl App {
    /// What gives a status's files their icons: none where marks are text (ADR 0355).
    pub(super) fn git_icons(&self) -> Option<IconOf> {
        (self.configuration.marks_as_images()).then_some(crate::app::draw::icons::of_file as IconOf)
    }

    /// Lays out again each status shown whose numbers no longer fit the narrowest window that
    /// shows it, or now may, and each one laid out before marks became pictures or text. No git
    /// runs for it: only a text already laid out is laid out again, from what was read.
    pub(super) fn fit_git(&mut self) {
        let icons = self.git_icons();
        for index in 0..self.gits.open.len() {
            let open = &self.gits.open[index];
            if !open.shown || open.revoked || open.shown_generation == 0 {
                continue;
            }
            if !self.editor.project_trusted(open.project) {
                continue;
            }
            let columns = narrowest(&self.editor, open.buffer);
            let fits = still_fits(open.built.numbers, open.view.columns, columns);
            if !fits || icons.is_some() != open.view.icons.is_some() {
                self.git_ask(index, Ask::Layout);
            }
        }
    }
}
