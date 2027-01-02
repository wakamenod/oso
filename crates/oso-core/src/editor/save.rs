//! What a save and an exit need from the editor state (ADR 0059).
//!
//! Must not depend on: threads or the file system, which the host owns, or
//! `command` and `keymap`.
//!
//! [`Editor::start_save`] decides whether the selected window's buffer can be saved,
//! ensures its final newline and queues a [`SaveJob`] with an O(1) snapshot. The host
//! takes the job after the command, writes the file on a thread of its own, and
//! reports back with [`Editor::save_finished`] or [`Editor::save_failed`]. The queue
//! is what lets tests run a save with no thread at all.
//!
//! [`Editor::confirm_exit`] is the guard on exiting with work at stake: the exit command
//! asks a question, and the answer runs it again, confirmed (ADR 0072). A buffer whose file
//! changed on disk asks the same way before a save goes over it.

mod asked;
mod format;
mod some;

use std::fmt;
use std::path::{Path, PathBuf};

use super::Editor;
use super::follow::clip_selections;
use super::trim::{Cleaned, Then, Trimmed};
use crate::buffer::{
    Baseline, Buffer, BufferId, ContentId, DiskState, FileStamp, ReadOnly, Replacement,
};
use crate::rope::Rope;
use asked::{Asked, Gone};

pub(super) use format::FormatSaves;
pub use format::FormattedSave;
pub(super) use some::SavingSome;
pub(super) use some::to_save;
pub use some::{SaveSomeAnswer, SaveSomeAsk};

/// What a save cleans, `[save] trim-whitespace` (ADR 0113).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrimOnSave {
    /// Nothing: `false`, the default.
    #[default]
    Off,
    /// The lines edited since the file was read or saved, as `ws-butler`: `true`.
    Edited,
    /// The whole buffer, as Emacs's `whitespace-cleanup` before a save: `"all"`.
    All,
}

/// What a save reindents, `[save] indent` (ADR 0216), by the buffer's mode's rules, in a mode
/// that has rules to reindent lines by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IndentOnSave {
    /// Nothing: `false`, the default.
    #[default]
    Off,
    /// The lines edited since the file was read or saved: `true`.
    Edited,
    /// Every line, as `C-x h C-M-\` does: `"all"`.
    All,
}

/// One save for the host to run. Its text is an O(1) snapshot, which later edits do
/// not change. It has no `Debug`, so that its text cannot reach a log.
pub struct SaveJob {
    /// The buffer to report back about.
    pub buffer: BufferId,
    /// The path the buffer visits, which may be a symbolic link.
    pub path: PathBuf,
    /// The text to write.
    pub text: Rope,
    /// The file starts with a BOM, which is not in the text.
    pub bom: bool,
    /// The state of the text, for [`Editor::save_finished`].
    pub content: ContentId,
    /// Where the file must still be and what it must still hold to be replaced. A
    /// buffer the host never told about has none, and its save refuses.
    pub baseline: Option<Baseline>,
    /// The buffer is unmodified, so write only if the file has gone from where it was.
    /// Whether it has needs the disk, so the host finds out.
    pub only_if_gone: bool,
    /// Write nothing if the file is gone, where a save otherwise makes it again (ADR 0368).
    pub only_if_there: bool,
    /// The text goes to `path`, a new place for the buffer, and not where its file was
    /// (`C-x C-w`, ADR 0087). `baseline` is then `None`: the host works out where `path` leads.
    pub elsewhere: Option<Elsewhere>,
    /// A program waits for the file, so that one in a temporary directory is written in place
    /// (ADR 0394).
    pub waited_for: bool,
    /// How many lines the save reindented (ADR 0216), for the host to say once it has written.
    pub reindented: usize,
}

/// What a write to a new place may find there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elsewhere {
    /// The regular file the person agreed to write over. With `None`, nothing may be there.
    pub over: Option<Over>,
    /// Where the other buffers' files are, which the new place must not be: one file is never
    /// in two buffers (ADR 0087).
    pub open: Vec<PathBuf>,
    /// The name the text takes in the path if it is a directory: the buffer's file's, or the
    /// buffer's own (ADR 0087).
    pub name: String,
}

/// A file a write found at a new place, which the person agreed to write over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Over {
    /// What it was then.
    pub found: FileStamp,
    /// Where the path led then. A path that now leads elsewhere writes nothing.
    pub location: PathBuf,
}

