//! Keeping each window's wrap of its buffer in step (ADR 0100, ADR 0103): turning wrapping on
//! and off, following a change on clones before it commits, a width or a text that changed
//! under it, and the jobs that wrap off the UI thread and their reports.
//!
//! Must not depend on: `command` or `keymap`, threads or the clock; the host runs the jobs.
//!
//! - Only tiled windows wrap, and a review comment's draft; no other prompt's does.
//! - A window holds a wrap only while its buffer wraps, and drops it when it shows another
//!   buffer; its place keeps the top's offset.
//! - Each command, wheel scroll, resize and report gives each wrap its budget anew, which
//!   its edits and the rows wrapped near the view share (ADR 0102, ADR 0103).
//! - The `C-x b` preview's buffer is shown by no window, so the editor keeps its wrap at the
//!   preview's width: provisional, one row a logical line, made in O(log n) when the preview
//!   changes buffer, width or text, and wrapped near the preview's start within each
//!   command's budget. No job wraps the rest, as nothing scrolls a preview (ADR 0104).

use super::follow::clip_selections;
use super::{Editor, Preview};
use crate::buffer::{BufferId, Rewrap};
use crate::display_map::DisplaySnapshot;
use crate::display_map::wrap_map::{COMMAND_BUDGET, WrapJob, WrapMap, WrapReport};
use crate::frame::CellRect;
use crate::selection::{OffsetEdit, follow_offset};
use crate::sum_tree::Bias;
use crate::window::{Scroll, Window};

/// The preview's rows of the buffer it shows.
pub(super) struct PreviewWrap {
    id: BufferId,
    /// The buffer's revision and the preview's width the rows were made for.
    revision: u64,
    columns: usize,
    wrap: WrapMap,
}

/// A window's wrap and view once a change of its buffer is in, by window position.
pub(super) type MovedViews = Vec<(usize, Option<WrapMap>, Scroll)>;

impl PreviewWrap {
    /// Whether these are rows of buffer `id`.
    pub(super) fn shows(&self, id: BufferId) -> bool {
        self.id == id
    }
}

impl Editor {
    /// Wraps the long lines of `id` in the windows that show it, each at its own width, or
    /// stops, as `toggle-truncate-lines` does (ADR 0100). Returns whether that changed.
    pub fn set_wraps(&mut self, id: BufferId, wraps: bool) -> bool {
        let Some(buffer) = self.buffer_mut(id) else {
            return false;
        };
        if buffer.wraps() == wraps {
            return false;
        }
        buffer.set_wraps(wraps);
        // The buffer float's window too, at its own width (ADR 0193).
        let float = self.buffer_float_index();
        for index in (0..self.tiled_count()).chain(float) {
            if self.windows[index].buffer() == id {
                self.follow_window(index);
            }
        }
        // A docked composer takes as many rows as it shows (ADR 0170).
        self.dock_edited(id);
        true
    }

    /// Brings the windows showing `id` along with text that a load put in, which no splice
    /// led to: a wrap starts over, its top in the text as before. Once the text is all in, a
    /// file whose name gives no mode takes the one its shebang gives (ADR 0192).
    pub fn loaded(&mut self, id: BufferId) {
        // All in and judged ordinary, a file whose name gives no mode takes its shebang's
        // (ADR 0192).
        self.take_file_mode(id);
        self.clip_to_load(id);
        self.breakpoints_come_back(id);
        self.take_closed_built(id);
        // A search's row asked to go to its line once it has come (ADR 0114).
        self.go_to_visit_place(id);
        // And a file opened at a line, to that (ADR 0394).
        self.go_to_opened_place(id);
        self.refill_wraps();
        // A previewed buffer's part too, and `C-x b`'s stand-in (ADR 0232).
        self.fit_preview();
        self.behind_changed(id);
        for index in 0..self.tiled_count() {
            if self.windows[index].buffer() == id {
                self.sync_wrap(index);
                let (window, buffer) = self.window_mut(index);
                let display = buffer.drawn();
                window.realize_view(&display);
            }
        }
    }

