//! A native session's conversation and the windows docked in it as one window (ADR 0308, "The
//! session as one window, as amended"): which window is past it, and where the person comes in.
//!
//! Must not depend on: `command`, `keymap` or the host's window.

use super::{NoWindow, SoleWindow};
use crate::buffer::{BufferId, Mode};
use crate::editor::Editor;
use crate::frame::{Side, WindowRegions};
use crate::window::{DockSlot, WindowId};

impl Editor {
    /// The window next to the selected one on `side`, by the place of its cursor, or next to the
    /// whole session's while the selected one is docked in a conversation. Never a docked window.
    ///
    /// # Errors
    ///
    /// [`NoWindow`] with none there.
    pub(super) fn window_toward(&self, side: Side) -> Result<WindowId, NoWindow> {
        let id = self.tiled_id();
        let regions = self.regions(id).ok_or(NoWindow(side))?;
        let host = self.dock_host(id).unwrap_or(id);
        let near = if self.frame.cards().is_some() {
            self.card_past(host, side, self.cursor_pixel(regions))
        } else {
            let cell = self.cursor_cell(regions, side);
            self.frame.tree_neighbour(host, side, cell)
        };
        near.ok_or(NoWindow(side))
    }

    /// Where the person comes into window `id` from another: a conversation's composer if it shows,
    /// else `id`. An agent's command never comes into a composer.
    pub fn way_in(&self, id: WindowId) -> WindowId {
        match self.runs_for_agent() {
            true => id,
            false => self.composer_or(id),
        }
    }

    /// Says that `host`'s composer sends nothing, or does again: while it does not, as in a transcript
    /// whose session runs in the TUI, the person comes into the conversation though the composer shows
    /// (ADR 0308). It can still be selected and typed in.
    pub fn set_composer_idle(&mut self, host: BufferId, idle: bool) {
        let mut hosts = std::mem::take(&mut self.sessions.docks.idle);
        hosts.retain(|other| *other != host && self.buffer(*other).is_some());
        if idle {
            hosts.push(host);
        }
        self.sessions.docks.idle = hosts;
    }

    /// The composer of the conversation in window `id` if it shows and sends, else `id`, whoever asks.
    pub(super) fn composer_or(&self, id: WindowId) -> WindowId {
        let shown = self.window_by_id(id).map(|window| window.buffer());
        let composer = shown
            .filter(|host| !self.sessions.docks.idle.contains(host))
            .and_then(|host| self.dock_window(host, DockSlot::Composer))
            .filter(|&composer| self.dock_host(composer) == Some(id))
            .filter(|&composer| (self.regions(composer)).is_some_and(WindowRegions::has_cells))
            .filter(|&composer| {
                (self.window_by_id(composer))
                    .is_some_and(|window| self.shown(window).mode() == Mode::Composer)
            });
        composer.unwrap_or(id)
    }

    /// Deletes the selected tiled window, and selects the window selected most recently before
    /// it. Its cells go to its neighbour, as [`Splits::remove`] says. A window of a pair goes
    /// with the other, and a pair that is the whole frame stays (ADR 0122), as does a pair
    /// beneath an open prompt, so that what the prompt acts on keeps its window. Ends isearch.
    ///
    /// # Errors
    ///
    /// [`SoleWindow`] for the only window, a pair that is the whole frame, or a pair beneath an
    /// open prompt. Nothing changes.
    ///
    /// In the side window, it hides the side window (ADR 0121); in the browser area, it deletes
    /// the area's window, selecting another of the area's, and hides the area on its last
    /// (ADR 0234).
    ///
    /// Into a session it comes at its composer, if that shows ([`Editor::come_in`]).
    pub fn delete_window(&mut self) -> Result<(), SoleWindow> {
        let left = self.leaving();
        self.delete_selected()?;
        self.come_in(left);
        Ok(())
    }

    /// The selected tiled window and what it shows, for [`Editor::come_in`] once it closed.
    pub(in crate::editor) fn leaving(&self) -> (WindowId, BufferId) {
        let window = self.tiled().0;
        (window.id(), window.buffer())
    }

    /// As the person came from `left` into the window selected now, whose session's composer the keys
    /// go to if it shows. Nothing changes where they are still where they were, or go on in the same
    /// conversation in another window.
    pub(in crate::editor) fn come_in(&mut self, left: (WindowId, BufferId)) {
        let now = self.leaving();
        if now.1 != left.1 {
            self.select_window(self.way_in(now.0));
        }
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
