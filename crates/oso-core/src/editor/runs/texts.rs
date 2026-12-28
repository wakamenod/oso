//! The texts that a run's line numbers mean (ADR 0361, step 2b): of each open file of its root,
//! what the file held as the run read it, so that a place is found again after edits.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or files; the host compares
//! the texts, off the UI thread, and says when it read what the run wrote.
//!
//! - An edit does nothing here. A text is a clone of the buffer's rope, which shares it.
//! - It is taken as the run begins, of a buffer with no unsaved edits, and as a file is loaded or
//!   read again later, unless the file changed after the run named it. One read again before that
//!   takes the place of the text before: the run itself wrote it, as a formatter does.
//! - A buffer with unsaved edits as the run begins is noted with no text: the run read another.
//! - Nothing is kept of a buffer that may hold secrets. What was kept goes at once when one is
//!   judged so, and when it is killed, or the run's own buffer is: [`Editor::check_run_text`].
//! - While the run goes on every open file counts, to [`MAX_OPEN`]. Once it ended, the
//!   [`MAX_TEXTS`] files that it named first stay, as a name is known only then.
//! - All texts kept, of every run, have at most [`MAX_ALL`] bytes, even if every file is written
//!   anew and shares none of them. The runs started last come first; a file past that is known
//!   by its stamp alone, as one in no buffer is.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::Run;
use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;
use crate::rope::Rope;

/// The most files whose text is kept once a run ended.
const MAX_TEXTS: usize = 64;
/// The most open files noted while a run goes on.
const MAX_OPEN: usize = 1024;
/// The most bytes of a text kept.
const MAX_TEXT: usize = 8 * 1024 * 1024;
/// The most bytes of all texts kept, of every run together.
const MAX_ALL: usize = 64 * 1024 * 1024;

/// What is kept of an open file: its text as the run read it, or `None` if that is not known.
#[derive(Debug)]
pub(super) struct Kept {
    buffer: BufferId,
    text: Option<Rope>,
}

/// An open file of a run: where it is, its text as the run read it, if that is known, and its
/// text now. `Debug` says nothing of it.
pub struct RunOpen {
    pub location: PathBuf,
    pub then: Option<Rope>,
    pub now: Rope,
}

impl std::fmt::Debug for RunOpen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunOpen").finish_non_exhaustive()
    }
}

/// Whether `buffer` holds a whole file of `root` whose text may be kept.
fn of_root(buffer: &Buffer, root: &Path) -> bool {
    !buffer.is_secret()
        && buffer.loading().is_none()
        && buffer.baseline().is_some()
        && in_root(buffer, root)
}

/// Whether `buffer` is a file's below `root`, as it was typed or where it is.
pub(in crate::editor) fn in_root(buffer: &Buffer, root: &Path) -> bool {
    !buffer.is_internal()
        && ((buffer.path()).is_some_and(|path| path.starts_with(root))
            || (buffer.baseline()).is_some_and(|baseline| baseline.location.starts_with(root)))
}

fn text_of(buffer: &Buffer) -> Option<Rope> {
    (!buffer.is_modified() && buffer.text().len() <= MAX_TEXT).then(|| buffer.text().clone())
}

impl Run {
    /// The first of its places that names a file called `name`.
    fn names(&self, name: &OsStr) -> Option<usize> {
        (self.places.iter()).position(|place| Path::new(&place.path).file_name() == Some(name))
    }

    /// When what named `place` was read.
    fn told_at(&self, place: usize) -> Option<SystemTime> {
        let after = self.told.partition_point(|(places, _)| *places <= place);
        self.told.get(after).map(|(_, at)| *at)
    }
}

impl Editor {
    /// What is kept of the open files of `root` as a run begins there.
    pub(super) fn texts_of(&self, root: &Path) -> Vec<Kept> {
        (self.buffers.iter())
            .filter(|(_, buffer)| of_root(buffer, root))
            .take(MAX_OPEN)
            .map(|(id, buffer)| Kept {
                buffer: *id,
                text: text_of(buffer),
            })
            .collect()
    }

    /// Leaves the texts that fit in [`MAX_ALL`], from the run started last.
    pub(super) fn bound_run_texts(&mut self) {
        let mut all = 0;
        for run in self.runs.kept.iter_mut().rev() {
            run.texts.retain(|kept| {
                let len = kept.text.as_ref().map_or(0, Rope::len);
                let fits = all + len <= MAX_ALL;
                all += if fits { len } else { 0 };
                fits
            });
        }
    }

