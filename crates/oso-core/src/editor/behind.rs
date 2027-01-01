//! `C-x b`'s preview in the window behind its float, as consult-buffer's (ADR 0232): a stand-in
//! for the tiled window `C-x b` shows a buffer in, which shows the selected buffer where that
//! window would be in it after `RET`. Only drawing reads it, through
//! [`Editor::drawn_window`]: the window itself, its places, the order of the buffers, the
//! recent files and all an agent reads stay as they are until `RET`, so `C-g` has nothing
//! to put back. A recent file asked for with `C-M-n` or `C-M-p` draws its first lines there,
//! as the host read them, in place of a buffer (`recent.rs`, PR B). `C-.`, `M-g i` and
//! `M-s l` show the window's buffer at the selected row's place there (`place.rs`, ADR 0233),
//! and a project's search, a server's places and `C-x C-r` show the row asked for with `C-M-n`
//! or `C-M-p` (`keyed.rs`, ADR 0233, PR E). `M-y` draws the window's buffer with the selected
//! entry put where `RET` would put it (`insertion.rs`, ADR 0233, PR F).
//!
//! Must not depend on: the host's window, threads or I/O.

use super::Editor;
use super::file_preview::FilePreview;
use super::follow::clip_selections;
use crate::buffer::{Buffer, BufferId};
use crate::display_map::DisplaySnapshot;
use crate::display_map::wrap_map::WrapMap;
use crate::frame::{self, CellRect, FrameLayout, FrameSize, WindowRegions};
use crate::minibuffer::PromptId;
use crate::selection::MarkActive;
use crate::window::{Place, Window, WindowId};

/// `C-x b`'s prompt, which previews behind its float, and its stand-in while it draws one.
#[derive(Default)]
pub(super) struct Behind {
    /// The last prompt opened to preview behind its float; it does while it is the innermost.
    pub(super) prompt: Option<PromptId>,
    stand_in: Option<StandIn>,
    /// The last prompt opened as `consult-goto-line`'s, which reads a line (ADR 0233).
    line: Option<PromptId>,
    /// The last prompt opened to preview behind only on `C-M-n` and `C-M-p` (ADR 0233, PR E).
    pub(super) on_key: Option<PromptId>,
    /// What `C-M-n` or `C-M-p` asked for, and what the host read of it.
    keyed: Option<keyed::Keyed>,
    pub(super) file: FilePreview,
    /// How many times `M-y`'s entry was put in, which its rows are shaped at.
    insertions: u64,
}

/// The window `C-x b` previews in, as it would be showing the selected buffer.
struct StandIn {
    /// The `C-x b` it previews for.
    prompt: PromptId,
    /// Named as the window it stands for, showing the selected buffer.
    window: Window,
    /// The buffer's revision it was laid out at.
    revision: u64,
    /// Its own: the window's area, with the gutter the selected buffer takes.
    regions: WindowRegions,
    /// The window's own, as they were when it was laid out.
    under: WindowRegions,
    /// It shows a recent file's lines the host read, not a buffer: its window names the
    /// prompt's buffer, which it never draws.
    excerpt: bool,
    /// The place a list's selected row names, which it shows its buffer at (ADR 0233).
    at: Option<usize>,
    /// `M-y`'s entry put in its buffer's text, which it draws in place of that text (PR F).
    insertion: Option<Box<insertion::Spliced>>,
}

impl Editor {
    /// The tiled window `C-x b` previews in and the buffer it draws there in place of its own,
    /// while it does (ADR 0232): never a buffer that may hold secrets, or one not judged yet.
    pub fn preview_behind(&self) -> Option<(WindowId, BufferId)> {
        self.stand_in()
            .map(|(window, _, _)| (window.id(), window.buffer()))
    }

    /// The tiled window that draws, behind `C-x b`'s float, a buffer or a recent file's lines
    /// in place of its own (ADR 0232).
    pub fn window_behind(&self) -> Option<WindowId> {
        let buffer = self.stand_in().map(|(window, _, _)| window.id());
        let excerpt = || {
            self.excerpt_stand_in()
                .map(|(stand_in, _)| stand_in.window.id())
        };
        let insertion = || {
            self.insertion_stand_in()
                .map(|(stand_in, _)| stand_in.window.id())
        };
        buffer.or_else(excerpt).or_else(insertion)
    }

    /// What the tiled window `id` draws: the window, the buffer it shows and its regions, or,
    /// while `C-x b` previews behind it, a stand-in that shows the selected buffer where the
    /// window would be in it, with that buffer's gutter in the same area (ADR 0232). Only
    /// drawing reads this; all else reads the window as it is.
    pub fn drawn_window(&self, id: WindowId) -> Option<(&Window, &Buffer, WindowRegions)> {
        match self.stand_in() {
            Some(found) if found.0.id() == id => Some(found),
            _ => self.window_in_tree(id),
        }
    }

