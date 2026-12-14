//! Whole trees of tiled windows taken out of the frame and put back (ADR 0121): each space of
//! agent sessions keeps its own, and `space-zoom` swaps in a tree of one window and back.
//!
//! Must not depend on: `command`, `keymap` or the host's window. The host keeps the trees it
//! takes; this swaps them with the frame's.
//!
//! A tree moves whole: its windows keep their cursors, views, places and the pair they are in
//! (ADR 0122), and the tree keeps which window was selected last. The side window stays where
//! it is. What changed while a tree was out is settled when it comes back: a window whose
//! buffer was killed shows what a kill would have shown, one whose review's files pane or
//! one of its two panes was dropped shows the pane made again, places in killed buffers are
//! forgotten, and cursors are clipped to the text as it is now.

use std::fmt;

use crate::buffer::BufferId;
use crate::editor::{Editor, pairs::Pair, windows::Layouts};
use crate::frame::{Splits, Tiling};
use crate::window::{Window, WindowId};

use crate::editor::follow::clip_selections;

/// A tree of tiled windows out of the frame, for [`Editor::swap_window_tree`].
pub struct WindowTree {
    splits: Splits,
    /// Its windows, in the order they were made.
    windows: Vec<Window>,
    /// Its windows in the order they were selected, the most recent first.
    recent: Vec<WindowId>,
    pairs: Vec<Pair>,
    /// The layouts it has been in, for `winner-undo` (ADR 0280), boxed to keep a swap's
    /// result small.
    layouts: Box<Layouts>,
}

impl fmt::Debug for WindowTree {
    /// Its windows' names in the tree's order, and no position: they may be in a buffer that
    /// holds secrets (ADR 0063).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WindowTree")
            .field("windows", &self.splits.iter().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl WindowTree {
    /// Its shape, with each child's weight, as [`Editor::tiling`] gives the frame's, for a
    /// layout to be saved.
    pub fn tiling(&self) -> Tiling {
        self.splits.tiling()
    }

    /// The buffer each of its windows shows, in the tree's order.
    pub fn buffers(&self) -> impl Iterator<Item = BufferId> + '_ {
        self.splits.iter().filter_map(|id| {
            self.windows
                .iter()
                .find(|window| window.id() == id)
                .map(Window::buffer)
        })
    }

    /// Makes its first window in the tree's order that shows `buffer` the one selected last, so
    /// that [`Editor::swap_window_tree`] selects it. Nothing where no window shows it.
    pub fn select_showing(&mut self, buffer: BufferId) {
        let showing = self.splits.iter().find(|&id| {
            (self.windows.iter()).any(|window| window.id() == id && window.buffer() == buffer)
        });
        if let Some(id) = showing {
            self.recent.retain(|&other| other != id);
            self.recent.insert(0, id);
        }
    }
}

impl Editor {
    /// Puts `tree` in the frame in place of the tree there, which it gives back. The side
    /// window stays, and stays selected if it was; otherwise `tree`'s window selected last is
    /// selected. Docked windows stay too, as they are their host buffer's, not a tree's: they
    /// go where the host is shown (ADR 0170). Ends isearch and a jump.
    ///
    /// # Errors
    ///
    /// `tree` itself, unchanged, while a prompt is open: what it acts on keeps its window.
    pub fn swap_window_tree(&mut self, tree: WindowTree) -> Result<WindowTree, WindowTree> {
        if !self.prompts.is_empty() {
            return Err(tree);
        }
        // Made while every window in the frame shows a buffer that exists, as making a buffer
        // looks at the selected one's.
        let again = self.panes_again(&tree);
        // Its layouts go with it, a run of undos ended (ADR 0280).
        self.settle_layouts();
        self.isearch_exit();
        self.replace_abandon();
        self.jump_end();
        self.window_moves_on();
        self.note_secret_shown();
        // The budget its wraps hold stays with the frame's windows.
        self.wrap_pool = self.gather_wrap_budget();
        // A window at the end of a transcript comes back at its end (ADR 0165).
        for index in 0..self.windows.len() {
            let tail = self.at_native_end(index);
            self.windows[index].set_tail(tail);
        }
        let side = self.side_window();
        // The side window, or one of the browser area's (ADR 0234), stays selected.
        let side_selected = (self.side_selected() || self.area_selected()).then(|| self.tiled_id());
        let last = self.tree_id();
        let area = self.area_windows();
        let stays = |window: &Window| {
            Some(window.id()) == side || window.docked().is_some() || area.contains(&window.id())
        };
        let (kept, out): (Vec<Window>, Vec<Window>) = std::mem::take(&mut self.windows)
            .into_iter()
            .partition(stays);
        let mut recent: Vec<WindowId> = std::mem::take(&mut self.recent);
        let kept_ids: Vec<WindowId> = kept.iter().map(Window::id).collect();
        recent.retain(|id| !kept_ids.contains(id) && *id != last);
        recent.insert(0, last);
        let old = WindowTree {
            splits: std::mem::replace(&mut self.splits, tree.splits),
            windows: out,
            recent,
            pairs: std::mem::take(&mut self.pairs),
            layouts: Box::new(std::mem::replace(&mut self.layouts, *tree.layouts)),
        };
        self.windows = tree.windows;
        self.windows.extend(kept);
        self.recent = tree.recent;
        self.pairs = tree.pairs;
        self.moved_windows.clear();
        if let Some(side) = side_selected {
            self.recent.insert(0, side);
        }
        let first = self.recent.first().copied();
        self.selected = first
            .and_then(|id| self.window_index(id))
            .unwrap_or_default();
        let back: Vec<usize> = (0..self.windows.len())
            .filter(|&index| !kept_ids.contains(&self.windows[index].id()))
            .collect();
        // Every window shows a buffer that exists before anything lays the frame out.
        let moved: Vec<usize> = back
            .iter()
            .copied()
            .filter(|&index| self.settle_buffer(index, &again))
            .collect();
        for index in moved {
            let buffer = self.windows[index].buffer();
            self.leave_pair(index, buffer);
        }
        for index in back {
            self.settle_view(index);
        }
        // The window it selects raises its buffer, as Emacs's switch of frames selects one
        // (ADR 0171).
        self.raise_selected(self.selected);
        self.set_split_gutter();
        self.set_frame_size(self.frame.size());
        self.fit_gutter();
        self.note_secret_shown();
        Ok(old)
    }

