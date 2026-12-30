//! Docked windows (ADR 0170): windows the split tree does not hold, laid out inside the tiled
//! window that shows their host buffer, from the rows it gives up at its bottom, above its
//! modeline. A native session's buffer hosts its to-do strip, its request's line and its
//! composer this way.
//!
//! Must not depend on: the host's threads or the window system; plain state over the editor's
//! windows.
//!
//! - A docked window is one of [`Editor::windows`]'s tiled windows, marked as docked under its
//!   host buffer and slot; the tree never holds it.
//! - One window carries a host's docks: the one showing the host that was selected last, else
//!   the first in the frame's order. None showing it hides them; they keep their state.
//! - The composer is as many rows as its text wraps to, or its lines while it truncates them, 1
//!   to [`MAX_COMPOSER`], and the strip at most [`MAX_STRIP`]; a request's line as many as its text
//!   has lines, at most [`MAX_REQUEST`]: its host breaks its rows at its width, and it never wraps
//!   (ADR 0180). The composer's rows are given first, the line's next, which gives up none of its
//!   rows, as its keys are all shown (ADR 0182).
//! - The composer floats over its host's text, above the other docks (ADR 0308): it takes none
//!   of the host's rows. While the host's window follows its transcript's end, the view keeps as
//!   many blank rows under the last as the float is high, or one for the pill a hidden composer
//!   with a draft leaves, and one more, so the newest row shows above it with a row between.
//! - A request's line lies over the host's text right above that float (ADR 0353), on the row that
//!   is blank else, and what counts the rows the float covers counts the line's with them.
//! - The person may hide the composer ([`Editor::set_dock_hidden`]): it keeps its buffer,
//!   selections and view, and is laid out nowhere until it is shown again.
//! - A host whose buffer has a footer ([`Editor::set_footer`]) has a row under its carved docks.
//! - A host no window of the tree shows, as a docked buffer is, hides what is docked under it.

mod attached;

use super::super::Editor;
use crate::buffer::{BufferId, Mode};
use crate::display_map::wrap_map;
use crate::frame::CellRect;
use crate::frame::docks::{DockAsk, empty_float_rows};
use crate::window::{DockSlot, ViewSize, Window, WindowId};

/// The most rows the composer takes; past them it scrolls: as many as a review's draft takes
/// (ADR 0122).
pub(in crate::editor) const MAX_COMPOSER: usize = crate::minibuffer::MAX_DRAFT_ROWS;
/// The most rows a request's line takes: as many as its host broke it into (ADR 0180).
pub(in crate::editor) const MAX_REQUEST: usize = 60;
/// The most rows the strip takes.
pub(in crate::editor) const MAX_STRIP: usize = 6;
/// The blank rows between a following transcript's last row and the float or pill over its
/// bottom, so the newest row stands clear of the float's edge (ADR 0308, as amended).
pub(in crate::editor) const ABOVE_END: usize = 1;

/// A host's columns for its docks, as `Editor::dock_columns` gives them: its window's, those a
/// float is laid out in up to, and those it leaves before it.
type DockColumns = (usize, usize, usize);

/// What the editor keeps of the docks between layouts.
#[derive(Debug, Default)]
pub(in crate::editor) struct Docks {
    /// Each docked window laid out last, with the window it is laid out in.
    carried: Vec<(WindowId, WindowId)>,
    /// The rows each docked window wanted at the last layout.
    wanted: Vec<(WindowId, usize)>,
    /// The docked windows the person hid (ADR 0308).
    hidden: Vec<WindowId>,
    /// The hosts whose composer sends nothing: the person is not come into it ([`Editor::set_composer_idle`]).
    pub(in crate::editor) idle: Vec<BufferId>,
    /// The hosts whose composer's draft takes something with it (ADR 0373).
    attached: Vec<BufferId>,
    /// The hosts whose session reads the file an `@PATH` in a message names (ADR 0373).
    mentions: Vec<BufferId>,
    /// The blank rows each window that carries a floating dock keeps under its transcript's last
    /// row while it follows the end, at the last layout: the float's height, or the pill's row.
    room: Vec<(WindowId, usize)>,
    /// The windows whose room changed at the last layout, whose end is put in place again.
    moved_room: Vec<WindowId>,
}