/// Why a save did not start. Nothing was written, and nothing changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveRefused {
    /// The buffer is read-only, for this reason (ADR 0022).
    ReadOnly(ReadOnly),
    /// A save of this buffer is running. A second one is refused and not queued.
    AlreadySaving,
    /// The buffer holds what the disk does.
    Unmodified,
    /// The buffer visits no file.
    NoFile,
    /// A save found the file changed on disk since it was read. A save over it needs the
    /// person to agree first (ADR 0072).
    ChangedOnDisk,
    /// A write to a new place found a file there. Writing over it needs the person to agree
    /// first (ADR 0087).
    Exists,
    /// The new place is another buffer's file.
    OpenElsewhere,
}

impl fmt::Display for SaveRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ReadOnly(ReadOnly::Binary) => "Cannot save a binary file",
            Self::ReadOnly(ReadOnly::Encoding) => "Cannot save a file in Shift_JIS or EUC-JP yet",
            Self::ReadOnly(ReadOnly::InvalidUtf8) => "Cannot save a file with invalid UTF-8",
            Self::ReadOnly(ReadOnly::Loading) => "Cannot save a file that is still loading",
            Self::ReadOnly(ReadOnly::Internal | ReadOnly::Field) => {
                "Cannot save an internal buffer"
            }
            Self::ReadOnly(ReadOnly::Terminal) => "Cannot save a terminal",
            Self::ReadOnly(ReadOnly::Page) => "Cannot save a web page",
            Self::ReadOnly(ReadOnly::Image) => "Cannot save a picture shown as one",
            Self::ReadOnly(ReadOnly::Pdf) => "Cannot save a PDF shown as pages",
            // Never: a diff made read-only again still saves what was typed (ADR 0334).
            Self::ReadOnly(ReadOnly::Diff) => "Cannot save a diff",
            Self::AlreadySaving => "This buffer is already being saved; save again when it ends",
            Self::Unmodified => "(No changes need to be saved)",
            Self::NoFile => "Buffer has no file name",
            Self::ChangedOnDisk => "The file changed on disk since it was read",
            Self::Exists => "A file is there already",
            Self::OpenElsewhere => "That file is open in another buffer",
        })
    }
}

/// What an exit would put at risk, which is why it was refused this time. A question about
/// exiting says this, and the answer then exits only if no more is at risk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitRefused {
    /// Buffers that differ from their file, or have no file.
    pub modified: usize,
    /// Saves still running. A buffer being saved usually counts as modified too.
    pub saving: usize,
}

impl fmt::Display for ExitRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let plural = |count: usize| if count == 1 { "" } else { "s" };
        let modified = self.modified;
        let saving = self.saving;
        if modified > 0 {
            write!(f, "{modified} modified buffer{}", plural(modified))?;
        }
        if modified > 0 && saving > 0 {
            f.write_str(" and ")?;
        }
        if saving > 0 {
            write!(f, "{saving} save{} running", plural(saving))?;
        }
        Ok(())
    }
}

/// Why `buffer` cannot be saved now, if it cannot. Unmodified comes before no file,
/// as in Emacs, where `C-x C-s` in an untouched `*scratch*` has nothing to do. An unmodified
/// buffer where an agent's save left something waiting saves all the same for the person
/// (`persons`), so that their `C-x C-s` lets it go without an edit first (ADR 0118, Q3).
pub(super) fn refusal(buffer: &Buffer, persons: bool) -> Option<SaveRefused> {
    let saves_to_let_go = persons && !buffer.save_waits().is_empty();
    // A diff made read-only again saves what was typed, as Emacs's read-only buffers do.
    if let Some(reason) = buffer
        .read_only()
        .filter(|reason| *reason != ReadOnly::Diff)
    {
        Some(SaveRefused::ReadOnly(reason))
    } else if buffer.is_saving() {
        Some(SaveRefused::AlreadySaving)
    } else if !buffer.is_modified() && !may_have_lost_its_file(buffer) && !saves_to_let_go {
        Some(SaveRefused::Unmodified)
    } else if buffer.path().is_none() {
        Some(SaveRefused::NoFile)
    } else {
        None
    }
}

/// Whether `buffer` read a file that may be gone by now. Its text would then exist nowhere
/// else, so a save of it is worth asking the disk about, as Emacs does.
fn may_have_lost_its_file(buffer: &Buffer) -> bool {
    buffer.path().is_some()
        && buffer
            .baseline()
            .is_some_and(|baseline| baseline.file.is_some())
}

/// The line break `buffer` needs at its end, if any: a text with something in it that
/// does not end in one (ADR 0030), but for one saved as it is (ADR 0384), `to` being the new place it is
/// written to, if any. O(log n).
pub(super) fn missing_final_newline(buffer: &Buffer, to: Option<&Path>) -> Option<&'static str> {
    if buffer.is_saved_as_is(to) {
        return None;
    }
    let text = buffer.text();
    let last = text.chunks_in_range(text.len().saturating_sub(1)..text.len());
    let needed = !text.is_empty() && !last.last().is_some_and(|last| last.ends_with('\n'));
    needed.then(|| buffer.file_info().line_ending.text())
}

