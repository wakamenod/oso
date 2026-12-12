//! Command and the mouse over a terminal's OSC 8 link (ADR 0120, "OSC 52 writes and links, as
//! amended", Q7d): the pointer over one with Command held shows its target, and a Command-click
//! opens a link whose target the echo area showed last for that terminal, or else shows it, so
//! that the next click opens it. A Command-click on a link is the link's, never a report to the
//! program (the author's answer, 2026-12-12). While the selected window's terminal shows a link,
//! the window reports the pointer's moves with no button held, for the hover.
//!
//! Must not depend on: how a link opens or is said (`terminals::links`).

use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::window::WindowId;
use oso_platform::window::{Held, Position};

use super::super::super::App;

impl App {
    /// A left press at `at` with `held` on the terminal `buffer` in `window`: with Command held
    /// over a link, opens it if its target was the last shown, else shows it. Whether it was.
    pub(super) fn link_pressed(
        &mut self,
        window: WindowId,
        buffer: BufferId,
        at: Position,
        held: Held,
    ) -> bool {
        if !held.contains(Held::LOGO) {
            return false;
        }
        let Some(target) = self.link_under(window, buffer, at) else {
            return false;
        };
        if self.link_was_shown(buffer, &target) {
            self.open_terminal_link(buffer, &target);
        } else {
            self.show_terminal_link(buffer, &target);
        }
        self.request_redraw();
        true
    }

    /// The pointer moved to `at` with no button held, over the selected `window`'s terminal
    /// `buffer`: with Command held over a link not shown yet, shows its target.
    pub(super) fn link_hovered(
        &mut self,
        window: WindowId,
        buffer: BufferId,
        at: Position,
        held: Held,
    ) {
        if !held.contains(Held::LOGO) || self.oso_holds_input() {
            return;
        }
        let Some(target) = self.link_under(window, buffer, at) else {
            return;
        };
        if !self.link_was_shown(buffer, &target) {
            self.show_terminal_link(buffer, &target);
            self.request_redraw();
        }
    }

    /// Whether the terminal `buffer` shows a link, for which the pointer's moves are wanted.
    pub(super) fn hovers_for_links(&self, buffer: BufferId) -> bool {
        (self.terminals.map.get(buffer)).is_some_and(|hosted| hosted.grid.shows_links())
    }

    /// The target of the link under `at` in the terminal `buffer` shown in `window`.
    fn link_under(&self, window: WindowId, buffer: BufferId, at: Position) -> Option<Arc<str>> {
        let (row, column, ..) = self.cell_in(window, buffer, at)?;
        let hosted = self.terminals.map.get(buffer)?;
        let link = hosted.grid.link_at(row, column)?;
        Some(Arc::clone(&link.target))
    }

    /// Whether `target` is the one the echo area showed last for the terminal `buffer`.
    fn link_was_shown(&self, buffer: BufferId, target: &str) -> bool {
        (self.terminals.map.get(buffer))
            .and_then(|hosted| hosted.link_shown.as_deref())
            .is_some_and(|shown| shown == target)
    }
}