impl Docks {
    /// The blank rows window `id` keeps under its transcript's last row while it follows the end,
    /// as the last layout gave them.
    pub(in crate::editor) fn room_of(&self, id: WindowId) -> usize {
        (self.room.iter())
            .find_map(|&(of, rows)| (of == id).then_some(rows))
            .unwrap_or(0)
    }
}

impl Editor {
    /// Docks `buffer` under `host`'s window in `slot`, or, with `None`, takes the docked window
    /// there away (ADR 0170). A slot that shows another buffer shows `buffer` in the same window,
    /// which keeps its place. The frame is laid out again.
    ///
    /// Nothing changes for a host or a buffer that does not exist, a host docked under itself,
    /// or a buffer docked in another slot already.
    pub fn set_dock(&mut self, host: BufferId, slot: DockSlot, buffer: Option<BufferId>) {
        let docked_elsewhere = |editor: &Self, buffer: BufferId| {
            editor.windows[..editor.tiled_count()].iter().any(|window| {
                window.buffer() == buffer
                    && window.docked().is_some_and(|docked| docked != (host, slot))
            })
        };
        if self.buffer(host).is_none()
            || buffer.is_some_and(|buffer| {
                buffer == host || self.buffer(buffer).is_none() || docked_elsewhere(self, buffer)
            })
        {
            return;
        }
        let at = self.dock_index(host, slot);
        match (at, buffer) {
            (Some(at), Some(buffer)) if self.windows[at].buffer() != buffer => {
                self.window_shows(at, buffer);
            }
            (Some(_), Some(_)) | (None, None) => return,
            (None, Some(buffer)) => {
                let id = WindowId::new(self.next_window);
                self.next_window += 1;
                self.insert_outside_tree(Window::new_docked(id, buffer, host, slot));
            }
            (Some(at), None) => {
                let id = self.windows[at].id();
                if self.tiled_id() == id {
                    self.leave_side();
                }
                self.drop_window(id);
            }
        }
        self.lay_out(self.frame.size());
    }

    /// The window docked under `host` in `slot`, if there is one.
    pub fn dock_window(&self, host: BufferId, slot: DockSlot) -> Option<WindowId> {
        self.dock_index(host, slot).map(|at| self.windows[at].id())
    }

    /// Hides the window docked under `host` in `slot`, or shows it again (ADR 0308). A hidden
    /// one keeps its buffer, selections, scroll and text, and is laid out nowhere; one that was
    /// selected gives the selection to the tree's window. The frame is laid out again. Nothing
    /// happens where no window is docked there, or it is already so.
    pub fn set_dock_hidden(&mut self, host: BufferId, slot: DockSlot, hidden: bool) {
        let Some(id) = self.dock_window(host, slot) else {
            return;
        };
        let hidden_now = &mut self.sessions.docks.hidden;
        if hidden_now.contains(&id) == hidden {
            return;
        }
        if hidden {
            hidden_now.push(id);
            if self.tiled_id() == id {
                self.leave_side();
            }
        } else {
            hidden_now.retain(|other| *other != id);
        }
        self.lay_out_under_float(self.carrier(host).filter(|_| !hidden));
    }

    /// The window that carries `host`'s docks, if one shows it: where its composer's float or,
    /// hidden, its draft's pill goes (ADR 0308).
    pub fn dock_carrier(&self, host: BufferId) -> Option<WindowId> {
        self.carrier(host)
    }

    /// Whether the person hid the window docked under `host` in `slot` (ADR 0308).
    pub fn dock_hidden(&self, host: BufferId, slot: DockSlot) -> bool {
        (self.dock_window(host, slot)).is_some_and(|id| self.sessions.docks.hidden.contains(&id))
    }

    fn dock_index(&self, host: BufferId, slot: DockSlot) -> Option<usize> {
        self.windows[..self.tiled_count()]
            .iter()
            .position(|window| window.docked() == Some((host, slot)))
    }

    /// Whether `buffer` is shown in a docked window: its host's, never listed or raised as a
    /// buffer of its own (ADR 0170).
    pub(in crate::editor) fn docked_buffer(&self, buffer: BufferId) -> bool {
        self.windows[..self.tiled_count()]
            .iter()
            .any(|window| window.docked().is_some() && window.buffer() == buffer)
    }

