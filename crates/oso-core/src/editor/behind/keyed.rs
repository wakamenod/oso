//! What `C-M-n` and `C-M-p` draw behind a float: a recent file's first lines in `C-x b`
//! (ADR 0232, PR B), and the selected row's place in a list that previews only on those keys,
//! as consult's `preview-key` does: a project's search, the lists of a server's places and
//! `C-x C-r` (ADR 0233, PR E).
//!
//! Must not depend on: the host's window, threads or I/O.
//!
//! - What a press asks for is taken from the row selected then, and stays behind as the
//!   selection moves and the answer is edited, until the next press or the prompt's end.
//! - An open buffer of the row's file is drawn from memory, at the place, unsaved edits and all;
//!   any other file is read by the host around the place, or from its start for a recent file,
//!   and once read, an open buffer of the very same file is drawn in its place.
//! - `C-x C-r`'s file a buffer holds is that buffer where the window would be in it, as
//!   `C-x b`'s row shows it.
//! - A search's matches are those of its query as it was at the press.
//! - A file whose name may hold secrets is never read, and a buffer that may hold them, or one
//!   not judged yet, is never drawn: either says so beside the answer.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{NOT_READ, WITHHELD};
use crate::buffer::{BufferId, Verdict};
use crate::editor::Editor;
use crate::editor::file_preview::{FilePreviewRead, PreviewAt, Wanted};
use crate::editor::visits::{column_offset, file_identity};
use crate::minibuffer::PromptId;
use crate::project::LineQuery;
use crate::selection::{OffsetEdit, follow_offset};
use crate::sum_tree::Bias;

/// What a press of `C-M-n` or `C-M-p` asked for.
pub(in crate::editor) struct Keyed {
    /// The prompt it was asked in.
    prompt: PromptId,
    /// What it draws.
    target: Target,
    /// Which press it was, so that each press reads afresh.
    press: usize,
}

/// What a press draws behind the float.
pub(in crate::editor) enum Target {
    /// A file no buffer holds, read from its start: a recent file's row.
    Start(PathBuf),
    /// A file no buffer held at the press, read around a row's place: `path` from `root`, and
    /// the query whose matches show, a search's.
    Around {
        root: PathBuf,
        path: PathBuf,
        at: PreviewAt,
        query: Option<Arc<LineQuery>>,
    },
    /// An open buffer at a row's place as it was at `revision`, followed through its edits
    /// since, and the query whose matches show, a search's.
    Open {
        buffer: BufferId,
        at: usize,
        revision: u64,
        query: Option<Arc<LineQuery>>,
    },
    /// An open buffer, where the window would be in it: `C-x C-r`'s row of a file it holds.
    Buffer(BufferId),
}