    /// A tree of one or two windows for a space entered the first time (ADR 0121): `buffers`
    /// side by side, the first selected, each where the tiled window selected most recently
    /// that showed it is in it. No buffer, more than two, or one that does not exist, gives one
    /// window like the selected one ([`Editor::lone_window_tree`]).
    pub fn window_tree_showing(&mut self, buffers: &[BufferId]) -> WindowTree {
        let fresh = |editor: &mut Self, buffer: BufferId| {
            let mut window = editor.new_window(buffer);
            if editor.native_end_place(buffer).is_some() {
                // A transcript starts at its end (ADR 0165).
                window.set_tail(true);
            } else if let Some(place) = editor.place_in_other(None, buffer)
                && let Some(shown) = editor.buffer(buffer)
            {
                window.restore_positions(place.selections, place.scroll, &shown.display());
            }
            window
        };
        let exist = buffers.iter().all(|id| self.buffer(*id).is_some());
        match buffers {
            [one] if exist => {
                let window = fresh(self, *one);
                let id = window.id();
                WindowTree {
                    splits: Splits::new(id),
                    windows: vec![window],
                    recent: vec![id],
                    pairs: Vec::new(),
                    layouts: Box::default(),
                }
            }
            [left, right] if exist => {
                let (left, right) = (fresh(self, *left), fresh(self, *right));
                let ids = [left.id(), right.id()];
                WindowTree {
                    splits: Splits::side_by_side(ids[0], ids[1]),
                    windows: vec![left, right],
                    recent: ids.to_vec(),
                    pairs: Vec::new(),
                    layouts: Box::default(),
                }
            }
            _ => self.lone_window_tree(),
        }
    }