    /// Whether `id` is a docked window.
    pub(in crate::editor) fn is_docked(&self, id: WindowId) -> bool {
        self.window_by_id(id)
            .is_some_and(|window| window.docked().is_some())
    }

    /// Whether the selected tiled window, or the one beneath the prompts, is a docked one.
    pub(in crate::editor) fn dock_selected(&self) -> bool {
        self.windows[self.tiled_index()].docked().is_some()
    }

    /// The window docked window `id` was laid out in last, if it was.
    pub(in crate::editor) fn dock_host(&self, id: WindowId) -> Option<WindowId> {
        (self.sessions.docks.carried.iter())
            .find_map(|&(docked, host)| (docked == id).then_some(host))
    }

    /// The first row of what lies over the bottom of `host`'s text, if a dock does: its composer's
    /// float (ADR 0308), or a request's line above that (ADR 0353).
    pub(in crate::editor) fn covered_from(&self, host: WindowId) -> Option<usize> {
        (self.sessions.docks.carried.iter())
            .filter(|&&(_, carrier)| carrier == host)
            .filter_map(|&(docked, _)| self.frame.floated(docked))
            .map(|cells| cells.row)
            .min()
    }

    /// Lays out every host's docks inside the window that carries them, once the tree's windows
    /// have their regions: each docked window gets regions of its own, and its host's text the
    /// rows left.
    pub(in crate::editor) fn lay_out_docks(&mut self) {
        self.sessions.docks.carried.clear();
        self.sessions.docks.wanted.clear();
        let before = std::mem::take(&mut self.sessions.docks.room);
        let count = self.tiled_count();
        // Those of windows that went are forgotten.
        let windows = &self.windows[..count];
        (self.sessions.docks.hidden).retain(|id| windows.iter().any(|window| window.id() == *id));
        let mut hosts: Vec<BufferId> = Vec::new();
        for window in &self.windows[..count] {
            if let Some((host, _)) = window.docked()
                && !hosts.contains(&host)
            {
                hosts.push(host);
            }
        }
        for host in hosts {
            let Some(carrier) = self.carrier(host) else {
                continue;
            };
            let Some(columns) = self.dock_columns(host, carrier) else {
                continue;
            };
            let hidden = &self.sessions.docks.hidden;
            let asks: Vec<DockAsk> = DockSlot::ALL
                .iter()
                .filter_map(|&slot| self.dock_index(host, slot).map(|at| (slot, at)))
                .filter(|&(_, at)| !hidden.contains(&self.windows[at].id()))
                .map(|(slot, at)| self.dock_ask(slot, at, columns))
                .collect();
            self.sessions
                .docks
                .wanted
                .extend(asks.iter().map(|ask| (ask.window, ask.rows)));
            let footer = (self.buffer(host)).is_some_and(|buffer| buffer.beside_footer().is_some());
            let attached = self.sessions.docks.attached.contains(&host);
            if self.frame.dock(carrier, &asks, (footer, attached)) {
                let carried = asks.iter().map(|ask| (ask.window, carrier));
                self.sessions.docks.carried.extend(carried);
            }
            let room = self.float_room(host, &asks);
            if room > 0 {
                self.sessions.docks.room.push((carrier, room));
            }
        }
        // Those whose room came, went or changed.
        let docks = &mut self.sessions.docks;
        docks.moved_room.clear();
        let had = |id: WindowId, room: &[(WindowId, usize)]| {
            room.iter()
                .find_map(|&(of, rows)| (of == id).then_some(rows))
        };
        for &(id, _) in before.iter().chain(&docks.room) {
            let changed = had(id, &before) != had(id, &docks.room);
            if changed && !docks.moved_room.contains(&id) {
                docks.moved_room.push(id);
            }
        }
    }

    /// Puts the end of each window whose room changed at the last layout in place, while it
    /// follows its transcript's end: its last row as far down as the float leaves, as the float
    /// grows, shrinks, comes or goes (ADR 0308). Returns whether a view moved.
    pub(in crate::editor) fn place_ends(&mut self) -> bool {
        let mut moved = false;
        for id in std::mem::take(&mut self.sessions.docks.moved_room) {
            let Some(index) = self.window_index(id) else {
                continue;
            };
            if !self.at_native_end(index) {
                continue;
            }
            let room = self.end_room(index);
            let (window, buffer) = self.window_mut(index);
            let display = buffer.drawn();
            // A view of rows of other heights follows by pixels, as it was.
            if window.rows(&display).has_tall_rows() {
                continue;
            }
            let shown = window.size().rows.saturating_sub(room).max(1);
            let row = window.row_count(&display).saturating_sub(shown);
            let left = window.scroll().left;
            moved |= window.set_view_top(crate::window::ViewTop { row, left }, &display);
        }
        moved
    }

