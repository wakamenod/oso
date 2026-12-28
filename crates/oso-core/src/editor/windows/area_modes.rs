//! The browser area of each side, each space, spaces off and no space (ADRs 0234, 0253), and
//! its layout as data for a restart.
//!
//! Must not depend on: `command`, `keymap`, the host's window or the browser; the host keeps
//! the other sides' areas, sets each side's share, and reads and writes a restart's state.
//!
//! - **A side's switch** takes the area out of the frame with the tree, hidden or not, and puts
//!   the other side's in ([`Editor::swap_area`]); the share is the frame's, which the host sets
//!   for the side in front. A page killed while its side was away leaves its windows when the
//!   area comes back.
//! - **A restart** carries each side's area as an [`AreaLayout`]: its pages in its windows'
//!   order, their tiling, the selected one, and whether it was hidden. A layout whose tiling
//!   does not hold exactly its pages stacks them, their rows shared evenly.

use super::{Placed, Stack};
use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;
use crate::frame::{Splits, Tiling, Way};
use crate::window::{Window, WindowId};

/// One side's browser area while another side's is in the frame: its windows, their pages, rows
/// and uses, and whether it was hidden. Empty at first.
#[derive(Default)]
pub struct BrowserArea {
    pub(super) stack: Option<Stack>,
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

impl BrowserArea {
    /// This area's layout as a restart hands it over, if it has a window (ADR 0253): its pages
    /// in its windows' order, their tiling, and whether it was hidden; none is selected, as an
    /// area out of the frame holds no selection.
    pub fn layout(&self) -> Option<AreaLayout> {
        let stack = self.stack.as_ref()?;
        let pages: Option<Vec<BufferId>> = (stack.splits.iter())
            .map(|id| {
                (stack.kept.iter())
                    .find(|window| window.id() == id)
                    .map(Window::buffer)
            })
            .collect();
        Some(AreaLayout {
            pages: pages?,
            tiling: stack.splits.tiling(),
            selected: None,
            hidden: stack.hidden,
        })
    }
}

/// The browser area as a restart hands it over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AreaLayout {
    /// The page buffers its windows show, in their order: left to right, top to bottom.
    pub pages: Vec<BufferId>,
    /// Their tiling: [`Tiling::Window`] for one, else the runs the person split them into,
    /// below one another as new pages went (ADR 0234, 2026-12-07).
    pub tiling: Tiling,
    /// The selected window's place among them, if one of them was selected.
    pub selected: Option<usize>,
    /// Whether the area was hidden.
    pub hidden: bool,
}

impl Editor {
    /// Takes the browser area out of the frame and puts `area` in, as a switch of sides (a
    /// space's or spaces mode's) does: each keeps its windows, pages, rows and whether it is hidden, and the one put in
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
        // Told for the side that left.
        self.area.pages.clear();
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

