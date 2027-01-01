//! What a buffer knows of emergency copies (ADR 0064): the modes of the buffers that show
//! them, whether one waits for an answer, and a whole text put in from one.
//!
//! Must not depend on: `window`, `editor` or `command`, or file I/O; the host reads the
//! copies and hands over what it found.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{
    Baseline, Buffer, ContentId, EditError, FileStamp, Mode, OffsetEdit, ReadOnly, Rewrap,
    StagedEdit, Verdict,
};
use crate::decode::{FileInfo, LineEnding};
use crate::load::Progress;
use crate::secret::{self, stricter};
use crate::selection::SelectionSet;
use crate::undo::{Opening, Splice};

/// A copy's text was put in this buffer, as the states on either side of it say.
#[derive(Clone, Debug)]
pub(super) struct RecoveryMark {
    before: ContentId,
    after: ContentId,
    /// False while undo has gone back to `before`.
    stands: bool,
    /// What goes with the text on each side, as undo must take these back too.
    side_before: Side,
    side_after: Side,
}

/// What goes with a text: what a save writes and expects, and whether it may hold secrets.
#[derive(Clone, Debug)]
struct Side {
    info: FileInfo,
    baseline: Option<Baseline>,
    verdict: Verdict,
}

/// The modification time of a file that has gone, by which no file can pass for it.
pub(super) const NO_TIME: SystemTime = SystemTime::UNIX_EPOCH;

impl Buffer {
    /// Which keys this buffer takes.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Sets its mode, as a command or a visit does, and says whether it took: an internal
    /// buffer and a terminal's keep the mode they were made with, and the emergency copies'
    /// modes, whose keys read copies, are only an internal buffer's, as `Terminal` is only a
    /// terminal's. A brief, a composer and a plan's edit keep theirs. Highlights and edits logged for another mode
    /// go, and the mode's revision moves on even for the same mode, as setting a mode again
    /// gives highlighting that stopped another try (ADR 0111). Its indentation stays as it
    /// was; the editor's `set_buffer_mode` gives it the mode's too (ADR 0115).
    pub fn set_mode(&mut self, mode: Mode) -> bool {
        // A terminal's mode is its own, and no other buffer takes it (ADR 0120).
        if self.internal || self.terminal || mode.shows_copies() || mode == Mode::Terminal {
            return false;
        }
        // A person's draft, a brief, a composer or a plan's edit, keeps its mode: what may change
        // it and how it is sent are the mode's (ADR 0121, ADR 0165).
        if matches!(
            self.mode,
            Mode::Brief | Mode::Composer | Mode::Answer | Mode::Plan
        ) && mode != self.mode
        {
            return false;
        }
        self.put_mode(mode);
        true
    }

    /// Gives an internal buffer the mode it is made with.
    pub(crate) fn set_internal_mode(&mut self, mode: Mode) {
        debug_assert!(self.internal, "only an internal buffer takes any mode");
        self.put_mode(mode);
    }

    fn put_mode(&mut self, mode: Mode) {
        if mode != self.mode {
            // Highlights and edits logged for another language mean nothing in this one.
            self.highlighting.forget();
            self.diff_takes_typing = false;
        }
        self.mode = mode;
        self.mode_revision += 1;
        self.picture_as_text = None;
        self.guess_columns();
    }

    /// A number that moves on whenever a mode is set, the same one too.
    pub fn mode_revision(&self) -> u64 {
        self.mode_revision
    }

    /// Fills this buffer from a thread: it reads as loading until the last snapshot.
    pub fn begin_loading(&mut self) {
        self.loading = Some(Progress::default());
    }

    /// Records the file's own spelling, where a file system that ignores case or normalizes
    /// names opens it under others. An emergency copy keeps this, so that the next run finds it
    /// however the file is typed. It is not what a save compares (ADR 0064).
    pub fn set_own_spelling(&mut self, spelling: PathBuf) {
        self.own_spelling = Some(spelling);
    }

    /// The place to record of the file in an emergency copy: its own spelling if that could be
    /// told, or else where the path led.
    pub fn place_for_copy(&self) -> Option<&Path> {
        self.own_spelling.as_deref().or(self
            .baseline
            .as_ref()
            .map(|baseline| baseline.location.as_path()))
    }

    /// Whether an emergency copy of this buffer's file waits for an answer.
    pub(crate) fn copy_waits(&self) -> bool {
        self.copy_waits
    }

    /// Says whether an emergency copy of this buffer's file waits for an answer.
    pub fn set_copy_waits(&mut self, waits: bool) {
        self.copy_waits = waits;
    }

    /// Decides whether an internal buffer holding an emergency copy may hold secrets, from
    /// the paths its metadata names, and at least `at_least`. These are only compared, so
    /// nothing touches the disk (ADR 0064).
    pub fn judge_copy(&mut self, paths: &[PathBuf], at_least: Verdict) {
        self.verdict = secret::judge_copy(paths, at_least);
        self.recheck_highlighting();
    }