impl Editor {
    /// Draws the selected row behind the float, as `C-M-n` and `C-M-p` do: in `C-x b`, a recent
    /// file's first lines once the host has read them (ADR 0232, PR B); in a project's search,
    /// a list of a server's places or `C-x C-r`, the row's place or file (ADR 0233, PR E). Any
    /// other prompt already shows what it shows.
    ///
    /// # Errors
    ///
    /// What is said of a row whose file may hold secrets, which is never read nor drawn.
    pub fn preview_selected_file(&mut self) -> Result<(), &'static str> {
        let Some(prompt) = self.prompt().filter(|_| self.previews_behind()) else {
            return Ok(());
        };
        let id = prompt.id();
        let Some(target) = self.selected_target(id)? else {
            return Ok(());
        };
        let press = (self.behind.keyed.as_ref()).map_or(0, |keyed| keyed.press.wrapping_add(1));
        self.forget_keyed();
        self.behind.keyed = Some(Keyed {
            prompt: id,
            target,
            press,
        });
        self.fit_behind();
        Ok(())
    }

    /// Whether the innermost prompt draws its selected row behind its float only on `C-M-n` and
    /// `C-M-p`, so that it has no preview of its own (ADR 0233, PR E).
    pub(in crate::editor) fn previews_on_key(&self) -> bool {
        let innermost = self.prompts.last().map(|prompt| prompt.id);
        innermost.is_some() && self.behind.on_key == innermost
    }

    /// What a press in the prompt `id` draws of its selected row, if anything.
    fn selected_target(&self, id: PromptId) -> Result<Option<Target>, &'static str> {
        if self.behind.on_key != Some(id) {
            return self.recent_target(false);
        }
        if self.searches_project() {
            let query = self.search_query();
            return self.place_target(self.search_wanted(), None, query);
        }
        if self.lists_xrefs() {
            return self.place_target(self.xref_wanted(), self.xref_open_place(), None);
        }
        self.recent_target(true)
    }

    /// What a press draws of the selected row of a list of places, whose file is `wanted`
    /// unless an open buffer holds it at `open`.
    fn place_target(
        &self,
        wanted: Option<Wanted<'_>>,
        open: Option<(BufferId, usize)>,
        query: Option<Arc<LineQuery>>,
    ) -> Result<Option<Target>, &'static str> {
        let open = open.or_else(|| {
            let wanted = wanted.as_ref().filter(|wanted| !wanted.secret)?;
            let id = self.find_open_buffer_at(wanted.root, wanted.path)?;
            let (line, column) = (wanted.at.line(), wanted.at.column());
            let at = column_offset(self.buffer(id)?.text(), line.saturating_sub(1), column);
            Some((id, at))
        });
        if let Some((buffer, at)) = open {
            let revision = self
                .buffer(buffer)
                .map_or(0, crate::buffer::Buffer::revision);
            return self.open_target(buffer, |buffer| Target::Open {
                buffer,
                at,
                revision,
                query,
            });
        }
        let Some(wanted) = wanted else {
            return Ok(None);
        };
        if wanted.secret {
            return Err(WITHHELD);
        }
        Ok(Some(Target::Around {
            root: wanted.root.to_path_buf(),
            path: wanted.path.to_path_buf(),
            at: wanted.at,
            query,
        }))
    }

    /// What a press draws of the selected row of recent files: its file's first lines, or in
    /// `C-x C-r` (`own`), the buffer that holds it. `C-x b`'s row of a buffer shows it already.
    fn recent_target(&self, own: bool) -> Result<Option<Target>, &'static str> {
        let prompt = self.prompt().ok_or(WITHHELD)?;
        let Some(row) = prompt
            .candidates()
            .and_then(|list| list.selected_candidate())
        else {
            return Ok(None);
        };
        if !own && self.buffer_named(row.text()).is_some() {
            return Ok(None);
        }
        let Some(path) = self.recent_file_named(row.text()) else {
            return Ok(None);
        };
        let held = self.find_open_buffer(|_, buffer| buffer.path() == Some(path));
        if let Some(id) = held.filter(|_| own) {
            return self.open_target(id, Target::Buffer);
        }
        if crate::secret::judge_name(path) != Verdict::Ordinary {
            return Err(WITHHELD);
        }
        Ok(Some(Target::Start(path.to_path_buf())))
    }

    /// `target` of the open buffer `id`, unless it may hold secrets or is not judged yet.
    fn open_target(
        &self,
        id: BufferId,
        target: impl FnOnce(BufferId) -> Target,
    ) -> Result<Option<Target>, &'static str> {
        if !self.safe_behind(id) {
            return Err(WITHHELD);
        }
        Ok(Some(target(id)))
    }

    /// What the last press in the innermost prompt asked for, while that prompt previews behind.
    pub(in crate::editor) fn keyed_target(&self) -> Option<&Target> {
        let keyed = self.behind.keyed.as_ref()?;
        let innermost = self.prompt().map(crate::minibuffer::Prompt::id);
        (self.previews_behind() && Some(keyed.prompt) == innermost).then_some(&keyed.target)
    }

    /// Whether the last press in the innermost prompt asked for a file the host reads.
    pub(in crate::editor) fn keyed_reads(&self) -> bool {
        matches!(
            self.keyed_target(),
            Some(Target::Start(_) | Target::Around { .. })
        )
    }

    /// The query whose matches show behind, a search's as it was at the press.
    pub(in crate::editor) fn keyed_query(&self) -> Option<&LineQuery> {
        match self.keyed_target()? {
            Target::Around { query, .. } | Target::Open { query, .. } => query.as_deref(),
            Target::Start(_) | Target::Buffer(_) => None,
        }
    }

    /// The name of the file the host reads for the last press, for the modeline.
    pub(in crate::editor) fn keyed_name(&self) -> Option<&str> {
        let path = match self.keyed_target()? {
            Target::Start(path) | Target::Around { path, .. } => path,
            Target::Open { .. } | Target::Buffer(_) => return None,
        };
        path.file_name()?.to_str()
    }

    /// The file asked for, as the host reads it: a recent file from its directory, at its start,
    /// and a row's from the list's root, around its place.
    pub(in crate::editor) fn keyed_wanted(&self) -> Option<Wanted<'_>> {
        let keyed = self.behind.keyed.as_ref().filter(|_| self.keyed_reads())?;
        let key = (keyed.prompt.0, keyed.press);
        let (root, path, at) = match &keyed.target {
            Target::Start(path) => (
                path.parent()?,
                Path::new(path.file_name()?),
                PreviewAt::Offset {
                    offset: 0,
                    line: 1,
                    column: 0,
                },
            ),
            Target::Around { root, path, at, .. } => (root.as_path(), path.as_path(), *at),
            Target::Open { .. } | Target::Buffer(_) => return None,
        };
        Some(Wanted {
            key,
            root,
            path,
            at,
            secret: false,
        })
    }

    /// Takes in what the host read for the last press: its lines show behind, or an open buffer
    /// of the very same file in their place, or what kept them from showing is said beside the
    /// answer.
    pub(in crate::editor) fn keyed_read(&mut self) {
        let Some(key) = self.keyed_wanted().map(|wanted| wanted.key) else {
            return;
        };
        match self.behind.file.read_of(key) {
            Some((FilePreviewRead::Text(excerpt), _)) => {
                let identity = excerpt.identity();
                self.keyed_open_after_read(identity);
                self.fit_behind();
            }
            // Beside the answer, as a command's message there, though it comes after the command.
            Some((FilePreviewRead::Withheld, _)) => self.say_in_prompt(WITHHELD.into(), false),
            Some((FilePreviewRead::Unreadable, _)) => self.say_in_prompt(NOT_READ.into(), false),
            None => {}
        }
    }

    /// Draws an open buffer of the file read for a row's place in place of its lines, if one
    /// holds the very same file, by device and inode, as `RET` would show it.
    fn keyed_open_after_read(&mut self, identity: Option<(u64, u64)>) {
        let Some(identity) = identity else {
            return;
        };
        let Some(keyed) = self.behind.keyed.as_ref() else {
            return;
        };
        let Target::Around { at: place, .. } = &keyed.target else {
            return;
        };
        let (line, column) = (place.line(), place.column());
        let same = self.find_open_buffer(|_, buffer| file_identity(buffer) == Some(identity));
        let Some(id) = same.filter(|id| self.safe_behind(*id)) else {
            return;
        };
        let Some(buffer) = self.buffer(id) else {
            return;
        };
        let at = column_offset(buffer.text(), line.saturating_sub(1), column);
        let revision = buffer.revision();
        if let Some(keyed) = self.behind.keyed.as_mut()
            && let Target::Around { query, .. } = &mut keyed.target
        {
            let query = query.take();
            keyed.target = Target::Open {
                buffer: id,
                at,
                revision,
                query,
            };
        }
    }

    /// Forgets what the last press asked for, and stops its read.
    pub(super) fn forget_keyed(&mut self) {
        if self.behind.keyed.take().is_some() {
            self.behind.file.reset();
        }
        if (self.behind.stand_in.as_ref()).is_some_and(|stand_in| stand_in.excerpt) {
            self.behind.stand_in = None;
        }
    }

    /// Moves the open buffer's place the last press asked for through the buffer's edits since,
    /// while it keeps them, else keeps it within the text: an edit behind the float, such as an
    /// agent's, never leaves it past the end or inside a character.
    fn follow_keyed_place(&mut self) {
        let Some(Target::Open {
            buffer,
            at,
            revision,
            ..
        }) = self.keyed_target()
        else {
            return;
        };
        let (id, place, since) = (*buffer, *at, *revision);
        let Some(held) = self.buffer(id) else {
            return;
        };
        let now = held.revision();
        if now == since {
            return;
        }
        let moved = held.edits_since(since).map_or(place, |splices| {
            let mut edits: Vec<OffsetEdit> = (splices.iter())
                .map(|splice| OffsetEdit {
                    start: splice.start,
                    old_len: splice.old_len,
                    new_len: splice.new_len,
                })
                .collect();
            edits.sort_unstable_by_key(|edit| edit.start);
            follow_offset(place, &edits, Bias::Left)
        });
        let text = held.text();
        let moved = text.clip_offset(moved.min(text.len()), Bias::Left);
        if let Some(keyed) = self.behind.keyed.as_mut()
            && let Target::Open { at, revision, .. } = &mut keyed.target
        {
            (*at, *revision) = (moved, now);
        }
    }

    /// Puts what the last press asked for behind the window at `index`, and gives whether it
    /// asked for anything in the innermost prompt: then nothing else shows there.
    pub(super) fn fit_keyed(&mut self, prompt: PromptId, index: usize) -> bool {
        self.follow_keyed_place();
        let target = match self.keyed_target() {
            Some(Target::Open { buffer, at, .. }) => Some((*buffer, Some(*at))),
            Some(Target::Buffer(buffer)) => Some((*buffer, None)),
            Some(Target::Start(_) | Target::Around { .. }) => None,
            None => return false,
        };
        match target {
            // Gone, or found to hold secrets since: the window draws its own.
            Some((buffer, _)) if !self.safe_behind(buffer) => self.behind.stand_in = None,
            Some((buffer, Some(at))) => {
                if self.place_stand_in() != Some((buffer, at)) {
                    self.behind.stand_in = self.make_place_stand_in(prompt, index, (buffer, at));
                }
            }
            Some((buffer, None)) => {
                let plain = self
                    .standing()
                    .is_some_and(|stand_in| stand_in.at.is_none());
                let shown =
                    (self.stand_in().filter(|_| plain)).map(|(window, _, _)| window.buffer());
                if buffer == self.windows[index].buffer() {
                    self.behind.stand_in = None;
                } else if shown != Some(buffer) {
                    self.behind.stand_in = self.make_stand_in(prompt, index, buffer);
                }
            }
            None => self.fit_excerpt(prompt, index),
        }
        true
    }
}

#[cfg(test)]
mod tests;