    /// The stand-in, while it still stands for the window beneath the innermost prompt, a
    /// `C-x b`, and its buffer has not changed nor been found to hold secrets since: checked
    /// at each frame.
    fn stand_in(&self) -> Option<(&Window, &Buffer, WindowRegions)> {
        let stand_in = (self.standing())
            .filter(|stand_in| !stand_in.excerpt && stand_in.insertion.is_none())?;
        let buffer = self
            .buffer(stand_in.window.buffer())
            .filter(|buffer| !buffer.verdict().is_withheld())?;
        (buffer.revision() == stand_in.revision).then_some((
            &stand_in.window,
            buffer,
            stand_in.regions,
        ))
    }

    /// The stand-in, while it still stands for the window beneath the innermost prompt, a
    /// `C-x b`, laid out where it is.
    fn standing(&self) -> Option<&StandIn> {
        let stand_in = self.behind.stand_in.as_ref()?;
        if !self.previews_behind() || self.prompt()?.id() != stand_in.prompt {
            return None;
        }
        let id = stand_in.window.id();
        let laid_out = self.regions(id) == Some(&stand_in.under);
        let plain = !stand_in.excerpt && stand_in.at.is_none() && stand_in.insertion.is_none();
        let index = if plain {
            self.behind_index(stand_in.window.buffer())
        } else {
            self.tree_index()
        };
        (self.windows[index].id() == id && laid_out).then_some(stand_in)
    }

    /// The position of the window that would show `buffer` after `RET`, as [`Editor::show`]
    /// picks it: the browser area's selected one for a page (ADR 0234), else the tree's.
    pub(super) fn behind_index(&self, buffer: BufferId) -> usize {
        if self.area_selected() && self.buffer(buffer).is_some_and(Buffer::is_page) {
            self.tiled_index()
        } else {
            self.tree_index()
        }
    }

    /// Whether the innermost prompt previews behind its float, as `C-x b`'s does.
    pub(super) fn previews_behind(&self) -> bool {
        let innermost = self.prompt().map(crate::minibuffer::Prompt::id);
        innermost.is_some() && innermost == self.behind.prompt
    }

    /// The innermost prompt, if it is a `C-x b`, and the buffer its selected row names unless
    /// that may hold secrets, is not judged yet, or is no buffer, as a recent file's row.
    fn behind_wanted(&self) -> Option<(PromptId, Option<BufferId>)> {
        if !self.previews_behind() {
            return None;
        }
        let prompt = self.prompt()?;
        let candidates = prompt.candidates()?;
        // A list that previews only on `C-M-n` and `C-M-p` shows nothing as it moves.
        let wanted = (candidates.selected_candidate())
            .filter(|_| self.behind.on_key != Some(prompt.id()))
            .and_then(|row| self.buffer_named(row.text()))
            .filter(|id| self.safe_behind(*id));
        Some((prompt.id(), wanted))
    }

    /// Whether `id` may show behind the float: a buffer that may hold secrets never does, nor
    /// one not judged yet (ADR 0232).
    fn safe_behind(&self, id: BufferId) -> bool {
        self.buffer(id)
            .is_some_and(|buffer| !buffer.verdict().is_withheld())
    }

    /// Brings the stand-in in step with `C-x b`'s selected row, after each command and each
    /// change of a buffer: the selected buffer, or on a row that shows nothing, the last one
    /// still safe, or none for the window's own.
    pub(super) fn fit_behind(&mut self) {
        // `C-.`, `M-g i` and `M-s l` show a place of the window's buffer (ADR 0233).
        if self.fit_place() {
            return;
        }
        // `M-y` shows the window's buffer with its entry put in (PR F).
        if self.fit_insertion() {
            return;
        }
        let Some((prompt, wanted)) = self.behind_wanted() else {
            self.behind.stand_in = None;
            self.forget_keyed();
            return;
        };
        let index = self.tree_index();
        // A buffer's row puts the buffer in place of a recent file's lines; any other row keeps
        // them, as it keeps the last buffer.
        if wanted.is_some() {
            self.forget_keyed();
        } else if self.fit_keyed(prompt, index) {
            return;
        }
        let kept = (self.behind.stand_in.as_ref())
            .filter(|stand_in| stand_in.prompt == prompt && !stand_in.excerpt)
            .filter(|stand_in| stand_in.at.is_none())
            .map(|stand_in| stand_in.window.buffer());
        let target = (wanted.or(kept)).filter(|id| self.safe_behind(*id));
        let Some((target, index)) = target
            .map(|id| (id, self.behind_index(id)))
            .filter(|(id, index)| *id != self.windows[*index].buffer())
        else {
            self.behind.stand_in = None;
            return;
        };
        if self
            .stand_in()
            .is_some_and(|(window, _, _)| window.buffer() == target)
        {
            return;
        }
        self.behind.stand_in = self.make_stand_in(prompt, index, target);
    }

