//! Going back through the buffers a window showed: walking them with `M-,` and `M-/`, and
//! `q`, which buries the buffer it leaves (ADR 0088, ADR 0171), and deletes a window a display
//! made for it or shows a reused one's buffer again (ADR 0245).
//!
//! Must not depend on: the host's window, threads or I/O.

use super::Editor;
use super::switch::kept_as_users;
use crate::buffer::BufferId;
use crate::window::{Came, QuitRestore, Walk, WindowId};

impl Editor {
    /// Shows the buffer `count` before the one shown in the tiled window's order, the most
    /// recent first and then those it never showed, skipping internal buffers: `M-,`. A
    /// negative count goes the other way, as `M-/` does. Repeating it walks on through every
    /// buffer, as long as nothing else showed one. From the side window, the tree's window
    /// selected last walks, and is selected (ADR 0121). A step raises nothing in the order of
    /// the buffers, as `previous-buffer` records nothing (ADR 0171).
    ///
    /// # Errors
    ///
    /// With no other buffer to show.
    pub fn walk_buffers(&mut self, count: isize) -> Result<(), &'static str> {
        let index = self.tree_index();
        let walk = match self.windows[index].walk() {
            Some(walk) => walk.clone(),
            None => {
                let ring = self.walk_order(index);
                // From an internal buffer, which the walk leaves out, as if from just before
                // the most recent of the user's: `M-,` goes there.
                let on_internal = ring.first() != Some(&self.windows[index].buffer());
                let at = if on_internal && count > 0 {
                    ring.len().saturating_sub(1)
                } else {
                    0
                };
                if ring.is_empty() {
                    return Err("No other buffer");
                }
                Walk { ring, at }
            }
        };
        let len = walk.ring.len();
        let step = count.rem_euclid(isize::try_from(len).unwrap_or(isize::MAX));
        let step = usize::try_from(step).unwrap_or(0);
        let at = (walk.at + step) % len;
        let next = walk.ring[at];
        if next == self.windows[index].buffer() {
            return Err("No other buffer");
        }
        self.window_moves_on();
        self.leave_side();
        self.window_shows_unrecorded(index, next);
        self.windows[index].places_mut().set_walk(Walk {
            ring: walk.ring,
            at,
        });
        Ok(())
    }

    /// `quit-window` (ADR 0245, ADR 0171), in the tree's selected window:
    ///
    /// - a display that reused the window while an earlier one's record held: the buffer it
    ///   showed before comes back, the earlier record stays;
    /// - a display that split the window off for the buffer it shows: the window is deleted,
    ///   unless it is the tree's only one or a window of a pair (ADR 0122);
    /// - a display that reused it: the buffer it showed before comes back;
    /// - else the buffer it showed before, or with none the most recent other one a person goes
    ///   to, as Emacs's `q` buries the buffer it leaves.
    ///
    /// After one of the first three, the window selected when the display came is selected
    /// again, where it still can be. The buffer left goes to the end of the order, and a window
    /// that stays forgets where it was in it, as Emacs's `unrecord-window-buffer`, so that a
    /// second `q` does not go back to it. Returns it, for `C-u q` to kill; `None` when nothing
    /// changed, with no other buffer to show.
    ///
    /// From a run's failed tests, the window that followed them shows again what it did (ADR 0361).
    /// Into a session it comes at its composer, if that shows ([`Editor::come_in`]).
    pub fn quit_window(&mut self) -> Option<BufferId> {
        let from = self.leaving();
        let window = self.windows[self.tree_index()].id();
        let left = self.quit_tree_window();
        if left.is_some() {
            self.put_followed_back(window);
            self.come_in(from);
        }
        left
    }

    fn quit_tree_window(&mut self) -> Option<BufferId> {
        let index = self.tree_index();
        let here = self.windows[index].buffer();
        let (first, prev) = self.windows[index].quit_restore();
        let alive = |editor: &Self, id: BufferId| editor.buffer(id).is_some();
        let restore = |record: Option<QuitRestore>| record.filter(|record| record.shown == here);
        if let Some(record) = restore(prev)
            && let Came::Reused { before } = record.came
            && alive(self, before)
        {
            let id = self.windows[index].id();
            self.quit_to(index, before, record.selected);
            if let Some(index) = self.window_index(id) {
                self.windows[index].keep_quit_restore(first);
            }
            return Some(here);
        }
        if let Some(record) = restore(first) {
            match record.came {
                Came::Made if self.quit_deletes(index) => {
                    self.window_moves_on();
                    self.leave_side();
                    if self.delete_selected().is_ok() {
                        if let Some(selected) = self.quit_selects(record.selected) {
                            self.select_window(selected);
                        }
                        self.bury_buffer(here);
                        return Some(here);
                    }
                }
                Came::Reused { before } if alive(self, before) => {
                    self.quit_to(index, before, record.selected);
                    return Some(here);
                }
                _ => {}
            }
        }
        let listed = self.buffers_by_recency();
        let set: std::collections::HashSet<BufferId> = listed.iter().copied().collect();
        let places = self.windows[index].places().map(|(id, _)| id);
        let back = places
            .chain(listed.iter().copied())
            .find(|id| *id != here && set.contains(id))?;
        self.window_moves_on();
        self.leave_side();
        self.window_shows_unrecorded(index, back);
        self.windows[index].places_mut().forget(here);
        self.bury_buffer(here);
        Some(here)
    }

    /// Shows `back` again in the window at `index`, as a display's record says, forgets where
    /// the window was in the buffer it leaves, buries that buffer, and selects `selected` again
    /// where it can (ADR 0245).
    fn quit_to(&mut self, index: usize, back: BufferId, selected: WindowId) {
        let here = self.windows[index].buffer();
        self.window_moves_on();
        self.leave_side();
        self.window_shows_unrecorded(index, back);
        self.windows[index].places_mut().forget(here);
        self.bury_buffer(here);
        if let Some(selected) = self.quit_selects(selected) {
            self.select_window(selected);
        }
    }

    /// Whether `q` may delete the tree's window at `index`: not the tree's only one, nor a
    /// window of a pair, which `C-x 0` deletes with the other (ADR 0122).
    fn quit_deletes(&self, index: usize) -> bool {
        let id = self.windows[index].id();
        self.splits.contains(id)
            && self.splits.iter().nth(1).is_some()
            && self.splits.pair_of(id).is_none()
    }

    /// The buffers a walk goes through from the window at `index`: the one it shows, those it
    /// showed before, the most recent first, then the others, the least recently used first, as
    /// `previous-buffer` has them (ADR 0171). Internal buffers are left out.
    fn walk_order(&self, index: usize) -> Vec<BufferId> {
        let window = &self.windows[index];
        let mut ring = Vec::new();
        let shown = std::iter::once(window.buffer());
        let shown_before = shown.chain(window.places().map(|(id, _)| id));
        let rest = self.walk_rest();
        // A walk the agent channel runs never reaches a terminal, where the person's next keys
        // would go to its program (ADR 0120).
        let agent = self.runs_for_agent();
        let by_id = self.buffers_by_id();
        let mut seen = std::collections::HashSet::new();
        for id in shown_before.chain(rest) {
            let kept = by_id.get(&id).is_some_and(|buffer| {
                let users = !buffer.is_internal() || kept_as_users(buffer);
                users && !(agent && (buffer.is_terminal() || buffer.is_page()))
            });
            if kept && seen.insert(id) {
                ring.push(id);
            }
        }
        ring
    }
}