    /// Drops what was kept of the buffer `id` if it is gone or may hold secrets, and all that the
    /// run whose buffer it is kept, if it is gone. Whatever kills a file's buffer or judges it
    /// again calls this right after.
    pub(in crate::editor) fn check_run_text(&mut self, id: BufferId) {
        let buffer = self.buffer(id);
        let gone = buffer.is_none();
        if buffer.is_some_and(|buffer| !buffer.is_secret()) {
            return;
        }
        for run in &mut self.runs.kept {
            run.texts
                .retain(|kept| kept.buffer != id && !(gone && run.buffer == id));
        }
    }

    /// Notes that the host read all that the run whose buffer is `id` wrote until `now`.
    pub fn run_told(&mut self, id: BufferId, now: SystemTime) {
        let Some(run) = self.runs.kept.iter_mut().find(|run| run.buffer == id) else {
            return;
        };
        let places = run.places.len();
        if run.told.last().map_or(0, |(before, _)| *before) < places {
            run.told.push((places, now));
        }
    }

    /// When the host read what names `place` of the run whose buffer is `id`.
    pub fn run_told_at(&self, id: BufferId, place: usize) -> Option<SystemTime> {
        (self.runs.kept.iter().find(|run| run.buffer == id)?).told_at(place)
    }

    /// Keeps the text of the file in `id`, just loaded or read again, for the runs of its root
    /// that read the same.
    pub fn keep_run_text(&mut self, id: BufferId) {
        self.check_run_text(id);
        let Some((_, buffer)) = self.buffers.iter().find(|(other, _)| *other == id) else {
            return;
        };
        let modified = (buffer.baseline()).and_then(|baseline| Some(baseline.file?.modified));
        let name = buffer.path().and_then(Path::file_name);
        for run in &mut self.runs.kept {
            if !of_root(buffer, &run.root) {
                continue;
            }
            let named = name.and_then(|name| run.names(name));
            let told = named.and_then(|place| run.told_at(place));
            let read_it = match (modified, told) {
                (Some(modified), Some(told)) => modified <= told,
                (Some(_), None) => !run.ended,
                (None, _) => false,
            };
            let Some(text) = text_of(buffer).filter(|_| read_it) else {
                continue;
            };
            if let Some(kept) = run.texts.iter_mut().find(|kept| kept.buffer == id) {
                kept.text = Some(text);
            } else if run.texts.len() < if run.ended { MAX_TEXTS } else { MAX_OPEN } {
                let text = Some(text);
                run.texts.push(Kept { buffer: id, text });
            }
        }
        self.bound_run_texts();
    }

    /// Leaves the texts of the files that the run named first, now that it ended.
    pub(super) fn trim_run_texts(&mut self, id: BufferId) {
        let Some(run) = self.runs.kept.iter_mut().find(|run| run.buffer == id) else {
            return;
        };
        run.ended = true;
        let mut texts: Vec<(usize, Kept)> = (std::mem::take(&mut run.texts).into_iter())
            .filter_map(|kept| {
                let (_, buffer) = self.buffers.iter().find(|(id, _)| *id == kept.buffer)?;
                Some((run.names(buffer.path()?.file_name()?)?, kept))
            })
            .collect();
        texts.sort_by_key(|(first, _)| *first);
        texts.truncate(MAX_TEXTS);
        run.texts = texts.into_iter().map(|(_, kept)| kept).collect();
    }

    /// The open files of the run whose buffer is `id` whose text was kept or could not be. A
    /// buffer that has gone, or that may hold secrets by now, is never among them.
    pub fn run_open_files(&mut self, id: BufferId) -> Vec<RunOpen> {
        let Some(run) = self.runs.kept.iter_mut().find(|run| run.buffer == id) else {
            return Vec::new();
        };
        let mut open = Vec::new();
        run.texts.retain(|kept| {
            let Some((_, buffer)) = self.buffers.iter().find(|(id, _)| *id == kept.buffer) else {
                return false;
            };
            if !of_root(buffer, &run.root) {
                return false;
            }
            open.extend(buffer.baseline().map(|baseline| RunOpen {
                location: baseline.location.clone(),
                then: kept.text.clone(),
                now: buffer.text().clone(),
            }));
            true
        });
        open
    }
}

#[cfg(test)]
mod tests;