    /// Puts the cursors and tops of the windows that show `id` back into its text, where it is shorter than what came
    /// before: a file's first characters were read in the wrong encoding (ADR 0384, step 8).
    fn clip_to_load(&mut self, id: BufferId) {
        for index in 0..self.windows.len() {
            let window = &self.windows[index];
            let scroll = window.scroll();
            let Some(buffer) = self.buffer(id).filter(|_| window.buffer() == id) else {
                continue;
            };
            // Such a place may be inside a character now, too.
            let fits = |at: usize| buffer.text().clip_offset(at, Bias::Left) == at;
            let fit =
                (window.selections.iter()).all(|it| fits(it.cursor) && it.mark.is_none_or(fits));
            if fit && fits(scroll.start) {
                continue;
            }
            let (text, display) = (buffer.text(), buffer.drawn());
            let mut set = window.selections.clone();
            clip_selections(&mut set, &display, &[], true, None);
            let start = text.line_start(text.offset_to_point(scroll.start.min(text.len())).row);
            let scroll = Scroll { start, ..scroll };
            self.windows[index].restore_positions(set, scroll, &display);
        }
    }

    /// Makes the window at `index` hold a wrap while its buffer wraps, at its width, of its
    /// text as it is now: a text that no splice led to, as a load's, starts it over. While a
    /// buffer that does not wrap has blocks or scaled lines, the window holds rows that do not
    /// wrap, which count the blocks' rows and weigh the scaled lines' (ADR 0250, ADR 0246).
    pub(super) fn sync_wrap(&mut self, index: usize) {
        if !self.may_wrap(index) {
            return;
        }
        // What it wraps here, and as it follows next, spends from the command's one budget,
        // a new wrap's own included (ADR 0112).
        let budget = self.gather_wrap_budget();
        // In the frame's cells and a scaled line's (ADR 0246).
        let columns = self
            .frame
            .row_heights()
            .columns(self.columns_to_wrap(index));
        let (window, buffer) = self.window_mut(index);
        let display = buffer.drawn();
        let (wraps, revision) = (buffer.wraps(), buffer.revision());
        let blocks = !wraps && (display.has_blocks() || display.has_scaled_lines());
        let held = window.wrap_map().map(WrapMap::is_unwrapped);
        if held.is_some_and(|unwrapped| unwrapped != blocks) {
            // Wrapping came or went with tall rows there: the rows start over as the buffer wants.
            window.set_wrap(None, &display, revision);
        }
        if blocks {
            if window.wrap_map().is_none() {
                window.set_wrap(Some(WrapMap::unwrapped(&display)), &display, revision);
            } else if window.wrap_revision() != revision {
                if let Some(wrap) = window.wrap_map_mut() {
                    wrap.reset(&display);
                }
                window.set_wrap_revision(revision);
            }
            self.wrap_pool = budget;
            return;
        }
        let unspent = match (wraps, window.wrap_map().is_some()) {
            (true, false) => {
                let mut wrap = WrapMap::provisional(&display, columns, buffer.wrap_rule());
                wrap.take_budget();
                wrap.give_budget(budget);
                window.set_wrap(Some(wrap), &display, revision);
                0
            }
            (false, true) => {
                window.set_wrap(None, &display, revision);
                budget
            }
            (true, true) => {
                let stale = window.wrap_revision() != revision;
                if let Some(wrap) = window.wrap_map_mut() {
                    wrap.give_budget(budget);
                    if stale {
                        wrap.reset(&display);
                    }
                    wrap.set_columns(columns, &display);
                }
                window.set_wrap_revision(revision);
                if stale {
                    window.realize_top(&display);
                }
                // Wide enough to wrap again, it shows from the left edge (ADR 0104).
                let scroll = window.scroll();
                if scroll.left != 0 && window.rows(&display).wrapped() {
                    window.set_scroll(Scroll { left: 0, ..scroll });
                }
                0
            }
            (false, false) => budget,
        };
        self.wrap_pool = unspent;
    }