impl Editor {
    /// Starts saving the selected window's buffer: ensures its final newline, as an
    /// edit of its own that undoes as one step, and queues a job with a snapshot of
    /// the result for the host. Returns whether the text changed. The cursors stay
    /// before the new line break, as Emacs's do. In a mode `[save] format` names, the person's
    /// save first waits for [`Editor::save_formatted`] (ADR 0343).
    ///
    /// # Errors
    ///
    /// Why the save did not start. Nothing changes.
    pub fn start_save(&mut self) -> Result<bool, SaveRefused> {
        self.queue_save(false)
    }

    /// Starts saving as [`Editor::start_save`] does, over a file a save found changed on
    /// disk, once the person has agreed. The save replaces it only if it is still the file
    /// that save found, so a change made since is kept and asked about again.
    ///
    /// # Errors
    ///
    /// Why the save did not start. Nothing changes.
    pub fn start_save_over(&mut self) -> Result<bool, SaveRefused> {
        self.queue_save(true)
    }

    /// Starts saving the buffer `id`, as [`Editor::start_save`] does the selected window's, for
    /// a buffer no window need show, as a review's reject saves the file it reverted in (ADR
    /// 0122, step 5). A file changed on disk is not saved over. Unlike the person's save, it
    /// never reindents, whatever `[save] indent` says (ADR 0216): the reject's text is the
    /// file's as the review read it, and every caller gets this, not only the reject.
    ///
    /// # Errors
    ///
    /// Why the save did not start, [`SaveRefused::NoFile`] for no such buffer. Nothing changes.
    pub fn start_save_of(&mut self, id: BufferId) -> Result<bool, SaveRefused> {
        self.queue_save_of(id, Asked::default())
    }

    pub(super) fn queue_save(&mut self, over: bool) -> Result<bool, SaveRefused> {
        self.queue_save_of(
            self.window().buffer(),
            Asked {
                over,
                asking: true,
                reindent: true,
                only_if_there: false,
            },
        )
    }

    /// Queues the save of `id`, over a file changed on disk if `over`. Only a save the person
    /// asked for in the selected window, `asking`, takes or leaves the agreement to save over a
    /// changed file, which belongs to the question asked of that buffer. With `reindent`, the
    /// lines `[save] indent` names are reindented first (ADR 0216).
    fn queue_save_of(&mut self, id: BufferId, asked: Asked) -> Result<bool, SaveRefused> {
        let Asked {
            over,
            asking,
            reindent,
            only_if_there,
        } = asked;
        let persons = !self.runs_for_agent();
        let buffer = self.buffer(id).ok_or(SaveRefused::NoFile)?;
        if let Some(refused) = refusal(buffer, persons) {
            return Err(refused);
        }
        // An unmodified buffer has nothing to save over a file with: it writes only if the file
        // has gone, and asks nothing.
        let found = buffer.save_over().filter(|_| buffer.is_modified());
        // An unmodified buffer stays as it is unless the file has gone, which only the
        // host can tell, and then it holds what the file held.
        let only_if_gone = !buffer.is_modified();
        // `y` saves over the file of the buffer the question was asked of, and no other.
        let asked = if asking {
            self.save_over_asked.take()
        } else {
            None
        };
        // A save of a buffer by its id has its caller answer for the agreement.
        if found.is_some() && (!over || (asking && asked != Some(id))) {
            if asking {
                self.save_over_asked = Some(id);
            }
            return Err(SaveRefused::ChangedOnDisk);
        }
        if asking && self.wait_for_format(id, over) {
            return Ok(false);
        }
        let (changed, cleaned) = if only_if_gone {
            // Its text goes back as it was: nothing to reindent or clean.
            (false, Cleaned::default())
        } else {
            match self.trim_for_save(
                id,
                Then::Save {
                    over,
                    only_if_there,
                },
                reindent,
                None,
            ) {
                Trimmed::Done { changed, cleaned } => (changed, cleaned),
                Trimmed::Waiting => return Ok(false),
            }
        };
        let gone = Gone {
            only: only_if_gone,
            never: only_if_there,
        };
        let newline = self.finish_save(id, found, gone, cleaned);
        Ok(changed || newline)
    }