    /// Lays the stand-in out again once its buffer changed, as a window that shows it follows
    /// the change.
    pub(super) fn behind_changed(&mut self, id: BufferId) {
        let stand_in = self.behind.stand_in.as_ref();
        if stand_in.is_some_and(|stand_in| stand_in.window.buffer() == id && !stand_in.excerpt) {
            self.behind.stand_in = None;
            self.fit_behind();
        }
    }

    /// A stand-in for the window at `index` showing `buffer`, laid out as
    /// [`Editor::window_shows`] would show it there: at the window's place in it, or another
    /// window's, or a transcript's end, or its start, with its wrap and view following.
    fn make_stand_in(
        &mut self,
        prompt: PromptId,
        index: usize,
        buffer: BufferId,
    ) -> Option<StandIn> {
        let real = &self.windows[index];
        let under = *self.regions(real.id())?;
        let place = self.place_for(index, buffer);
        let mut window = Window::new(real.id(), buffer);
        let regions = self.regions_for(&window, under);
        window.set_size(regions.text.view_size());
        let shown = self.buffer(buffer)?;
        let display = shown.drawn();
        let revision = shown.revision();
        wrap_as(&mut window, shown, &self.frame);
        if let Some(Place {
            mut selections,
            scroll,
            tail: _,
        }) = place
        {
            selections.set_mark_active(MarkActive::Inactive);
            clip_selections(&mut selections, &display, &[], false, None);
            window.restore_positions(selections, scroll, &display);
        }
        let cursor = window.selections.primary().cursor;
        window.realize(&display, cursor, 0);
        super::view::follow_in(&mut window, (&display, self.row_heights()), None);
        while window.realize_view(&display) {
            super::view::follow_in(&mut window, (&display, self.row_heights()), None);
        }
        Some(StandIn {
            prompt,
            window,
            revision,
            regions,
            under,
            excerpt: false,
            at: None,
            insertion: None,
        })
    }

    /// Where the window at `index` would be in `buffer` were it to show it: its own place
    /// there, as it left it, or what [`Editor::place_arriving`] gives.
    fn place_for(&self, index: usize, buffer: BufferId) -> Option<Place> {
        let own = self.windows[index]
            .places()
            .find(|(id, _)| *id == buffer)
            .map(|(_, place)| self.native_place(buffer, place.clone()));
        own.or_else(|| self.place_arriving(index, buffer))
    }

    /// `under`'s area, with the gutter `window` takes there at its left, as the layout gives
    /// a window its own (ADR 0097, ADR 0112).
    fn regions_for(&self, window: &Window, under: WindowRegions) -> WindowRegions {
        // A stand-in's text has no names of a table over it (ADR 0384).
        let under = under.with_names(false);
        let area = under.area();
        let room = FrameSize {
            rows: self.frame.size().rows,
            columns: area.columns,
        };
        let gutter = frame::fitting_gutter(room, self.gutter_columns(window));
        regions_with(under, gutter)
    }
}

/// Wraps `window`'s rows of `shown` as a window that shows it would, at its width: also a
/// peek's (ADR 0263).
pub(super) fn wrap_as(window: &mut Window, shown: &Buffer, frame: &FrameLayout) {
    wrap_as_display(window, (shown, &shown.drawn()), frame);
}

/// Wraps `window`'s rows of `display`, `shown`'s text or one made from it, as a window that
/// shows `shown` would, at its width, in `frame`'s cells.
fn wrap_as_display(
    window: &mut Window,
    (shown, display): (&Buffer, &DisplaySnapshot),
    frame: &FrameLayout,
) {
    let columns = window.size().columns;
    if shown.wraps() && columns > 0 {
        let columns = frame.row_heights().columns(shown.wrap_columns(columns));
        let mut wrap = WrapMap::provisional(display, columns, shown.wrap_rule());
        wrap.refill();
        window.set_wrap(Some(wrap), display, display.revision());
    }
}

/// `under`'s area, with `gutter` columns of it a gutter at its left.
fn regions_with(under: WindowRegions, gutter: usize) -> WindowRegions {
    let area = under.area();
    WindowRegions {
        gutter: CellRect {
            columns: gutter,
            ..area
        },
        text: CellRect {
            column: area.column + gutter,
            columns: area.columns - gutter,
            ..area
        },
        ..under
    }
}

mod insertion;
mod keyed;
mod place;
mod recent;

pub(super) use keyed::Target;
pub(super) use recent::NOT_OPEN;
use recent::{NOT_READ, WITHHELD};
#[cfg(test)]
mod tests;