    /// The blank rows the window that carries `host`'s docks, laid out from `asks`, keeps under
    /// its transcript's last row while it follows the end (ADR 0308): the float's height, or one
    /// for the pill of a composer hidden with a draft, by the person or by a short host, and
    /// [`ABOVE_END`] more between the last row and either, whose place a request's line above the
    /// float takes (ADR 0353), so that a line of one row moves nothing as it comes. One hidden by the
    /// person with no draft leaves a row for what its session does.
    fn float_room(&self, host: BufferId, asks: &[DockAsk]) -> usize {
        let cells = |of: fn(&DockAsk) -> bool| {
            let ask = asks.iter().find(|ask| of(ask))?;
            self.frame.floated(ask.window)
        };
        if let Some(float) = cells(|ask| ask.floats) {
            let line = cells(|ask| ask.above_float).map_or(0, |line| line.rows);
            return float.rows + line.max(ABOVE_END);
        }
        let composer = self.dock_index(host, DockSlot::Composer);
        let Some(window) = (composer.map(|at| &self.windows[at]))
            .filter(|window| self.shown(window).mode() == Mode::Composer)
        else {
            return 0;
        };
        match self.shown(window).text().is_empty() {
            false => 1 + ABOVE_END,
            true => usize::from(self.sessions.docks.hidden.contains(&window.id())),
        }
    }

    /// The blank rows the window at `index` keeps under its transcript's last row while it
    /// follows the end, as its docks float over it (ADR 0308): none while it does not follow.
    pub(in crate::editor) fn end_room(&self, index: usize) -> usize {
        match self.at_native_end(index) {
            true => self.sessions.docks.room_of(self.windows[index].id()),
            false => 0,
        }
    }

    /// The rows at the bottom of the text of the window at `index` that its composer's float
    /// covers, while one floats over it (ADR 0308, as amended), with those of a request's line
    /// above it (ADR 0353): none otherwise.
    pub(in crate::editor) fn float_rows(&self, index: usize) -> usize {
        let window = &self.windows[index];
        let host = window.buffer();
        if self.carrier(host) != Some(window.id()) {
            return 0;
        }
        let docked = |slot| {
            let at = self.dock_index(host, slot)?;
            self.frame.floated(self.windows[at].id())
        };
        let rows = |cells: Option<CellRect>| cells.map_or(0, |cells| cells.rows);
        rows(docked(DockSlot::Composer)) + rows(docked(DockSlot::Request))
    }

    /// How many of the rows of the text of tiled window `id` are under its transcript's last row as
    /// it follows the end with an empty composer: its float's and [`ABOVE_END`], whatever the draft
    /// is now, whether the person hid it and whichever window carries it. 0 where the buffer has no
    /// composer that floats, or the window is too short for one. A picture of a transcript is
    /// fitted above them (ADR 0200, "A picture above the composer, as amended"), so that its size
    /// stays as the person types.
    pub fn empty_composer_rows(&self, id: WindowId) -> usize {
        let Some((index, regions)) = self.window_index(id).zip(self.frame.regions(id)) else {
            return 0;
        };
        let host = self.windows[index].buffer();
        let composer = self.dock_index(host, DockSlot::Composer);
        if !composer.is_some_and(|at| self.shown(&self.windows[at]).mode() == Mode::Composer) {
            return 0;
        }
        let footer = (self.buffer(host)).is_some_and(|host| host.beside_footer().is_some());
        // With no float the footer has a row of its own under the text, which the text gave up.
        let apart = self.frame.footer(id).is_some() && self.float_rows(index) == 0;
        let text = regions.text.rows + usize::from(apart);
        match empty_float_rows(text, footer) {
            0 => 0,
            rows => rows + ABOVE_END - usize::from(apart),
        }
    }