    /// Goes on with a save of `id` that waited for whitespace cleanup, as
    /// [`Editor::queue_save`] would have, with the person's agreement to go over a file
    /// changed on disk if `over`, keeping what `cleaned` kept edited, and only if the file is there if
    /// `only_if_there`. Returns whether a final newline went in.
    pub(super) fn save_after_trim(
        &mut self,
        id: BufferId,
        (over, only_if_there): (bool, bool),
        cleaned: Cleaned,
    ) -> Result<bool, SaveRefused> {
        let buffer = self.buffer(id).ok_or(SaveRefused::NoFile)?;
        // Only a modified buffer waits for a cleanup's scan, so the exception never applies.
        if let Some(refused) = refusal(buffer, false) {
            return Err(refused);
        }
        let found = buffer.save_over().filter(|_| buffer.is_modified());
        if found.is_some() && !over {
            return Err(SaveRefused::ChangedOnDisk);
        }
        let only_if_gone = !buffer.is_modified();
        let gone = Gone {
            only: only_if_gone,
            never: only_if_there,
        };
        Ok(self.finish_save(id, found, gone, cleaned))
    }

    /// Ensures the final newline of `id`, and queues its job, over `found` if the person
    /// agreed to save over it. The job takes what was edited, but for the whitespace
    /// a cursor kept, which stays edited. Returns whether the newline went in.
    fn finish_save(
        &mut self,
        id: BufferId,
        found: Option<FileStamp>,
        gone: Gone,
        cleaned: Cleaned,
    ) -> bool {
        let line_break = self
            .buffer(id)
            .and_then(|buffer| missing_final_newline(buffer, None))
            .filter(|_| !gone.only);
        if let Some(line_break) = line_break {
            self.insert_final_newline(id, line_break);
        }
        if let Some(buffer) = self.buffer_mut(id)
            && let Some(path) = buffer.path().map(Path::to_path_buf)
        {
            let job = SaveJob {
                buffer: id,
                path,
                text: buffer.text().clone(),
                bom: buffer.file_info().bom,
                content: buffer.content_id(),
                baseline: buffer.baseline().cloned().map(|mut baseline| {
                    // The file found replaces only if it is still there as found. A file that
                    // goes meanwhile gets back the mode it had when read, not the one found.
                    if let Some(found) = found {
                        let mode = baseline.file.map_or(found.mode, |read| read.mode);
                        baseline.file = Some(FileStamp { mode, ..found });
                    }
                    baseline
                }),
                only_if_gone: gone.only,
                only_if_there: gone.never,
                elsewhere: None,
                waited_for: buffer.waited_by().is_some(),
                reindented: cleaned.reindented,
            };
            buffer.set_saving(true);
            // After the final newline, which marks no line as edited.
            buffer.save_took_edits(cleaned.kept);
            self.save_jobs.push(job);
        }
        line_break.is_some()
    }

    /// Adds `line_break` at the end of `id`, and keeps the cursors that were at the end, in
    /// every window showing it, where they were.
    pub(super) fn insert_final_newline(&mut self, id: BufferId, line_break: &str) {
        let Some(buffer) = self.buffer(id) else {
            return;
        };
        let old_end = buffer.text().len();
        let edit = Replacement {
            range: old_end..old_end,
            text: line_break,
        };
        // The caller knows the buffer exists and is not read-only.
        if self.apply_edits(id, &[edit]).is_err() {
            return;
        }
        let new_end = old_end + line_break.len();
        let Some(display) = self.buffer(id).map(Buffer::display) else {
            return;
        };
        for window in self
            .windows
            .iter_mut()
            .filter(|window| window.buffer() == id)
        {
            let selections = &mut window.selections;
            selections.update(|selection| {
                if selection.cursor == new_end {
                    selection.cursor = old_end;
                }
                Ok::<(), ()>(())
            });
            // A `\n` after a lone `\r` makes one cluster of the two.
            clip_selections(selections, &display, &[], true, None);
        }
    }

    /// The saves queued and not yet taken, each with the text it is to write.
    pub fn queued_saves(&self) -> impl Iterator<Item = &SaveJob> {
        self.save_jobs.iter()
    }

    /// The saves queued since the last call, for the host to run.
    pub fn take_save_jobs(&mut self) -> Vec<SaveJob> {
        std::mem::take(&mut self.save_jobs)
    }

    /// A save of `id` ended well: the disk holds the state `content`, and `stamp`
    /// describes the file. Edits since that state leave the buffer modified, and an
    /// exit refused while it ran then no longer speaks for what is at risk: an undo
    /// can make a buffer that looked unmodified differ from the disk only now.
    pub fn save_finished(&mut self, id: BufferId, content: ContentId, stamp: FileStamp) {
        self.save_some_ended(id, true);
        let Some(buffer) = self.buffer_mut(id) else {
            return;
        };
        buffer.set_saving(false);
        buffer.save_ended_edits(true);
        buffer.mark_saved(content);
        buffer.set_written(stamp);
        buffer.set_changed_on_disk(false);
        buffer.set_gone_from_disk(false);
        if buffer.is_modified() {
            self.reset_exit_guard();
        }
    }