    /// Shows the page buffer `buffer` in `area`, another side's area out of the frame, as
    /// [`Editor::place_page`] shows one in the frame's: in a new window below its others, the
    /// rows shared evenly, or, with no room for one more, in its window used least recently. The
    /// area shows when it comes back in, hidden before or not (ADR 0253, a page a session
    /// shows). The frame, its windows, the selection and isearch are left as they are. Nothing
    /// for a buffer that is not a page's or does not exist.
    pub fn place_page_away(&mut self, area: &mut BrowserArea, buffer: BufferId) -> Option<Placed> {
        if !self.buffer(buffer).is_some_and(Buffer::is_page) {
            return None;
        }
        let rows = self.frame.echo.row;
        let full = (area.stack.as_ref())
            .filter(|stack| !stack.splits.fits_below(rows))
            .and_then(Stack::least_used);
        let placed = match (full, &mut area.stack) {
            (Some(window), Some(stack)) => {
                let kept = stack.kept.iter_mut().find(|kept| kept.id() == window)?;
                let replaced = kept.buffer();
                *kept = Window::new(window, buffer);
                Placed::Reused { window, replaced }
            }
            (_, stack) => {
                let window = self.new_window(buffer);
                let id = window.id();
                match stack {
                    Some(stack) => {
                        stack.splits.push_below(id);
                        stack.kept.push(window);
                    }
                    None => {
                        *stack = Some(Stack {
                            splits: Splits::new(id),
                            kept: vec![window],
                            uses: Vec::new(),
                            hidden: false,
                        });
                    }
                }
                Placed::New(id)
            }
        };
        self.area.clock += 1;
        let now = self.area.clock;
        if let Some(stack) = &mut area.stack {
            // An area out of the frame keeps its windows aside; `hidden` says whether it shows
            // when it comes back.
            stack.hidden = false;
            match stack.uses.iter_mut().find(|(id, _)| *id == placed.window()) {
                Some(use_) => use_.1 = now,
                None => stack.uses.push((placed.window(), now)),
            }
        }
        Some(placed)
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

    /// Closes the browser area's windows that show page `buffer`, which stays, as a page taken
    /// from the side's list does (ADR 0253): the others take their rows, and an area left with
    /// none is gone. Whether any closed.
    pub fn close_page_windows(&mut self, buffer: BufferId) -> bool {
        let shows = |editor: &Self| {
            (editor.area.stack.as_ref()).is_some_and(|stack| {
                stack.kept.iter().any(|window| window.buffer() == buffer)
                    || (!stack.hidden
                        && stack.splits.iter().any(|id| {
                            editor
                                .window_by_id(id)
                                .is_some_and(|w| w.buffer() == buffer)
                        }))
            })
        };
        if !shows(self) {
            return false;
        }
        self.isearch_exit();
        self.area_forget(buffer);
        true
    }

    /// Takes the windows that show page `buffer`, which stays, out of `area`, another side's area
    /// out of the frame, as [`Editor::close_page_windows`] does in the frame's: an area left with
    /// none is empty. The frame is left as it is.
    pub fn close_page_windows_away(&self, area: &mut BrowserArea, buffer: BufferId) {
        let Some(stack) = &mut area.stack else {
            return;
        };
        let showing: Vec<WindowId> = (stack.kept.iter())
            .filter(|window| window.buffer() == buffer)
            .map(Window::id)
            .collect();
        if !showing.is_empty() && showing.len() == stack.kept.len() {
            area.stack = None;
            return;
        }
        for id in &showing {
            stack.splits.remove(*id, &self.frame);
            stack.uses.retain(|(other, _)| other != id);
        }
        stack.kept.retain(|window| window.buffer() != buffer);
        for window in &mut stack.kept {
            window.places_mut().forget(buffer);
            window.jumps_mut().forget(buffer);
        }
        if !showing.is_empty() {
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
    /// no window yet: a window for each of its pages that is a page buffer, in order, as its
    /// tiling lays them out, or stacked, their rows shared evenly, when it does not hold
    /// exactly these windows; the one selected selected, and hidden if it was. Returns the
    /// windows in order: none when the area had one already or no page is left.
    pub fn set_area_layout(&mut self, layout: &AreaLayout) -> Vec<WindowId> {
        let pages: Vec<BufferId> = (layout.pages.iter().copied())
            .filter(|&page| self.buffer(page).is_some_and(Buffer::is_page))
            .collect();
        if self.area.stack.is_some() || pages.is_empty() {
            return Vec::new();
        }
        let even = match pages.len() {
            1 => Tiling::Window,
            n => Tiling::Run {
                way: Way::Down,
                children: vec![(1, Tiling::Window); n],
            },
        };
        let first = WindowId::new(self.next_window);
        let from = |tiling: &Tiling| {
            let mut next = self.next_window + 1;
            Splits::from_tiling(tiling, first, &mut next).map(|made| (made, next))
        };
        let given = (pages.len() == layout.pages.len() && layout.tiling.windows() == pages.len())
            .then(|| from(&layout.tiling).ok())
            .flatten();
        let given_ok = given.is_some();
        let Some(((splits, ids), next)) = given.or_else(|| from(&even).ok()) else {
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
            .filter(|_| given_ok && !layout.hidden)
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

#[cfg(test)]
#[path = "area_away_tests.rs"]
mod tests;