    /// A tree of one window like the tree's selected one, as a split makes it: the same buffer
    /// and view, and its primary cursor alone (ADR 0112). `space-zoom` swaps it in.
    pub fn lone_window_tree(&mut self) -> WindowTree {
        let at = self.tree_index();
        let id = WindowId::new(self.next_window);
        self.next_window += 1;
        let mut window = self.windows[at].split_off(id);
        window.set_tail(self.at_native_end(at));
        if let Some(wrap) = window.wrap_map_mut() {
            wrap.take_budget();
        }
        WindowTree {
            splits: Splits::new(id),
            windows: vec![window],
            recent: vec![id],
            pairs: Vec::new(),
            layouts: Box::default(),
        }
    }

    /// Moves the window at `index`, just put back, off a buffer killed while it was out, as a
    /// kill moves a window: to the user's buffer it showed before, or the most recent other one
    /// it may fall back to (ADR 0171), or `*scratch*`; or, off a review's files pane or one
    /// of its two panes dropped while it was out, to the pane made again (ADR 0122), as
    /// `again` pairs a buffer dropped with the pane [`Editor::panes_again`] made for it.
    /// Forgets its places in killed buffers. Returns whether it moved to another buffer than a
    /// pane's.
    pub(in crate::editor) fn settle_buffer(
        &mut self,
        index: usize,
        again: &[(BufferId, BufferId)],
    ) -> bool {
        let shown = self.windows[index].buffer();
        let dead = self.buffer(shown).is_none();
        let pane = (again.iter())
            .find(|(dropped, _)| dead && *dropped == shown)
            .map(|(_, pane)| *pane);
        let back = (dead && pane.is_none()).then(|| self.kill_fallback(index, shown));
        let back = back
            .map(|back| back.unwrap_or_else(|| self.scratch()))
            .or(pane);
        let place = back.and_then(|back| self.windows[index].show(back));
        let gone: Vec<BufferId> = self.windows[index]
            .places()
            .map(|(id, _)| id)
            .filter(|id| self.buffer(*id).is_none())
            .collect();
        let buffers = &self.buffers;
        let window = &mut self.windows[index];
        for id in gone {
            window.places_mut().forget(id);
        }
        window
            .way_back_mut()
            .retain(|id| buffers.iter().any(|(other, _)| other == id));
        if let Some(place) = place {
            window.selections = place.selections;
            window.set_scroll(place.scroll);
        }
        dead && pane.is_none()
    }

    /// The panes made again for the windows of `tree`, about to come in, that show a review's
    /// pane dropped while it was out, each paired with the buffer dropped. Made before it comes
    /// in, as making a buffer looks at the buffer the selected window shows, which must exist.
    fn panes_again(&mut self, tree: &WindowTree) -> Vec<(BufferId, BufferId)> {
        let mut again: Vec<(BufferId, BufferId)> = Vec::new();
        for window in &tree.windows {
            let dropped = window.buffer();
            if self.buffer(dropped).is_some() || again.iter().any(|(gone, _)| *gone == dropped) {
                continue;
            }
            let pane =
                (self.review_files_again(dropped)).or_else(|| self.review_pane_again(dropped));
            if let Some(pane) = pane {
                again.push((dropped, pane));
            }
        }
        again
    }

    /// Clips the cursors and the view of the window at `index`, just put back, to the text as
    /// it is now, and wraps it again where its buffer changed.
    pub(in crate::editor) fn settle_view(&mut self, index: usize) {
        let (window, buffer) = self.window_mut(index);
        let display = buffer.display();
        let mut selections = std::mem::take(&mut window.selections);
        if window.take_tail() && buffer.is_native_session() {
            selections.move_primary(display.len());
        }
        clip_selections(&mut selections, &display, &[], false, None);
        let scroll = window.scroll();
        window.restore_positions(selections, scroll, &display);
        self.sync_wrap(index);
    }
}

#[cfg(test)]
mod tests;