    /// The columns the window at `index` wraps its buffer's lines in (ADR 0327).
    fn columns_to_wrap(&self, index: usize) -> usize {
        let window = &self.windows[index];
        let columns = window.size().columns;
        (self.buffer(window.buffer())).map_or(columns, |buffer| buffer.wrap_columns(columns))
    }

    /// Whether the window at `index` holds rows that do not wrap while its buffer has neither
    /// blocks nor scaled lines, nor wraps. O(1).
    fn holds_unwanted_rows(&self, index: usize) -> bool {
        let Some(window) = self.windows.get(index) else {
            return false;
        };
        let Some(buffer) = self.buffer(window.buffer()) else {
            return false;
        };
        let display = buffer.drawn();
        window.wrap_map().is_some_and(WrapMap::is_unwrapped)
            && !(buffer.wraps() || display.has_blocks() || display.has_scaled_lines())
    }

    /// Whether the window at `index` may wrap: a tiled one, a buffer float's (ADR 0193), or a
    /// prompt's whose answer grows (ADR 0122, ADR 0241).
    fn may_wrap(&self, index: usize) -> bool {
        index < self.tiled_count()
            || self.buffer_float_index() == Some(index)
            || self.is_growing_window(index)
    }

    /// Gives the wraps their budget for what comes next: a command, a wheel scroll, a resize or
    /// a report. All windows share one (ADR 0112): the selected tiled window holds it first, or a
    /// buffer float that shows (ADR 0193), and each window that wraps or follows its cursor after it takes what is left
    /// ([`Editor::pass_wrap_budget`]). Between them it waits in the editor's pool. The host
    /// calls it before each slice of an undo or a redo that goes on over turns, as the
    /// dispatcher's [`Editor::begin_undo_group`] does before a command (ADR 0119).
    pub fn refill_wraps(&mut self) {
        self.gather_wrap_budget();
        self.wrap_pool = COMMAND_BUDGET;
        // A buffer float that shows is where keys go, and holds it first (ADR 0193).
        let first = (self.buffer_float_index())
            .filter(|&index| index == self.selected)
            .unwrap_or_else(|| self.tiled_index());
        self.pass_wrap_budget(first);
    }

    /// Takes what is left of the command's wrap budget, from the pool and every wrap, which
    /// keep none of it.
    pub(super) fn gather_wrap_budget(&mut self) -> usize {
        let mut left = std::mem::take(&mut self.wrap_pool);
        for window in &mut self.windows {
            if let Some(wrap) = window.wrap_map_mut() {
                left = left.saturating_add(wrap.take_budget());
            }
        }
        left.min(COMMAND_BUDGET)
    }

    /// Moves what is left of the command's wrap budget into the wrap of the window at `index`,
    /// or into the pool while it has none (ADR 0112).
    pub(super) fn pass_wrap_budget(&mut self, index: usize) {
        let left = self.gather_wrap_budget();
        match self.windows.get_mut(index).and_then(Window::wrap_map_mut) {
            Some(wrap) => wrap.give_budget(left),
            None => self.wrap_pool = left,
        }
    }

