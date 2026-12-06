//! A recent file's first lines behind `C-x b`'s float, asked for with `C-M-n` or `C-M-p` on its
//! row, as consult previews its file sources on those keys (ADR 0232, PR B). The host reads
//! them as it reads a project search's row (`file_preview.rs`); no buffer is made, so nothing
//! opens, starts or is seen until `RET`.
//!
//! Must not depend on: the host's window, threads or I/O.
//!
//! - The lines start at the file's first, where `RET` opens it, unwrapped and from the first
//!   column, with no gutter and uncoloured, as nothing parses them.
//! - They stay behind as the selection moves over other rows that show no buffer, as the last
//!   buffer does; a buffer's row puts that buffer in their place, and the prompt's end drops
//!   them.
//! - A file whose name may hold secrets is never asked for; one the host finds may hold them
//!   says so beside the answer, and one it cannot read says `not read`.

use std::path::{Path, PathBuf};

use super::{StandIn, regions_with};
use crate::buffer::Verdict;
use crate::display_map::DisplaySnapshot;
use crate::editor::Editor;
use crate::editor::file_preview::{Excerpt, FilePreviewRead, PreviewAt, Wanted};
use crate::frame::WindowRegions;
use crate::minibuffer::PromptId;
use crate::window::{Screen, Window, WindowId};

/// What is said beside the answer of a recent file whose name, or what the host found, may
/// hold secrets.
const WITHHELD: &str = "may hold secrets";

/// What is said beside the answer of a recent file the host could not read: gone, not a
/// regular file, reached through a link, or in a directory that is or holds the home directory.
const NOT_READ: &str = "not read";

/// What the modeline says in place of a position while a recent file's lines show.
pub(in crate::editor) const NOT_OPEN: &str = "not open";

/// A recent file asked for with `C-M-n` or `C-M-p`.
pub(in crate::editor) struct Keyed {
    /// The `C-x b` it was asked in.
    prompt: PromptId,
    /// Its path, absolute.
    path: PathBuf,
    /// Which press it was, so that each press reads it afresh.
    press: usize,
}