    /// A save of `id` found nothing to write: its file was there all along.
    pub fn save_unneeded(&mut self, id: BufferId) {
        self.save_some_ended(id, false);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_saving(false);
            buffer.save_ended_edits(true);
        }
    }

    /// A save of `id` wrote nothing, and the buffer stays modified. An exit refused
    /// while it ran no longer speaks for what is at risk, so it must be refused again.
    pub fn save_failed(&mut self, id: BufferId) {
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_saving(false);
            // What it took is edited again, for the next save to clean.
            buffer.save_ended_edits(false);
            // A save over a file needs the one this failure found, if it found one, and
            // [`Editor::may_save_over`] says so after this.
            buffer.forget_save_over();
        }
        self.reset_exit_guard();
        self.save_some_ended(id, false);
    }

    /// A save of `id` found its file changed, or now somewhere else. The modeline warns
    /// while the buffer has edits at stake, until a save gets through.
    pub fn file_changed_on_disk(&mut self, id: BufferId) {
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_changed_on_disk(true);
        }
    }

    /// A save of `id` found its file gone, and says so: the modeline warns, and the next look at the
    /// file, which every save asks for, does not say it again over what is said meanwhile.
    pub fn file_gone_from_disk(&mut self, id: BufferId) {
        if let Some(buffer) = self.buffer_mut(id) {
            let _ = buffer.file_seen(DiskState::Gone);
        }
    }

    /// The save of `id` that found its file changed found this regular file there, which a
    /// save the person agrees to may replace: [`Editor::start_save_over`].
    pub fn may_save_over(&mut self, id: BufferId, found: FileStamp) {
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_save_over(found);
        }
    }

    /// Whether an exit may go: at once if nothing is at risk, or once `confirmed`, if the
    /// person agreed to what was refused last and no more is at risk now. A save that failed
    /// or left its buffer modified since forgets the refusal, so it is asked about again.
    ///
    /// # Errors
    ///
    /// What is at risk, for a question to say. Its answer confirms.
    pub fn confirm_exit(&mut self, confirmed: bool) -> Result<(), ExitRefused> {
        // A list of search results with changes not applied is internal, and at risk too (ADR 0368).
        let modified = self.buffers().filter(|(_, b)| b.is_modified()).count()
            + self.results_unapplied().count();
        let saving = self.buffers().filter(|(_, b)| b.is_saving()).count();
        // The person agreed to lose these buffers as they were, and no other: a buffer modified
        // or edited since the question asks again, even if another's save landed meanwhile, as
        // an exit that waits for the terminals lets the person go on working (ADR 0133).
        let at_risk: Vec<(BufferId, ContentId)> = self
            .buffers()
            .filter(|(_, b)| b.is_modified() || b.is_saving())
            .chain(self.results_unapplied())
            .map(|(id, b)| (id, b.content_id()))
            .collect();
        let agreed = self
            .exit_attempt
            .as_ref()
            .is_some_and(|asked| at_risk.iter().all(|risk| asked.contains(risk)));
        if at_risk.is_empty() || (confirmed && agreed) {
            return Ok(());
        }
        self.exit_attempt = Some(at_risk);
        Err(ExitRefused { modified, saving })
    }

    /// Forgets a refused exit, so that the next one is refused again.
    pub fn reset_exit_guard(&mut self) {
        self.exit_attempt = None;
    }

    /// Asks to exit once no terminal is busy, or no longer (ADR 0133). The host waits for it,
    /// and exits as a confirmed `C-x C-c` would.
    pub fn set_quit_when_idle(&mut self, waiting: bool) {
        self.quit_when_idle = waiting;
    }

    /// Whether an exit waits for every terminal to be idle.
    pub fn quit_when_idle(&self) -> bool {
        self.quit_when_idle
    }

    /// Asks to restart (`oso-restart`) once no native session is busy, or no longer (ADR
    /// 0165, part 4b). The host waits for it, and `C-g` and `C-x C-c` cancel it, as they
    /// cancel [`Editor::set_quit_when_idle`]'s wait.
    pub fn set_restart_when_idle(&mut self, waiting: bool) {
        self.restart_when_idle = waiting;
    }

    /// Whether a restart waits for every native session to be idle.
    pub fn restart_when_idle(&self) -> bool {
        self.restart_when_idle
    }
}