    /// The tiled windows on buffer `id`, by position.
    pub(super) fn tiled_on(&self, id: BufferId) -> impl Iterator<Item = usize> + '_ {
        (0..self.tiled_count()).filter(move |&index| self.windows[index].buffer() == id)
    }

    /// Wraps the provisional rows in view of each tiled window on `id`, within what is left of the
    /// command's wrap budget, which the selected one holds again after: for text the host wrote
    /// into it with no command, whose end wraps them, so that no frame drawn before the job's
    /// report shows them unwrapped. No view moves.
    pub(super) fn wrap_views_on(&mut self, id: BufferId) {
        for index in 0..self.tiled_count() {
            if self.windows[index].buffer() != id {
                continue;
            }
            self.pass_wrap_budget(index);
            let (window, buffer) = self.window_mut(index);
            let display = buffer.drawn();
            while window.realize_view(&display) {}
        }
        self.pass_wrap_budget(self.tiled_index());
    }

    /// The wraps and views of the windows showing `id` once a change is in, `display` showing
    /// it then: each wrap follows `rewrap` on a clone, the one that holds the command's budget
    /// first and the others within what it leaves (ADR 0112), and each top follows `steps` as a
    /// marker. Nothing here changes the editor; [`Editor::commit_views`] puts
    /// them in.
    pub(super) fn moved_views(
        &self,
        id: BufferId,
        display: &DisplaySnapshot,
        steps: &[Vec<OffsetEdit>],
        rewrap: &Rewrap,
    ) -> MovedViews {
        self.moved_views_to(id, display, rewrap, |window| {
            steps.iter().fold(window.scroll().start, |top, edits| {
                follow_offset(top, edits, Bias::Left)
            })
        })
    }

    /// As [`Editor::moved_views`], each window's top going where `top` says: where its top
    /// was has followed the change already, as an undo staged over several turns follows it
    /// (ADR 0119).
    pub(super) fn moved_views_to(
        &self,
        id: BufferId,
        display: &DisplaySnapshot,
        rewrap: &Rewrap,
        top: impl Fn(&Window) -> usize,
    ) -> MovedViews {
        let mut moved = Vec::new();
        let revision = self.buffer(id).map_or(0, |buffer| buffer.revision());
        let mut showing: Vec<usize> = (0..self.windows.len())
            .filter(|&index| self.windows[index].buffer() == id)
            .collect();
        showing.sort_by_key(|&index| {
            let wrap = self.windows[index].wrap_map();
            std::cmp::Reverse(wrap.map_or(0, WrapMap::budget_left))
        });
        let mut budget = 0;
        for index in showing {
            let window = &self.windows[index];
            // A wrap that missed a change since cannot follow this one's splices.
            let whole = window.wrap_revision() != revision;
            let mut scroll = window.scroll();
            scroll.start = top(window);
            let wrap = window.wrap_map().map(|wrap| {
                let mut wrap = wrap.clone();
                wrap.give_budget(std::mem::take(&mut budget));
                match rewrap {
                    Rewrap::Splices(splices) if !whole => wrap.edit(splices),
                    _ => wrap.reset(display),
                }
                // A provisional row at the top is wrapped, so that the view does not show
                // from its logical line's start.
                wrap.realize(display, scroll.start, 0);
                budget = wrap.take_budget();
                wrap
            });
            moved.push((index, wrap, scroll));
        }
        // What is left goes back to the one that held it.
        if let Some((_, Some(wrap), _)) = moved.first_mut() {
            wrap.give_budget(budget);
        }
        moved
    }

    /// Puts in what [`Editor::moved_views`] made, once `id`'s change is in. Nothing here can
    /// panic (ADR 0053).
    pub(super) fn commit_views(&mut self, id: BufferId, moved: MovedViews) {
        let revision = self.buffer(id).map_or(0, |buffer| buffer.revision());
        let tiled = self.tiled_count();
        for (index, wrap, scroll) in moved {
            if let Some(window) = self.windows.get_mut(index) {
                window.follow_change(wrap, scroll, revision);
                // Another tiled window follows its cursor when the command ends (ADR 0112).
                let id = window.id();
                if index < tiled && index != self.selected && !self.moved_windows.contains(&id) {
                    self.moved_windows.push(id);
                }
            }
            // An edit that took the buffer's last block or scaled line away leaves rows that
            // do not wrap, which it no longer wants: they go now, before another edit of the
            // same command splices them (ADR 0250).
            if self.holds_unwanted_rows(index) {
                self.sync_wrap(index);
            }
        }
        // A prompt's answer may take more rows or fewer (ADR 0122), and a docked window's
        // (ADR 0170).
        self.answer_edited(id);
        self.dock_edited(id);
        // `C-x b`'s stand-in follows as a window that shows it does (ADR 0232).
        self.behind_changed(id);
    }

    /// The jobs the windows' wraps want run off the UI thread, each superseding its window's
    /// running one where it should (ADR 0100). The host runs them and hands back each report
    /// to [`Editor::take_wrap_report`].
    pub fn take_wrap_jobs(&mut self) -> Vec<WrapJob> {
        let mut jobs = Vec::new();
        for index in 0..self.windows.len() {
            if !self.may_wrap(index) {
                continue;
            }
            self.sync_wrap(index);
            let (window, buffer) = self.window_mut(index);
            let display = buffer.drawn();
            if let Some(job) = window
                .wrap_map_mut()
                .and_then(|wrap| wrap.take_job(&display))
            {
                jobs.push(job);
            }
        }
        jobs
    }

    /// Takes a job's report into the window whose wrap made it, if it still shows that wrap.
    /// The rows in view may break otherwise, but the text at the top stays in the first row
    /// (ADR 0100). Returns whether a frame is needed.
    pub fn take_wrap_report(&mut self, report: WrapReport) -> bool {
        let found = (0..self.windows.len())
            .filter(|&index| self.may_wrap(index))
            .find(|&index| (self.windows[index].wrap_map()).is_some_and(|wrap| wrap.owns(&report)));
        let Some(index) = found else {
            return false;
        };
        self.refill_wraps();
        // A wrap that missed a change starts over, and drops the report.
        self.sync_wrap(index);
        let left = self.wheeled_off_end(index);
        let (window, buffer) = self.window_mut(index);
        let display = buffer.drawn();
        let taken = window
            .wrap_map_mut()
            .is_some_and(|wrap| wrap.take_report(report, &display));
        if taken {
            window.realize_view(&display);
            if !left {
                self.follow_window(index);
            }
        }
        taken
    }

    /// The preview's wrap of `id` at `revision`, `columns` wide, if it has that one.
    pub(super) fn preview_wrap_of(
        &self,
        id: BufferId,
        revision: u64,
        columns: usize,
    ) -> Option<&WrapMap> {
        self.preview_wrap
            .as_ref()
            .filter(|kept| kept.id == id && kept.revision == revision && kept.columns == columns)
            .map(|kept| &kept.wrap)
    }

    /// Brings the preview's wrap in step with what it previews, after each command: made anew
    /// for another buffer, width or text, dropped for a buffer that does not wrap, and wrapped
    /// near the preview's start within the command's budget.
    pub(super) fn fit_preview(&mut self) {
        let previewed = match self.preview() {
            Some(Preview::Buffer { id, start, .. }) => Some((id, start)),
            _ => None,
        };
        let region = self.prompt_layout().map(|layout| layout.regions.preview);
        // As wide as a window on it would wrap.
        let wanted = previewed
            .zip(region)
            .filter(|(_, region)| region.rows > 0 && region.columns > 0)
            .and_then(|((id, start), region)| {
                let buffer = self.buffer(id).filter(|buffer| buffer.wraps())?;
                let rule = buffer.wrap_rule();
                let region = CellRect {
                    columns: buffer.wrap_columns(region.columns),
                    ..region
                };
                Some((id, start, region, buffer.drawn(), (buffer.revision(), rule)))
            });
        let Some((id, start, region, display, (revision, rule))) = wanted else {
            self.preview_wrap = None;
            return;
        };
        let kept = self.preview_wrap.take().filter(|kept| {
            kept.id == id && kept.revision == revision && kept.columns == region.columns
        });
        let mut kept = kept.unwrap_or_else(|| PreviewWrap {
            id,
            revision,
            columns: region.columns,
            wrap: WrapMap::provisional(
                &display,
                self.frame.row_heights().columns(region.columns),
                rule,
            ),
        });
        kept.wrap.refill();
        kept.wrap.realize(&display, start, region.rows);
        self.preview_wrap = Some(kept);
    }
}
