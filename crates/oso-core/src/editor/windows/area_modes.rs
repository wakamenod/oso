//! The browser area of each spaces mode, and its layout as data for a restart (ADR 0234).
//!
//! Must not depend on: `command`, `keymap`, the host's window or the browser; the host keeps
//! the other mode's area, and reads and writes a restart's state.
//!
//! - **A mode switch** takes the area out of the frame with the tree, hidden or not, and puts
//!   the other mode's in ([`Editor::swap_area`]); the share is the frame's, common to both.
//!   A page killed while its mode was away leaves its windows when the area comes back.
//! - **A restart** carries the front mode's area as an [`AreaLayout`]: its pages top to bottom,
//!   their rows as one stacked run, the selected one, and whether it was hidden. A layout that
//!   is not one stacked run of its pages shares their rows evenly.

use super::Stack;
use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;
use crate::frame::{Splits, Tiling, Way};
use crate::window::{Window, WindowId};

/// One spaces mode's browser area while the other mode's is in the frame: its windows, their
/// pages, rows and uses, and whether it was hidden. Empty at first.
#[derive(Default)]
pub struct BrowserArea {
    stack: Option<Stack>,
}

impl std::fmt::Debug for BrowserArea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let windows = (self.stack.iter())
            .map(|stack| stack.splits.iter().count())
            .sum::<usize>();
        f.debug_struct("BrowserArea")
            .field("windows", &windows)
            .finish()
    }
}

/// The browser area as a restart hands it over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AreaLayout {
    /// The page buffers its windows show, top to bottom.
    pub pages: Vec<BufferId>,
    /// Their rows: [`Tiling::Window`] for one, else one run [`Way::Down`] of windows.
    pub tiling: Tiling,
    /// The selected window's place among them, if one of them was selected.
    pub selected: Option<usize>,
    /// Whether the area was hidden.
    pub hidden: bool,
}

impl Editor {
    /// Takes the browser area out of the frame and puts `area` in, as a spaces mode switch
    /// does: each keeps its windows, pages, rows and whether it is hidden, and the one put in
    /// shows if it showed. A window of the area put in whose page was killed meanwhile is left
    /// out. The selection leaves the area for the tree's window selected last. Ends isearch.
    pub fn swap_area(&mut self, area: BrowserArea) -> BrowserArea {
        let showed = self.area_shown();
        if showed {
            self.set_area_shown(false);
        }
        let mut old = BrowserArea {
            stack: std::mem::replace(&mut self.area.stack, area.stack),
        };
        if let Some(stack) = &mut old.stack {
            stack.hidden = !showed;
        }
        self.drop_dead_pages();
        let shows = (self.area.stack.as_mut()).is_some_and(|stack| {
            let shows = !stack.hidden;
            stack.hidden = true;
            shows
        });
        if shows {
            self.set_area_shown(true);
        }
        self.lay_out(self.frame.size());
        old
    }

    /// The kept windows of a hidden area whose pages are gone leave it; an area left with
    /// none is empty.
    fn drop_dead_pages(&mut self) {
        let dead: Vec<WindowId> = (self.area.stack.iter())
            .flat_map(|stack| &stack.kept)
            .filter(|window| !self.buffer(window.buffer()).is_some_and(Buffer::is_page))
            .map(Window::id)
            .collect();
        let Some(stack) = &mut self.area.stack else {
            return;
        };
        if dead.len() == stack.kept.len() && !dead.is_empty() {
            self.area.stack = None;
            return;
        }
        for id in &dead {
            stack.splits.remove(*id, &self.frame);
            stack.uses.retain(|(other, _)| other != id);
            stack.kept.retain(|window| window.id() != *id);
        }
        if !dead.is_empty() {
            stack.splits.balance();
        }
    }

    /// The browser area as a restart hands it over, if it has a window.
    pub fn area_layout(&self) -> Option<AreaLayout> {
        let stack = self.area.stack.as_ref()?;
        let ids: Vec<WindowId> = stack.splits.iter().collect();
        let window = |id: WindowId| {
            if stack.hidden {
                stack.kept.iter().find(|window| window.id() == id)
            } else {
                self.window_by_id(id)
            }
        };
        let pages: Option<Vec<BufferId>> = (ids.iter())
            .map(|&id| window(id).map(Window::buffer))
            .collect();
        let selected = (!stack.hidden && self.area_selected())
            .then(|| ids.iter().position(|&id| id == self.tiled_id()))
            .flatten();
        Some(AreaLayout {
            pages: pages?,
            tiling: stack.splits.tiling(),
            selected,
            hidden: stack.hidden,
        })
    }

    /// Lays the browser area out as `layout` says, as a restart takes it over, if the area has
    /// no window yet: a window for each of its pages that is a page buffer, top to bottom, their
    /// rows as its tiling gives them, or shared evenly when it does not give them for exactly
    /// these windows; the one selected selected, and hidden if it was. Returns the windows, top
    /// to bottom: none when the area had one already or no page is left.
    pub fn set_area_layout(&mut self, layout: &AreaLayout) -> Vec<WindowId> {
        let pages: Vec<BufferId> = (layout.pages.iter().copied())
            .filter(|&page| self.buffer(page).is_some_and(Buffer::is_page))
            .collect();
        if self.area.stack.is_some() || pages.is_empty() {
            return Vec::new();
        }
        let given = pages.len() == layout.pages.len() && stacked(&layout.tiling, pages.len());
        let even = || match pages.len() {
            1 => Tiling::Window,
            n => Tiling::Run {
                way: Way::Down,
                children: vec![(1, Tiling::Window); n],
            },
        };
        let tiling = if given { layout.tiling.clone() } else { even() };
        let first = WindowId::new(self.next_window);
        let mut next = self.next_window + 1;
        let Ok((splits, ids)) = Splits::from_tiling(&tiling, first, &mut next) else {
            return Vec::new();
        };
        self.isearch_exit();
        self.next_window = next;
        self.area.stack = Some(Stack {
            splits,
            kept: Vec::new(),
            uses: Vec::new(),
            hidden: false,
        });
        for (&id, &page) in ids.iter().zip(&pages) {
            self.insert_outside_tree(Window::new(id, page));
        }
        // Laid out first, as a window with no cells is never selected.
        self.lay_out(self.frame.size());
        let selected = (layout.selected)
            .filter(|_| given && !layout.hidden)
            .and_then(|at| ids.get(at).copied());
        if let Some(window) = selected {
            self.select_window(window);
        }
        if layout.hidden {
            self.set_area_shown(false);
        }
        ids
    }
}

/// Whether `tiling` is `count` windows stacked: one window, or one run down of them.
fn stacked(tiling: &Tiling, count: usize) -> bool {
    match tiling {
        Tiling::Window => count == 1,
        Tiling::Run { way, children } => {
            *way == Way::Down
                && children.len() == count
                && (children.iter()).all(|(weight, child)| *weight > 0 && *child == Tiling::Window)
        }
    }
}
