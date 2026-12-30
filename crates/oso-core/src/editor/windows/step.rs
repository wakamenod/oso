//! The windows `C-x o` steps through (ADR 0112), a session's conversation and what is docked under
//! it as one stop (ADR 0308, "Between the composer and the conversation, as amended"), and the
//! conversation that keys in a docked window scroll.
//!
//! Must not depend on: `command`, `keymap` or the host's window.
//!
//! - A stop is a window of the tree or of the browser area with cells: never the side window (ADR
//!   0121), nor a docked one (ADR 0170).
//! - A stop is entered as by every way in (`session.rs`): at a session's composer if it shows.
//! - Where a session's is the only stop, its sides are what the keys step through, top to bottom.

use super::Editor;
use crate::buffer::Mode;
use crate::frame::WindowRegions;
use crate::window::{DockSlot, WindowId};

impl Editor {
    /// Selects the stop `count` after the selected window's in the frame's order, wrapping around, or
    /// before it if negative, as `C-x o` does. Windows the frame has no room for are skipped, and so
    /// is the side window, as Emacs's `no-other-window` has it (ADR 0121): from it, the tree's window
    /// selected last is selected. A session's window and those docked in it are one stop, entered
    /// at its composer if that shows; where it is the only stop, the keys step through these (ADR
    /// 0308).
    pub fn other_window(&mut self, count: isize) {
        let next = match self.side_selected() {
            true => Some(self.tree_id()),
            false => self.stop_after(count),
        };
        let next = match next {
            // Around to the session it is in already: it stays.
            Some(stop) if stop == self.stop() => None,
            // An agent's too, which the host then undoes, as any of its moves into a docked window:
            // the person's keys stay where they were.
            Some(stop) => Some(self.composer_or(stop)),
            None => self.docked_after(count),
        };
        if let Some(id) = next {
            self.select_window(id);
        }
    }

    /// The window the `-other-window` commands act on (ADR 0190): from a docked window, the one it is
    /// docked in; else the next stop of `C-x o`, a session's being its conversation; and where there is no other, what `C-x o` selects. None while the selected
    /// window is the only one with room in the frame.
    pub fn next_window(&self) -> Option<WindowId> {
        if self.dock_selected() {
            return self.dock_host(self.tiled_id());
        }
        let next = match self.side_selected() {
            true => Some(self.tree_id()),
            false => self.stop_after(1).or_else(|| self.docked_after(1)),
        };
        next.filter(|&id| id != self.tiled_id())
    }

    /// The conversation that a screen command scrolls from its composer, the selected window, while the
    /// composer shows all of its draft (ADR 0308): else none, and the command scrolls the selected window.
    pub fn conversation_scrolled(&self) -> Option<WindowId> {
        let window = &self.windows[self.selected];
        let (_, slot) = window.docked()?;
        let buffer = self.shown(window);
        if slot != DockSlot::Composer || buffer.mode() != Mode::Composer {
            return None;
        }
        let whole = window.row_count(&buffer.drawn()) <= window.size().rows;
        whole.then(|| self.dock_host(window.id())).flatten()
    }

    /// The windows with cells in the frame's order, but for the side window: docked ones too, after the
    /// one they are laid out in.
    fn steps(&self) -> impl Iterator<Item = WindowId> {
        let side = self.side_window();
        (self.frame.windows().iter())
            .filter(move |(id, regions)| WindowRegions::has_cells(regions) && Some(*id) != side)
            .map(|(id, _)| *id)
    }

    /// The stop the selected window is, or is docked in.
    fn stop(&self) -> WindowId {
        match self.dock_selected() {
            true => self.tree_id(),
            false => self.tiled_id(),
        }
    }

    /// The stop `count` after the selected window's, where there is another.
    fn stop_after(&self, count: isize) -> Option<WindowId> {
        let here = self.stop();
        let stops = || self.steps().filter(|&id| !self.is_docked(id));
        step(stops, here, count).filter(|_| stops().nth(1).is_some())
    }

    /// The window `count` after the selected one among all with cells, docked ones too.
    fn docked_after(&self, count: isize) -> Option<WindowId> {
        step(|| self.steps(), self.tiled_id(), count)
    }
}

/// The window `count` after `here` among `windows`, wrapping around, or before it if negative.
fn step<I: Iterator<Item = WindowId>>(
    windows: impl Fn() -> I,
    here: WindowId,
    count: isize,
) -> Option<WindowId> {
    let len = isize::try_from(windows().count()).ok()?;
    let at = windows().position(|id| id == here)?;
    let at = isize::try_from(at)
        .ok()?
        .saturating_add(count.rem_euclid(len));
    windows().nth(usize::try_from(at.rem_euclid(len)).ok()?)
}

#[cfg(test)]
#[path = "step_tests.rs"]
mod tests;
