//! `M-y`'s preview in the window behind its float, as consult-yank-pop's (ADR 0233, PR F): the
//! window's buffer drawn with the selected entry put where `RET` would put it, at each cursor or
//! in place of what the last yank inserted, in the region's face, as
//! `consult-preview-insertion` inherits it. Only drawing reads it: nothing is edited, so no undo,
//! revision, save state or agent sees it, and `C-g` has nothing to take out.
//!
//! Must not depend on: the host's window, threads or I/O.
//!
//! - The text drawn is a copy of the buffer's display model and highlights with the entry spliced
//!   in, O(log n) a cursor plus the bytes put in; nothing is parsed, and the text after the
//!   insertion keeps its colours, moved along.
//! - At most [`MOST_DRAWN`] bytes of an entry are drawn, which no window shows past.
//! - The cursors are after what each put in, where `RET` leaves them. The view is the window's
//!   own while the primary one is in it, else with its line halfway down.
//! - A secret entry, a buffer that may hold secrets or one `RET` would refuse to yank into draws
//!   nothing: the window draws its own.
//! - Its rows are shaped as the prompt's buffer's at a revision of their own, so that no row of
//!   the buffer's text is taken for one of them.

use std::ops::Range;

use super::{StandIn, wrap_as_display};
use crate::buffer::BufferId;
use crate::display_map::{DisplayPoint, DisplaySnapshot};
use crate::editor::Editor;
use crate::frame::{self, CellRect};
use crate::minibuffer::PromptId;
use crate::selection::{MarkActive, Selection, SelectionSet};
use crate::syntax::Highlights;
use crate::window::{self, Recenter, Screen, Scroll, Window, WindowId};

/// The most bytes of an entry the window behind draws: more than any window shows.
const MOST_DRAWN: usize = 1024 * 1024;

/// What the window behind `M-y`'s float draws in place of its buffer's text.
pub(super) struct Spliced {
    /// The entry put in.
    entry: u64,
    /// The revision its rows are shaped at, under the prompt's buffer.
    generation: u64,
    display: DisplaySnapshot,
    highlights: Option<Highlights>,
    /// Where the entry's text went in the text drawn, in the cursors' order.
    inserted: Vec<Range<usize>>,
}

impl Editor {
    /// Brings the stand-in in step with `M-y`'s selected entry, and gives whether the innermost
    /// prompt is a `M-y` list that draws behind its float.
    pub(super) fn fit_insertion(&mut self) -> bool {
        if !self.previews_behind() || !self.lists_kills() {
            return false;
        }
        let Some(prompt) = self.prompt().map(crate::minibuffer::Prompt::id) else {
            return false;
        };
        let index = self.tree_index();
        let buffer = self.windows[index].buffer();
        let entry = (self.selected_kill())
            .filter(|entry| !entry.is_secret())
            .map(crate::kill::KillEntry::id)
            .filter(|_| self.safe_behind(buffer));
        let Some(entry) = entry else {
            self.behind.stand_in = None;
            return true;
        };
        if self
            .insertion_stand_in()
            .is_some_and(|(_, spliced)| spliced.entry == entry)
        {
            return true;
        }
        self.behind.insertions += 1;
        let generation = self.behind.insertions;
        self.behind.stand_in = self.make_insertion_stand_in(prompt, index, (entry, generation));
        true
    }

    /// The stand-in that draws an entry put in, and what it draws, while it still stands and
    /// its buffer has not changed nor been found to hold secrets since.
    pub(super) fn insertion_stand_in(&self) -> Option<(&StandIn, &Spliced)> {
        let stand_in = self.standing()?;
        let spliced = stand_in.insertion.as_deref()?;
        let buffer = self.buffer(stand_in.window.buffer())?;
        let same = buffer.revision() == stand_in.revision && !buffer.verdict().is_withheld();
        same.then_some((stand_in, spliced))
    }

    /// A stand-in for the window at `index` that draws its buffer with the entry `entry` put
    /// where `RET` would put it, its rows shaped at `generation`.
    fn make_insertion_stand_in(
        &self,
        prompt: PromptId,
        index: usize,
        (entry, generation): (u64, u64),
    ) -> Option<StandIn> {
        let found = self.kills.ring.iter().find(|found| found.id() == entry)?;
        let edits = self.yank_preview(found, index, MOST_DRAWN)?;
        let real = &self.windows[index];
        let under = *self.regions(real.id())?;
        let shown = self.buffer(real.buffer())?;
        let pairs: Vec<(Range<usize>, &str)> = (edits.iter())
            .map(|(range, text)| (range.clone(), text.as_str()))
            .collect();
        let (display, highlights) = shown.spliced_display(&pairs);
        let display = display.at_revision(generation);
        let inserted = inserted_ranges(&pairs);
        let mut window = Window::new(real.id(), real.buffer());
        let regions = self.regions_for(&window, under);
        window.set_size(regions.text.view_size());
        wrap_as_display(&mut window, (shown, &display), &self.frame);
        let parts = (inserted.iter())
            .map(|range| Selection {
                cursor: range.end,
                mark: None,
                goal: None,
            })
            .collect();
        let last = inserted.len().checked_sub(1)?;
        let primary = real.selections.primary_index().min(last);
        let selections = SelectionSet::from_parts(parts, primary)?;
        let at = selections.primary().cursor;
        let own = real.scroll();
        let start = moved_past(own.start, &pairs);
        window.restore_positions(selections, Scroll { start, ..own }, &display);
        let rows = window.size().rows;
        window.realize(&display, at, rows);
        window.realize_view(&display);
        let (row, top) = (window.cursor_row(&display), window.top_row(&display));
        if row < top || row >= top.saturating_add(rows) {
            let middle = window::recenter_top(row, window.size(), Recenter::Middle);
            window.set_top(middle, &display);
        }
        crate::editor::view::follow_in(&mut window, (&display, self.row_heights()), None);
        while window.realize_view(&display) {
            crate::editor::view::follow_in(&mut window, (&display, self.row_heights()), None);
        }
        Some(StandIn {
            prompt,
            window,
            revision: shown.revision(),
            regions,
            under,
            excerpt: false,
            at: None,
            insertion: Some(Box::new(Spliced {
                entry,
                generation,
                display,
                highlights,
                inserted,
            })),
        })
    }