    /// Sets the line break that typing puts in a buffer with no file.
    pub(crate) fn set_line_ending(&mut self, line_ending: LineEnding) {
        self.info.line_ending = line_ending;
    }

    /// Sets the BOM and line ending a save writes, from a copy, when no file says. If
    /// `file_has_gone`, the file comes back as `0600` too: a save takes that for a file deleted
    /// since it was read (ADR 0059), and a private file must not come back as what the umask
    /// gives. Nothing from the copy reaches what a save compares. An undo of the recovery takes
    /// all of this back.
    pub fn take_format_of_copy(&mut self, bom: bool, line_ending: LineEnding, file_has_gone: bool) {
        self.info.bom = bom;
        self.info.line_ending = line_ending;
        if file_has_gone && let Some(baseline) = &mut self.baseline {
            baseline.file = Some(FileStamp {
                modified: NO_TIME,
                len: 0,
                mode: 0o600,
                identity: None,
            });
        }
        let side = self.side();
        if let Some(mark) = &mut self.recovery {
            mark.side_after = side;
        }
    }

    /// The whole text of `source` on clones, in O(1), as one edit that undoes as one step.
    pub(crate) fn stage_replacement(&self, source: &Buffer) -> Result<StagedEdit, EditError> {
        if let Some(reason) = self.read_only() {
            return Err(EditError::ReadOnly(reason));
        }
        if source.loading.is_some() {
            return Err(EditError::ReadOnly(ReadOnly::Loading));
        }
        let (old_len, new_len) = (self.text.len(), source.text.len());
        let edits = vec![OffsetEdit {
            start: 0,
            old_len,
            new_len,
        }];
        let highlighting = self.stage_highlighting(std::slice::from_ref(&edits), new_len);
        Ok(StagedEdit {
            text: source.text.clone(),
            display: source.display.clone(),
            edits,
            undo: vec![Splice {
                start: 0,
                len: new_len,
                text: (old_len > 0).then(|| self.text.clone()),
            }],
            changed: std::iter::once(0..new_len).collect(),
            rewrap: Rewrap::Whole,
            highlighting,
        })
    }

    fn side(&self) -> Side {
        Side {
            info: self.info,
            baseline: self.baseline.clone(),
            verdict: self.verdict,
        }
    }

    /// Puts a whole text in, and remembers the states on either side of it.
    pub(crate) fn commit_recovery(
        &mut self,
        staged: StagedEdit,
        opening: Opening,
        after: Option<SelectionSet>,
        source_verdict: Verdict,
    ) {
        let before = self.content;
        let side_before = self.side();
        self.commit_edit(staged, opening, after);
        // The text may be what a view withheld, and it is no less so here.
        self.verdict = stricter(self.verdict, source_verdict);
        self.recheck_highlighting();
        self.recovery = Some(RecoveryMark {
            before,
            after: self.content,
            stands: true,
            side_before,
            side_after: self.side(),
        });
    }

    /// A save has put `stamp` in place. Whichever side an undo or a redo goes to, that is what
    /// is there now, as what a save compares must not go back to before it.
    pub(super) fn note_written(&mut self, stamp: FileStamp) {
        if let Some(mark) = &mut self.recovery {
            for side in [&mut mark.side_before, &mut mark.side_after] {
                if let Some(baseline) = &mut side.baseline {
                    baseline.file = Some(stamp);
                }
            }
        }
    }

    /// An undo or a redo has arrived at the state now: going back past a recovery withdraws
    /// it, and redoing it brings it back.
    pub(super) fn note_crossing(&mut self) {
        let Some(mark) = &mut self.recovery else {
            return;
        };
        let side = if self.content == mark.before {
            mark.stands = false;
            mark.side_before.clone()
        } else if self.content == mark.after {
            mark.stands = true;
            mark.side_after.clone()
        } else {
            return;
        };
        self.info = side.info;
        self.baseline = side.baseline;
        self.verdict = side.verdict;
        self.recheck_highlighting();
    }

    /// Whether a copy's text was put in this buffer, and no undo has taken that back.
    pub fn recovery_stands(&self) -> bool {
        self.recovery.as_ref().is_some_and(|mark| mark.stands)
    }

    /// The recovery has been dealt with: its copy has gone.
    pub fn forget_recovery(&mut self) {
        self.recovery = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{Buffer, Mode};

    /// A person's draft keeps its mode, so that what refuses an agent's changes there, by its
    /// mode, holds (ADR 0165, step 2).
    #[test]
    fn a_brief_a_composer_and_a_plans_edit_keep_their_mode() {
        for draft in [Mode::Brief, Mode::Composer, Mode::Plan] {
            let mut buffer = Buffer::from_text("*draft*", "");
            assert!(buffer.set_mode(draft));
            assert!(!buffer.set_mode(Mode::Fundamental), "{draft:?}");
            assert!(buffer.set_mode(draft), "the same mode again");
            assert_eq!(buffer.mode(), draft);
        }
    }
}
