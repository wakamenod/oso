//! A window popped up below the selected one while a question asks about what it lists, as
//! Emacs's `dired-mark-pop-up` shows the files marked (ADR 0228, step 6): as tall as the list,
//! taken from the selected window alone, which stays selected, and gone when the question ends,
//! the tree put back as it was before. With no room to split, the list goes where Emacs's
//! `display-buffer` puts it then: the window below, else the window used least recently, else
//! the selected one itself, whose buffer, point and scroll come back after.
//!
//! Must not depend on: `command`, `keymap` or the host's window. The host keeps the pop-up
//! while its question is open; this splits the window and puts the tree back.

use std::fmt;

use super::super::Editor;
use crate::buffer::BufferId;
use crate::frame::{Side, Splits, TooSmall};
use crate::selection::SelectionSet;
use crate::window::{Scroll, WindowId};

/// A window popped up by [`Editor::pop_up_below`], for [`Editor::close_pop_up`].
pub struct PopUp {
    window: WindowId,
    list: BufferId,
    how: How,
}

/// Where the list went, and what puts it back.
enum How {
    /// A new window, split off `from`: the tree before it, and where `from` was scrolled.
    Split {
        splits: Splits,
        from: WindowId,
        scroll: Scroll,
    },
    /// A window there already, and what it showed: its buffer, cursors and scroll.
    Reused {
        buffer: BufferId,
        selections: SelectionSet,
        scroll: Scroll,
    },
}

impl fmt::Debug for PopUp {
    /// Its window's name, and no position: what it put back may hold secrets (ADR 0063).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PopUp")
            .field("window", &self.window)
            .finish_non_exhaustive()
    }
}

impl Editor {
    /// Shows `buffer` in a new window split below the selected tiled window, or the pair it is
    /// in, `rows` of text tall with its modeline below, as Emacs's `fit-window-to-buffer` fits
    /// `dired-mark-pop-up`'s: never fewer than a split leaves, nor more than leaves the selected
    /// window its smallest. Its rows come from the selected window alone, which stays selected,
    /// and the order of the buffers stays as it is. Ends isearch.
    ///
    /// With no room for it, `buffer` goes where Emacs's `display-buffer-below-selected` and the
    /// fallback after it put it: in the window below the selected one, else in the tree's window
    /// used least recently, else in the selected window. A window of a pair, the side window
    /// and docked ones are never taken (ADR 0121, ADR 0122, ADR 0170).
    ///
    /// # Errors
    ///
    /// [`TooSmall`] when no window can show it, or `buffer` does not exist. Nothing changes.
    pub fn pop_up_below(&mut self, buffer: BufferId, rows: usize) -> Result<PopUp, TooSmall> {
        if self.buffer(buffer).is_none() {
            return Err(TooSmall);
        }
        let at = self.tree_index();
        let from = self.windows[at].id();
        let window = WindowId::new(self.next_window);
        self.set_split_gutter();
        let mut splits = self.splits.clone();
        if splits
            .split_below(from, window, rows.saturating_add(1), &self.frame)
            .is_err()
        {
            return self.pop_up_reused(buffer);
        }
        self.isearch_exit();
        let before = std::mem::replace(&mut self.splits, splits);
        let scroll = self.windows[at].scroll();
        self.next_window += 1;
        self.add_split_off(at, window);
        self.lay_out(self.frame.size());
        if let Some(index) = self.window_index(window) {
            self.window_moves_on();
            self.window_shows_unrecorded(index, buffer);
        }
        Ok(PopUp {
            window,
            list: buffer,
            how: How::Split {
                splits: before,
                from,
                scroll,
            },
        })
    }

    /// Shows `buffer` in the window [`Editor::pop_up_below`] takes when it cannot split one.
    fn pop_up_reused(&mut self, buffer: BufferId) -> Result<PopUp, TooSmall> {
        let window = self.reused_window().ok_or(TooSmall)?;
        let index = self.window_index(window).ok_or(TooSmall)?;
        let shown = &self.windows[index];
        let how = How::Reused {
            buffer: shown.buffer(),
            selections: shown.selections.clone(),
            scroll: shown.scroll(),
        };
        self.isearch_exit();
        self.window_moves_on();
        self.window_shows_unrecorded(index, buffer);
        Ok(PopUp {
            window,
            list: buffer,
            how,
        })
    }

    /// The window below the selected one, else the tree's window used least recently but the
    /// selected one, else the selected one, as Emacs's `window-in-direction`, then
    /// `display-buffer-use-some-window`, then the only window take them: one with cells, in
    /// the tree, in no pair, neither the side window nor docked.
    fn reused_window(&self) -> Option<WindowId> {
        let me = self.tree_id();
        let side = self.side_window();
        let takes = |id: WindowId| {
            self.splits.contains(id)
                && Some(id) != side
                && !self.is_docked(id)
                && self.pair_of(id).is_none()
                && (self.frame.regions(id)).is_some_and(crate::frame::WindowRegions::has_cells)
        };
        let column = self.frame.regions(me).map(|regions| regions.text.column)?;
        let below = (self.frame.neighbour(me, Side::Down, column)).filter(|id| takes(*id));
        let least_recent =
            || (self.recent.iter().rev().copied()).find(|id| *id != me && takes(*id));
        below
            .or_else(least_recent)
            .or_else(|| takes(me).then_some(me))
    }

    /// Takes `pop_up`'s window away, and puts the tree back as it was before it, every window
    /// with the cells it had and the window it was split off scrolled where it was, as Emacs's
    /// `quit-restore-window` does. Where the tree changed meanwhile, only its window goes, as
    /// `delete-window` takes one. Nothing for a window gone already.
    ///
    /// A window it took that was there already shows what it showed again, with its cursors and
    /// scroll, while it still shows the list and what it showed is still there.
    pub fn close_pop_up(&mut self, pop_up: PopUp) {
        let PopUp { window, list, how } = pop_up;
        match how {
            How::Split {
                splits,
                from,
                scroll,
            } => self.close_split(window, splits, from, scroll),
            How::Reused {
                buffer,
                selections,
                scroll,
            } => {
                let index = (self.window_index(window))
                    .filter(|&index| self.windows[index].buffer() == list);
                if let Some(index) = index
                    && self.buffer(buffer).is_some()
                {
                    self.isearch_exit();
                    self.window_moves_on();
                    self.window_shows_unrecorded(index, buffer);
                    self.restore_positions_in(window, selections, scroll);
                }
            }
        }
    }

    /// Takes the window `window` split off `from` away, `splits` the tree before it.
    fn close_split(&mut self, window: WindowId, splits: Splits, from: WindowId, scroll: Scroll) {
        if !self.splits.contains(window) {
            return;
        }
        let unchanged = (self.splits.iter())
            .filter(|id| *id != window)
            .eq(splits.iter());
        if unchanged {
            self.splits = splits;
        } else if !self.splits.remove(window, &self.frame) {
            return;
        }
        self.isearch_exit();
        self.drop_window(window);
        self.lay_out(self.frame.size());
        if unchanged && let Some(index) = self.window_index(from) {
            let selections = self.windows[index].selections.clone();
            self.restore_positions_in(from, selections, scroll);
        }
    }
}