    /// While the tiled window `id` draws, behind `M-y`'s float, its buffer with the selected
    /// entry put in (ADR 0233, PR F): that text's display model and highlights, the buffer and
    /// revision its rows are shaped as, the prompt's and one of their own, and where the primary
    /// cursor is in it. Only drawing reads this.
    pub fn drawn_insertion(
        &self,
        id: WindowId,
    ) -> Option<(
        DisplaySnapshot,
        Option<&Highlights>,
        BufferId,
        u64,
        DisplayPoint,
    )> {
        let (stand_in, spliced) = self.insertion_stand_in()?;
        if stand_in.window.id() != id {
            return None;
        }
        let display = spliced.display.clone();
        let cursor = stand_in.window.cursor_point(&display);
        let prompt = self.prompt()?.buffer();
        Some((
            display,
            spliced.highlights.as_ref(),
            prompt,
            spliced.generation,
            cursor,
        ))
    }

    /// The cells of what the entry put in takes in the tiled window `id`, as `screen` shows it
    /// ([`Editor::drawn_screen_of`]), into `out`, which is emptied first: the host draws them in
    /// the region's face. Empty unless the window draws an entry put in.
    pub fn insertion_cells(&self, id: WindowId, screen: &Screen, out: &mut Vec<CellRect>) {
        out.clear();
        let Some((stand_in, spliced)) = self.insertion_stand_in() else {
            return;
        };
        if stand_in.window.id() != id {
            return;
        }
        let parts = (spliced.inserted.iter())
            .map(|range| Selection {
                cursor: range.end,
                mark: Some(range.start),
                goal: None,
            })
            .collect();
        let Some(mut regions) = SelectionSet::from_parts(parts, 0) else {
            return;
        };
        regions.set_mark_active(MarkActive::Active);
        let text = stand_in.regions.text;
        frame::region_cells(text, screen, &spliced.display, &regions, out);
    }

    /// Lays out into `out` the rows the tiled window `id` draws of its buffer with an entry put
    /// in, and gives whether it draws them.
    pub(in crate::editor) fn insertion_screen(&self, id: WindowId, out: &mut Screen) -> bool {
        let Some((stand_in, spliced)) = self.insertion_stand_in() else {
            return false;
        };
        if stand_in.window.id() != id {
            return false;
        }
        stand_in
            .window
            .screen_into((&spliced.display, None), self.row_heights(), out);
        true
    }

    /// The window the tiled window `id` draws with an entry put in, its buffer, its regions and
    /// the text it draws, for the gutter: its rows' lines are the text drawn's.
    pub(in crate::editor) fn insertion_window(
        &self,
        id: WindowId,
    ) -> Option<(
        &Window,
        &crate::buffer::Buffer,
        frame::WindowRegions,
        &DisplaySnapshot,
    )> {
        let (stand_in, spliced) = self.insertion_stand_in()?;
        let buffer = self.buffer(stand_in.window.buffer())?;
        (stand_in.window.id() == id).then_some((
            &stand_in.window,
            buffer,
            stand_in.regions,
            &spliced.display,
        ))
    }
}

/// Where each edit's text goes once all of `edits`, in order, are made.
fn inserted_ranges(edits: &[(Range<usize>, &str)]) -> Vec<Range<usize>> {
    let mut shift = 0isize;
    (edits.iter())
        .map(|(range, text)| {
            let start = range.start.saturating_add_signed(shift);
            shift += text.len() as isize - range.len() as isize;
            start..start + text.len()
        })
        .collect()
}

/// Where `offset` is once `edits` are made: moved by each that ends at or before it, and to the
/// start of one that holds it.
fn moved_past(offset: usize, edits: &[(Range<usize>, &str)]) -> usize {
    let mut shift = 0isize;
    for (range, text) in edits {
        if range.end <= offset && range.start < offset {
            shift += text.len() as isize - range.len() as isize;
        } else if range.start < offset {
            return range.start.saturating_add_signed(shift);
        } else {
            break;
        }
    }
    offset.saturating_add_signed(shift)
}

#[cfg(test)]
mod tests;
