//! A file's lines the host read behind a float, asked for with `C-M-n` or `C-M-p` (`keyed.rs`):
//! a recent file's first lines in `C-x b` or `C-x C-r` (ADR 0232, PR B), or the lines around a
//! row's place in a project's search or a list of a server's places (ADR 0233, PR E). The host
//! reads them as it reads a project search's row (`file_preview.rs`); no buffer is made, so
//! nothing opens, starts or is seen until `RET`.
//!
//! Must not depend on: the host's window, threads or I/O.
//!
//! - A recent file's lines start at its first, where `RET` opens it; a row's place shows with
//!   its line halfway down, a hollow cursor there and its line marked, as an open buffer's would.
//! - They are unwrapped, with no gutter and uncoloured, as nothing parses them.
//! - A file whose name may hold secrets is never asked for; one the host finds may hold them
//!   says so beside the answer, and one it cannot read says `not read`.

use super::{StandIn, regions_with};
use crate::display_map::DisplaySnapshot;
use crate::editor::Editor;
use crate::editor::file_preview::{Excerpt, FilePreviewRead};
use crate::frame::WindowRegions;
use crate::minibuffer::PromptId;
use crate::selection::SelectionSet;
use crate::window::{self, Recenter, Screen, Scroll, Window, WindowId};

/// What is said beside the answer of a row whose file's name, or what the host found, may hold
/// secrets.
pub(super) const WITHHELD: &str = "may hold secrets";

/// What is said beside the answer of a row whose file the host could not read: gone, not a
/// regular file, reached through a link, or in a directory that is or holds the home directory.
pub(super) const NOT_READ: &str = "not read";

/// What the modeline says in place of a position while a file's lines show.
pub(in crate::editor) const NOT_OPEN: &str = "not open";

impl Editor {
    /// Puts the lines read for the last press behind the window at `index` once they came.
    pub(super) fn fit_excerpt(&mut self, prompt: PromptId, index: usize) {
        if self.excerpt_stand_in().is_none()
            && let Some(made) = self.make_excerpt_stand_in(prompt, index)
        {
            self.behind.stand_in = Some(made);
        }
    }

    /// The stand-in that shows the lines read for the last press, and them, while they are what
    /// was read last for it and it still stands.
    pub(super) fn excerpt_stand_in(&self) -> Option<(&StandIn, &Excerpt)> {
        let stand_in = self.standing().filter(|stand_in| stand_in.excerpt)?;
        let key = self.keyed_wanted()?.key;
        match self.behind.file.read_of(key)? {
            (FilePreviewRead::Text(excerpt), revision) if revision == stand_in.revision => {
                Some((stand_in, excerpt))
            }
            _ => None,
        }
    }

    /// A stand-in for the window at `index` that shows the lines read for the last press in the
    /// window's whole area, with no gutter: from their start while their place is in view, else
    /// with its line halfway down.
    fn make_excerpt_stand_in(&self, prompt: PromptId, index: usize) -> Option<StandIn> {
        let key = self.keyed_wanted()?.key;
        let (FilePreviewRead::Text(excerpt), revision) = self.behind.file.read_of(key)? else {
            return None;
        };
        let real = &self.windows[index];
        let under = *self.regions(real.id())?;
        let regions = regions_with(under, 0);
        let mut window = Window::new(real.id(), self.prompt()?.buffer());
        window.set_size(regions.text.view_size());
        let display = excerpt.display();
        let at = excerpt.cursor();
        let start = Scroll { start: 0, left: 0 };
        window.restore_positions(SelectionSet::new(at), start, &display);
        let rows = window.size().rows;
        window.realize(&display, at, rows);
        window.realize_view(&display);
        let (row, top) = (window.cursor_row(&display), window.top_row(&display));
        if row >= top.saturating_add(rows) {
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
            revision,
            regions,
            under,
            excerpt: true,
            at: None,
            insertion: None,
        })
    }

    /// While the tiled window `id` draws a file's lines behind the float, asked for with
    /// `C-M-n` or `C-M-p` (ADR 0232, PR B; ADR 0233, PR E): their display model, the revision
    /// they are shaped at, the regions they are drawn in, with no gutter, and where the hollow
    /// cursor is in them. Only drawing reads this.
    pub fn drawn_excerpt(
        &self,
        id: WindowId,
    ) -> Option<(DisplaySnapshot, u64, WindowRegions, usize)> {
        let (stand_in, excerpt) = self.excerpt_stand_in()?;
        let cursor = stand_in.window.selections.primary().cursor;
        (stand_in.window.id() == id).then(|| {
            (
                excerpt.display(),
                stand_in.revision,
                stand_in.regions,
                cursor,
            )
        })
    }

    /// Lays out into `out` the rows of the file's lines the tiled window `id` draws, and gives
    /// whether it draws them.
    pub(in crate::editor) fn excerpt_screen(&self, id: WindowId, out: &mut Screen) -> bool {
        let Some((stand_in, excerpt)) = self.excerpt_stand_in() else {
            return false;
        };
        if stand_in.window.id() != id {
            return false;
        }
        stand_in
            .window
            .screen_into((&excerpt.display(), None), self.row_heights(), out);
        true
    }

    /// The name of the file whose lines the tiled window `id` draws, for its modeline.
    pub(in crate::editor) fn excerpt_name(&self, id: WindowId) -> Option<&str> {
        let (stand_in, _) = self.excerpt_stand_in()?;
        (stand_in.window.id() == id)
            .then(|| self.keyed_name())
            .flatten()
    }
}