    /// Runs `act` with the window at `index` as high as the rows above its composer's float,
    /// while one floats over it, so that what scrolls it and keeps its cursors in view counts
    /// only the rows the person sees (ADR 0308, as amended); then gives its height back.
    pub(in crate::editor) fn above_float<R>(
        &mut self,
        index: usize,
        act: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let covered = self.float_rows(index);
        if covered == 0 {
            return act(self);
        }
        let size = self.windows[index].size();
        let seen = ViewSize::new(size.rows.saturating_sub(covered).max(1), size.columns);
        self.windows[index].set_size(seen);
        let result = act(self);
        // A layout during `act` gave it a height of its own, which stays.
        if self
            .windows
            .get(index)
            .is_some_and(|window| window.size() == seen)
        {
            self.windows[index].set_size(size);
        }
        result
    }

    /// The rows of the selected window the person sees: its rows less those its composer's
    /// float, and a request's line above it, cover, as `move-to-window-line-top-bottom` counts them.
    pub fn rows_seen(&self) -> usize {
        let rows = self.windows[self.selected].size().rows;
        rows.saturating_sub(self.float_rows(self.selected))
            .max(1)
            .min(rows)
    }

    /// The window that carries `host`'s docks: the tree's window showing it that was selected
    /// last, else the first in the frame's order, if the frame has room for it.
    fn carrier(&self, host: BufferId) -> Option<WindowId> {
        let shows = |id: &WindowId| {
            self.splits.contains(*id)
                && self
                    .window_by_id(*id)
                    .is_some_and(|window| window.buffer() == host)
                && (self.frame.regions(*id)).is_some_and(crate::frame::WindowRegions::has_cells)
        };
        let order = self.frame.windows().iter().map(|(id, _)| id);
        self.recent
            .iter()
            .chain(order)
            .copied()
            .find(|id| shows(id))
    }

    /// The columns `host` has for its docks in `carrier`: its window's; those of them a float
    /// is laid out in up to, as many as its text takes (ADR 0327); and those it leaves before
    /// it, the margin that centres the text ("The text's place, as amended").
    fn dock_columns(&self, host: BufferId, carrier: WindowId) -> Option<DockColumns> {
        let regions = self.frame.regions(carrier)?;
        let (gutter, text) = (regions.gutter.columns, regions.text.columns);
        let within = (self.buffer(host)).map_or(text, |host| host.wrap_columns(text));
        let from = (self.window_by_id(carrier)).map_or(0, |window| self.text_margin(window));
        Some((gutter + text, gutter + within, from))
    }

    /// What the docked window at `at`, in `slot`, asks of a host `columns` wide, a float being laid
    /// out in `within` of them, past the first `from`.
    fn dock_ask(&self, slot: DockSlot, at: usize, (columns, within, from): DockColumns) -> DockAsk {
        let window = &self.windows[at];
        let buffer = self.shown(window);
        let (most, least, rank) = match slot {
            DockSlot::Composer => (MAX_COMPOSER, 1, 0),
            DockSlot::Request => (MAX_REQUEST, 0, 1),
            DockSlot::Strip => (MAX_STRIP, 0, 2),
        };
        let gutter = super::super::gutter::dock_gutter(slot);
        let floats = slot == DockSlot::Composer && buffer.mode() == Mode::Composer;
        // A float is a cell in from its anchor and from its own edge, on each side (ADR 0308).
        let columns = if floats {
            within.saturating_sub(from).saturating_sub(4)
        } else {
            columns
        };
        let width = columns.saturating_sub(gutter).max(1);
        let rows = match slot {
            // A row a line: its host breaks its rows at its width, and fills them (ADR 0180).
            DockSlot::Request => buffer.text().line_count().min(most),
            // As its window shows them: a person may truncate its lines (ADR 0165).
            DockSlot::Composer if !buffer.wraps() => buffer.text().line_count().min(most),
            _ => wrap_map::rows_at_most(&buffer.drawn(), width, most),
        };
        let rows = rows.max(least);
        // Its keys are all shown, or no dock is (ADR 0182).
        let least = match buffer.mode() {
            Mode::Request => rows,
            _ => least,
        };
        DockAsk {
            window: window.id(),
            rows,
            least,
            rank,
            gutter,
            within,
            from,
            floats,
            above_float: buffer.mode() == Mode::Request,
        }
    }