impl Editor {
    /// Draws the selected row's recent file behind `C-x b`'s float, once the host has read
    /// it, as `C-M-n` and `C-M-p` do (ADR 0232, PR B). A buffer's row, or any other prompt,
    /// already shows what it shows.
    ///
    /// # Errors
    ///
    /// What is said of a file whose name may hold secrets, which is never read.
    pub fn preview_selected_file(&mut self) -> Result<(), &'static str> {
        let Some(prompt) = self.prompt().filter(|_| self.previews_behind()) else {
            return Ok(());
        };
        let id = prompt.id();
        let Some(row) = prompt
            .candidates()
            .and_then(|list| list.selected_candidate())
        else {
            return Ok(());
        };
        if self.buffer_named(row.text()).is_some() {
            return Ok(());
        }
        let Some(path) = self.recent_file_named(row.text()).map(Path::to_path_buf) else {
            return Ok(());
        };
        if crate::secret::judge_name(&path) != Verdict::Ordinary {
            return Err(WITHHELD);
        }
        let press = (self.behind.keyed.as_ref()).map_or(0, |keyed| keyed.press.wrapping_add(1));
        self.behind.keyed = Some(Keyed {
            prompt: id,
            path,
            press,
        });
        Ok(())
    }

    /// Whether the innermost prompt is the `C-x b` a recent file was asked for in.
    pub(in crate::editor) fn recent_keyed(&self) -> bool {
        let innermost = self.prompt().map(crate::minibuffer::Prompt::id);
        self.previews_behind()
            && (self.behind.keyed.as_ref()).is_some_and(|keyed| Some(keyed.prompt) == innermost)
    }

    /// The recent file asked for, as the host reads it: from its directory, at its start.
    pub(in crate::editor) fn recent_wanted(&self) -> Option<Wanted<'_>> {
        let keyed = self.behind.keyed.as_ref().filter(|_| self.recent_keyed())?;
        Some(Wanted {
            key: (keyed.prompt.0, keyed.press),
            root: keyed.path.parent()?,
            path: Path::new(keyed.path.file_name()?),
            at: PreviewAt::Offset {
                offset: 0,
                line: 1,
                column: 0,
            },
            secret: false,
        })
    }

    /// Takes in what the host read of the recent file asked for: its lines show behind, or
    /// what kept them from showing is said beside the answer.
    pub(in crate::editor) fn recent_read(&mut self) {
        let Some(key) = self.recent_wanted().map(|wanted| wanted.key) else {
            return;
        };
        match self.behind.file.read_of(key) {
            Some((FilePreviewRead::Text(_), _)) => self.fit_behind(),
            // Beside the answer, as a command's message there, though it comes after the command.
            Some((FilePreviewRead::Withheld, _)) => self.say_in_prompt(WITHHELD.into(), false),
            Some((FilePreviewRead::Unreadable, _)) => self.say_in_prompt(NOT_READ.into(), false),
            None => {}
        }
    }

    /// Forgets the recent file asked for, and stops its read.
    pub(super) fn forget_recent(&mut self) {
        if self.behind.keyed.take().is_some() {
            self.behind.file.reset();
        }
        if (self.behind.stand_in.as_ref()).is_some_and(|stand_in| stand_in.excerpt) {
            self.behind.stand_in = None;
        }
    }

    /// Puts the recent file's lines behind the window at `index` once they came, and gives
    /// whether they stand there.
    pub(super) fn fit_recent(&mut self, prompt: PromptId, index: usize) -> bool {
        if !self.recent_keyed() {
            return false;
        }
        if self.excerpt_stand_in().is_none()
            && let Some(made) = self.make_excerpt_stand_in(prompt, index)
        {
            self.behind.stand_in = Some(made);
        }
        self.excerpt_stand_in().is_some()
    }

    /// The stand-in that shows the recent file's lines, and them, while they are what was read
    /// last for it and it still stands.
    pub(super) fn excerpt_stand_in(&self) -> Option<(&StandIn, &Excerpt)> {
        let stand_in = self.standing().filter(|stand_in| stand_in.excerpt)?;
        let key = self.recent_wanted()?.key;
        match self.behind.file.read_of(key)? {
            (FilePreviewRead::Text(excerpt), revision) if revision == stand_in.revision => {
                Some((stand_in, excerpt))
            }
            _ => None,
        }
    }

    /// A stand-in for the window at `index` that shows the lines read of the recent file from
    /// their start, in the window's whole area, with no gutter.
    fn make_excerpt_stand_in(&self, prompt: PromptId, index: usize) -> Option<StandIn> {
        let key = self.recent_wanted()?.key;
        let (FilePreviewRead::Text(excerpt), revision) = self.behind.file.read_of(key)? else {
            return None;
        };
        let real = &self.windows[index];
        let under = *self.regions(real.id())?;
        let regions = regions_with(under, 0);
        let mut window = Window::new(real.id(), self.prompt()?.buffer());
        window.set_size(regions.text.view_size());
        let display = excerpt.display();
        window.realize(&display, 0, 0);
        crate::editor::view::follow_in(&mut window, &display, None);
        Some(StandIn {
            prompt,
            window,
            revision,
            regions,
            under,
            excerpt: true,
            at: None,
        })
    }

    /// While the tiled window `id` draws a recent file's lines behind `C-x b`'s float
    /// (ADR 0232, PR B): their display model, the revision they are shaped at and the regions
    /// they are drawn in, with no gutter. Only drawing reads this.
    pub fn drawn_excerpt(&self, id: WindowId) -> Option<(DisplaySnapshot, u64, WindowRegions)> {
        let (stand_in, excerpt) = self.excerpt_stand_in()?;
        (stand_in.window.id() == id)
            .then(|| (excerpt.display(), stand_in.revision, stand_in.regions))
    }

    /// Lays out into `out` the rows of the recent file's lines the tiled window `id` draws, and
    /// gives whether it draws them.
    pub(in crate::editor) fn excerpt_screen(&self, id: WindowId, out: &mut Screen) -> bool {
        let Some((stand_in, excerpt)) = self.excerpt_stand_in() else {
            return false;
        };
        if stand_in.window.id() != id {
            return false;
        }
        stand_in.window.screen_into(&excerpt.display(), None, out);
        true
    }

    /// The name of the recent file whose lines the tiled window `id` draws, for its modeline.
    pub(in crate::editor) fn excerpt_name(&self, id: WindowId) -> Option<&str> {
        let (stand_in, _) = self.excerpt_stand_in()?;
        let keyed = self.behind.keyed.as_ref()?;
        let name = keyed.path.file_name()?.to_str()?;
        (stand_in.window.id() == id).then_some(name)
    }
}