    /// What `host`'s modeline says in place of its mode's note in the window that shows its footer
    /// (ADR 0170): the host draws a footer, in the row [`FrameLayout::footer`] gives, under what is
    /// docked under `host`. With `None` it has no footer. The frame is laid out again as a footer
    /// comes or goes.
    ///
    /// [`FrameLayout::footer`]: crate::frame::FrameLayout::footer
    pub fn set_footer(&mut self, host: BufferId, note: Option<String>) {
        let has = note.is_some();
        let Some(buffer) = self.buffer_mut(host) else {
            return;
        };
        let had = buffer.beside_footer().is_some();
        buffer.set_beside_footer(note);
        if had != has {
            self.lay_out(self.frame.size());
        }
    }

    /// Lays the frame out again once a docked window's text changed what it asks: the composer
    /// grows and shrinks with its text.
    pub(in crate::editor) fn dock_edited(&mut self, buffer: BufferId) {
        let count = self.tiled_count();
        let Some(changed) = self.windows[..count]
            .iter()
            .position(|window| window.docked().is_some() && window.buffer() == buffer)
        else {
            return;
        };
        let id = self.windows[changed].id();
        // A hidden composer's draft comes or goes, and its pill with it (ADR 0308).
        if self.sessions.docks.hidden.contains(&id) {
            if let Some((host, _)) = self.windows[changed].docked()
                && let Some(carrier) = self.carrier(host)
            {
                let room = (self.sessions.docks.room.iter())
                    .find_map(|&(of, rows)| (of == carrier).then_some(rows));
                if room.unwrap_or(0) != self.float_room(host, &[]) {
                    self.lay_out(self.frame.size());
                }
            }
            return;
        }
        let Some(&(_, wanted)) =
            (self.sessions.docks.wanted.iter()).find(|(docked, _)| *docked == id)
        else {
            return;
        };
        let (Some((host, slot)), Some(carrier)) =
            (self.windows[changed].docked(), self.dock_host(id))
        else {
            return;
        };
        let columns = self.dock_columns(host, carrier).unwrap_or_default();
        if self.dock_ask(slot, changed, columns).rows != wanted {
            self.lay_out(self.frame.size());
        }
    }

    /// Whether window `id`, just selected, shows a host whose docks are laid out in another
    /// window: they come to it.
    pub(in crate::editor) fn docks_elsewhere(&self, id: WindowId) -> bool {
        let Some(shown) = self.window_by_id(id).map(Window::buffer) else {
            return false;
        };
        self.windows[..self.tiled_count()].iter().any(|window| {
            window.docked().is_some_and(|(host, _)| host == shown)
                && self
                    .dock_host(window.id())
                    .is_some_and(|carrier| carrier != id)
        })
    }

    /// A window went from showing `before` to `after`: the frame is laid out again if either
    /// hosts docks, which go to the window that carries them now.
    pub(in crate::editor) fn docks_follow(&mut self, before: BufferId, after: BufferId) {
        let hosts = self.windows[..self.tiled_count()].iter().any(|window| {
            window
                .docked()
                .is_some_and(|(host, _)| host == before || host == after)
        });
        if hosts && before != after {
            self.lay_out(self.frame.size());
        }
    }

    /// The buffer `id` goes: a host's docks go with it, and a docked window showing it too. The frame
    /// is laid out again without them, so that nothing draws a window that is gone.
    pub(in crate::editor) fn forget_docks_of(&mut self, id: BufferId) {
        let gone: Vec<WindowId> = self.windows[..self.tiled_count()]
            .iter()
            .filter(|window| {
                window
                    .docked()
                    .is_some_and(|(host, _)| host == id || window.buffer() == id)
            })
            .map(Window::id)
            .collect();
        if gone.is_empty() {
            return;
        }
        for docked in gone {
            if self.tiled_id() == docked {
                self.leave_side();
            }
            self.drop_window(docked);
        }
        self.lay_out(self.frame.size());
    }

    /// Whether `window` hides its docks, having too few rows for them, for its modeline.
    pub(crate) fn docks_hidden(&self, window: WindowId) -> bool {
        self.frame.docks_hidden().contains(&window)
    }
}

#[cfg(test)]
mod tests;
