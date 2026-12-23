//! A buffer's highlights, and the batches of edits since recent revisions, for the syntax
//! worker's jobs and reports (ADR 0111), and for a language server that follows the buffer,
//! whose document is sent as those batches (ADR 0138, step 4). An edit maps the highlights on the clones it is made
//! on (ADR 0053), and an undo staged over several turns slice by slice on its own copy
//! (ADR 0119). A report made for an older revision is mapped through the batches since.
//!
//! Must not depend on: `window`, `editor` or `command`.

use std::collections::VecDeque;

use super::{Buffer, Mode};
use crate::selection::OffsetEdit;
use crate::syntax::{Defuns, Highlights, MAX_BYTES, MAX_MARKDOWN_BYTES, Splice, compose};

/// How many revisions' batches a buffer keeps. A report or a job older than that starts over.
const LOG_REVISIONS: usize = 64;

/// How many splices the log holds in all, so that a few commands at many cursors cannot make
/// it large. The oldest batches go first.
const LOG_SPLICES: usize = 4096;

/// What highlighting keeps on a buffer.
#[derive(Clone, Debug, Default)]
pub(super) struct Highlighting {
    highlights: Option<Highlights>,
    /// The defuns of the worker's last done report, mapped through the edits since (ADR 0190,
    /// step 7). They go and come with the highlights.
    defuns: Option<Defuns>,
    /// Each recent revision with the batch that made it, oldest first.
    log: VecDeque<(u64, Vec<Splice>)>,
    /// The splices in `log`.
    logged: usize,
    /// How many times the highlights were taken from a report or dropped, ever, so that an
    /// undo staged meanwhile takes them too.
    changes: u64,
    /// A language server follows the buffer, so the log is kept whatever its mode or size, as
    /// the host says (ADR 0138).
    followed: bool,
    /// The first revision the syntax worker may map from: a reload is kept in the log for a
    /// server, but the worker parses from nothing after one (ADR 0111).
    syntax_floor: u64,
}

/// Highlighting followed a slice at a time on a copy, as an undo staged over several turns
/// follows it (ADR 0119).
#[derive(Debug)]
pub(super) struct FollowedHighlighting {
    highlights: Option<Highlights>,
    defuns: Option<Defuns>,
    /// The slices' batches composed, or `None` once they do not compose or pass
    /// [`LOG_SPLICES`] (`too_large`).
    batch: Option<Vec<Splice>>,
    too_large: bool,
    /// The buffer's count of changes as it began.
    changes: u64,
}

impl FollowedHighlighting {
    /// How many splices the log's batch holds, which each batch more is composed with.
    pub(super) fn composed(&self) -> usize {
        self.batch.as_ref().map_or(0, Vec::len)
    }

    /// Maps the copy through one more batch of edits, and composes it into the log's batch.
    pub(super) fn follow(&mut self, step: &[OffsetEdit]) {
        let step: Vec<Splice> = step.iter().map(splice_of).collect();
        if let Some(highlights) = &mut self.highlights {
            highlights.splice(&step);
        }
        if let Some(defuns) = &mut self.defuns {
            defuns.splice(&step);
        }
        if self.too_large {
            return;
        }
        self.batch = self.batch.take().and_then(|batch| compose(&batch, &step));
        if self
            .batch
            .as_ref()
            .is_some_and(|batch| batch.len() > LOG_SPLICES)
        {
            (self.batch, self.too_large) = (None, true);
        }
    }

    /// What it all does to `now`, the buffer's highlighting, to commit, if the buffer can be
    /// highlighted afterwards (`keep`). Highlights a report brought meanwhile are taken too,
    /// mapped through the batch; past the log, the copy stays, as when the report comes after.
    pub(super) fn staged(self, now: &Highlighting, keep: Keep) -> StagedHighlighting {
        if !keep.log {
            return StagedHighlighting {
                batch: None,
                highlights: None,
                defuns: None,
            };
        }
        let (highlights, defuns) = if !keep.highlights {
            (None, None)
        } else if now.changes == self.changes {
            (self.highlights, self.defuns)
        } else {
            match (&now.highlights, &self.batch) {
                (None, _) => (None, None),
                (Some(highlights), Some(batch)) => {
                    let mut highlights = highlights.clone();
                    highlights.splice(batch);
                    let defuns = now.defuns.clone().map(|mut defuns| {
                        defuns.splice(batch);
                        defuns
                    });
                    (Some(highlights), defuns)
                }
                (Some(_), None) => (self.highlights, self.defuns),
            }
        };
        let kept = self.batch.is_some() || self.too_large;
        StagedHighlighting {
            highlights: highlights.filter(|_| kept),
            defuns: defuns.filter(|_| kept),
            batch: self.batch,
        }
    }
}

/// What a buffer keeps through an edit: its highlights, which a buffer that can be highlighted
/// keeps, and its log, which such a buffer and one a server follows keep. A buffer that keeps
/// highlights keeps a log.
#[derive(Clone, Copy, Debug)]
pub(super) struct Keep {
    highlights: bool,
    log: bool,
}

/// What an edit, an undo or a redo made on clones does to highlighting, to commit with it.
#[derive(Debug)]
pub(crate) struct StagedHighlighting {
    /// The edit's batch, or `None` to keep no log: the buffer cannot be highlighted, or the
    /// steps did not compose.
    batch: Option<Vec<Splice>>,
    highlights: Option<Highlights>,
    defuns: Option<Defuns>,
}

impl StagedHighlighting {
    /// The edit's batch, if the log keeps it, for what else follows the edit.
    pub(super) fn batch(&self) -> Option<&[Splice]> {
        self.batch.as_deref()
    }
}

impl Highlighting {
    /// Maps the highlights through `steps`, batch by batch as they applied, on a clone, if the
    /// buffer can be highlighted afterwards (`keep`). Steps that do not compose leave no batch,
    /// and no highlights. A batch past [`LOG_SPLICES`], which the log could not hold, stops
    /// composing and leaves no batch, but the highlights follow it.
    fn stage(&self, steps: &[Vec<OffsetEdit>], keep: Keep) -> StagedHighlighting {
        let mut followed = self.follow(keep);
        if keep.log {
            steps.iter().for_each(|step| followed.follow(step));
        }
        followed.staged(self, keep)
    }

    /// A copy to follow edits on, slice by slice: the highlights if the buffer can be
    /// highlighted, and the batch if it keeps a log (`may`).
    fn follow(&self, may: Keep) -> FollowedHighlighting {
        FollowedHighlighting {
            highlights: self.highlights.clone().filter(|_| may.highlights),
            defuns: self.defuns.clone().filter(|_| may.highlights),
            batch: may.log.then(Vec::new),
            too_large: false,
            changes: self.changes,
        }
    }

    /// Puts a staged change in, as the content becomes `revision`, and returns the highlights it
    /// replaced, for the caller to free. Moves only, and cannot panic.
    pub(super) fn commit(
        &mut self,
        revision: u64,
        staged: StagedHighlighting,
    ) -> Option<Highlights> {
        let old = std::mem::replace(&mut self.highlights, staged.highlights);
        self.defuns = staged.defuns;
        let Some(batch) = staged.batch else {
            self.forget_log();
            return old;
        };
        self.logged += batch.len();
        self.log.push_back((revision, batch));
        while self.log.len() > LOG_REVISIONS || self.logged > LOG_SPLICES {
            let Some((_, oldest)) = self.log.pop_front() else {
                break;
            };
            self.logged -= oldest.len();
        }
        old
    }

    /// Drops the highlights and the log, as for a buffer that can no longer be highlighted.
    pub(super) fn forget(&mut self) {
        self.highlights = None;
        self.defuns = None;
        self.changes += 1;
        self.forget_log();
    }

    /// Drops the log, so that no report or job from before now is followed.
    pub(super) fn forget_log(&mut self) {
        self.log.clear();
        self.logged = 0;
    }

    /// The batch from `revision` to `now`, or `None` if the log no longer reaches it.
    pub(super) fn since(&self, revision: u64, now: u64) -> Option<Vec<Splice>> {
        if revision == now {
            return Some(Vec::new());
        }
        let first = self
            .log
            .iter()
            .position(|(made, _)| *made == revision + 1)?;
        // One batch, as after each command: copied, not composed.
        if first + 1 == self.log.len() {
            return Some(self.log[first].1.clone());
        }
        self.log
            .range(first..)
            .try_fold(Vec::new(), |batch, (_, next)| compose(&batch, next))
    }
}

pub(super) fn splice_of(edit: &OffsetEdit) -> Splice {
    Splice {
        start: edit.start,
        old_len: edit.old_len,
        new_len: edit.new_len,
    }
}

impl Buffer {
    /// Whether the syntax worker may have the buffer now: as [`Self::highlightable`] says of
    /// its text as it is. A buffer that may hold secrets never may, nor one still unjudged.
    pub fn can_highlight(&self) -> bool {
        self.highlightable(self.text.len())
    }

    /// Whether the buffer can be highlighted with a text of `len` bytes: a language mode, not an
    /// internal buffer, no larger than [`Self::most_highlighted`], and not one that may hold
    /// secrets, which is never parsed (ADR 0111). Any other keeps no highlights and no log.
    fn highlightable(&self, len: usize) -> bool {
        self.may_highlight() && len <= self.most_highlighted()
    }

    /// The largest text highlighted in the buffer's mode: [`MAX_MARKDOWN_BYTES`] in Markdown's
    /// modes, [`MAX_BYTES`] in the others (ADR 0111, as amended 2026-12-18).
    fn most_highlighted(&self) -> usize {
        match self.mode {
            Mode::Markdown | Mode::Plan => MAX_MARKDOWN_BYTES,
            _ => MAX_BYTES,
        }
    }

    /// Whether the buffer can be highlighted at some length: a language mode, not an internal
    /// buffer unless made to be highlighted as its mode says, as a server's description at
    /// point (ADR 0138) and a review's side (ADR 0122) are, and not one that may hold secrets.
    fn may_highlight(&self) -> bool {
        // The host highlights a commit's message, with no parser (ADR 0127). Org's is an engine with
        // no grammar (ADR 0228); LaTeX (ADR 0138) and Python (ADR 0347) have none yet.
        let language = match self.mode {
            Mode::Rust
            | Mode::Markdown
            | Mode::Toml
            | Mode::Go
            | Mode::TypeScript
            | Mode::Tsx
            | Mode::JavaScript
            | Mode::Html
            | Mode::Css
            | Mode::Json
            | Mode::Yaml
            | Mode::C
            | Mode::Cpp
            | Mode::Ruby
            | Mode::Bash
            | Mode::EmacsLisp
            | Mode::Lua
            | Mode::Dart
            | Mode::Swift
            | Mode::GitCommit
            | Mode::Plan
            | Mode::Org
            | Mode::Diff => true,
            Mode::Fundamental
            | Mode::Latex
            | Mode::Python
            | Mode::CopyList
            | Mode::CopyView
            | Mode::Brief
            | Mode::Composer
            | Mode::Worktrees
            | Mode::SpacePulls
            | Mode::SpaceFinish
            | Mode::SpaceDelete
            | Mode::SessionHosts
            | Mode::PdfOutline
            | Mode::PdfOccur
            | Mode::Help
            | Mode::Review
            | Mode::ReviewFiles
            | Mode::ReviewCommits
            | Mode::Terminal
            | Mode::TerminalCopy
            | Mode::Page
            | Mode::PageText
            | Mode::Directory
            | Mode::GitStatus
            | Mode::GitGraph
            | Mode::GitBlame
            | Mode::GitPr
            | Mode::GitPrList
            | Mode::GitPrMessage
            | Mode::GitIssueList
            | Mode::GitIssue
            | Mode::ReviewMessage
            | Mode::GitLog
            | Mode::ShellOutput
            | Mode::FlutterLog
            | Mode::Jejeje
            | Mode::Usage
            | Mode::SideQuestion
            | Mode::PageList
            | Mode::Tangle
            | Mode::Image(_)
            | Mode::Pdf
            | Mode::Conversation
            | Mode::RenamePreview
            | Mode::SessionMove
            | Mode::NativeSession
            | Mode::Card
            | Mode::Request
            | Mode::Questions
            | Mode::Answer
            | Mode::Todo
            | Mode::Enghi
            | Mode::GitDiscarded
            | Mode::Sessions => false,
        };
        language && (!self.internal || self.highlights_as_mode) && !self.is_secret()
    }

    /// Whether its host-made highlights follow an edit or an undo, though it is never parsed: a
    /// listing whose names are being edited (ADR 0134, "Editing names").
    fn faces_follow_edits(&self) -> bool {
        self.fields.is_some() && self.generated()
    }

    /// What a buffer of `len` bytes keeps through an edit.
    fn keeps(&self, len: usize) -> Keep {
        // A listing being edited keeps a log too, which its faces follow by.
        let highlights = self.highlightable(len) || self.faces_follow_edits();
        Keep {
            highlights,
            log: highlights || self.followed_now(),
        }
    }

    /// Whether a server follows it now: one never follows a buffer that may hold secrets, nor
    /// an internal one.
    pub(super) fn followed_now(&self) -> bool {
        self.highlighting.followed && !self.internal && !self.is_secret()
    }

    /// A copy of the highlighting to follow an undo staged over several turns (ADR 0119).
    pub(super) fn follow_highlighting(&self) -> FollowedHighlighting {
        let highlights = self.may_highlight() || self.faces_follow_edits();
        self.highlighting.follow(Keep {
            highlights,
            log: highlights || self.followed_now(),
        })
    }

    /// What a crossing that followed `followed` and leaves `len` bytes does to highlighting.
    pub(super) fn stage_followed(
        &self,
        followed: FollowedHighlighting,
        len: usize,
    ) -> StagedHighlighting {
        followed.staged(&self.highlighting, self.keeps(len))
    }

    /// What an edit's steps, which leave `len` bytes, do to highlighting, made on clones while
    /// the edit is staged.
    pub(super) fn stage_highlighting(
        &self,
        steps: &[Vec<OffsetEdit>],
        len: usize,
    ) -> StagedHighlighting {
        self.highlighting.stage(steps, self.keeps(len))
    }

    /// Drops the highlights and the log if the buffer can no longer be highlighted, after its
    /// verdict, its mode or its text changed otherwise than by an edit.
    pub(super) fn recheck_highlighting(&mut self) {
        if !self.followed_now() {
            // No server follows it, or it may hold secrets now: its diagnostics go (ADR 0138).
            self.diagnosed = None;
        }
        let keep = self.keeps(self.text.len());
        if !keep.log {
            self.highlighting.forget();
        } else if !keep.highlights && self.highlighting.highlights.is_some() {
            self.highlighting.highlights = None;
            self.highlighting.defuns = None;
            self.highlighting.changes += 1;
        }
    }

    /// A reload came in as `revision`: no report or job from before it is mapped for the syntax
    /// worker, which parses from nothing (ADR 0111); a server that follows the buffer still
    /// gets the reload's batch.
    pub(super) fn reloaded_highlighting(&mut self, revision: u64) {
        if self.followed_now() {
            self.highlighting.syntax_floor = revision;
        } else {
            self.highlighting.forget_log();
        }
    }

    /// Keeps the log of edits for a language server that follows the buffer, or stops, as the
    /// host says (ADR 0138). A buffer that may hold secrets, or an internal one, keeps none for
    /// it whatever this says.
    pub fn set_followed(&mut self, followed: bool) {
        self.highlighting.followed = followed;
        self.recheck_highlighting();
    }

    /// One batch that takes the text at `revision` to the text now, for a server that follows
    /// the buffer, or `None` if the log no longer reaches it, or the buffer keeps none: then the
    /// whole text goes. As [`Buffer::splices_since`], with no limit of its own on the size.
    pub fn edits_since(&self, revision: u64) -> Option<Vec<Splice>> {
        if !self.keeps(self.text.len()).log {
            return None;
        }
        self.highlighting.since(revision, self.revision)
    }

    /// What the text is, run by run, as the syntax worker last reported and the edits since
    /// guessed, or `None` if the buffer is not highlighted (ADR 0111).
    pub fn highlights(&self) -> Option<&Highlights> {
        // A buffer that may hold secrets is never parsed, and shows none it may have had.
        self.highlighting
            .highlights
            .as_ref()
            .filter(|_| !self.is_secret())
    }

    /// Takes highlights the worker made for `revision`, mapped through the edits since. Returns
    /// false, and keeps what it had, if the buffer cannot be highlighted, the log no longer
    /// reaches that revision, or the highlights do not cover the text.
    pub fn take_highlights(&mut self, revision: u64, mut highlights: Highlights) -> bool {
        if !self.highlightable(self.text.len()) {
            return false;
        }
        if revision < self.highlighting.syntax_floor {
            return false;
        }
        let Some(batch) = self.highlighting.since(revision, self.revision) else {
            return false;
        };
        highlights.splice(&batch);
        if highlights.len() != self.text.len() {
            return false;
        }
        self.highlighting.highlights = Some(highlights);
        self.highlighting.changes += 1;
        true
    }

    /// The defuns of the worker's last done report, mapped through the edits since, or `None`
    /// if there are none to read: a buffer that may hold secrets is never parsed, and shows
    /// none it may have had (ADR 0190, step 7).
    pub fn defuns(&self) -> Option<&Defuns> {
        self.highlighting
            .defuns
            .as_ref()
            .filter(|_| !self.is_secret() && self.highlighting.highlights.is_some())
    }

    /// Takes the defuns of the worker's done report for `revision`, mapped through the edits
    /// since, as [`Self::take_highlights`] takes its highlights. Returns false, and keeps what
    /// it had, if the buffer cannot be highlighted or the log no longer reaches that revision.
    pub fn take_defuns(&mut self, revision: u64, mut defuns: Defuns) -> bool {
        if !self.highlightable(self.text.len()) || revision < self.highlighting.syntax_floor {
            return false;
        }
        let Some(batch) = self.highlighting.since(revision, self.revision) else {
            return false;
        };
        defuns.splice(&batch);
        self.highlighting.defuns = Some(defuns);
        // An undo staged meanwhile maps these, not its own copy.
        self.highlighting.changes += 1;
        true
    }

    /// Whether it keeps highlights or a log at all, whatever it shows.
    #[cfg(test)]
    pub(crate) fn keeps_highlighting(&self) -> bool {
        self.highlighting.highlights.is_some()
            || self.highlighting.defuns.is_some()
            || !self.highlighting.log.is_empty()
    }

    /// Shows `highlights`, which a host built with the text of a buffer it generates, as a
    /// review's (ADR 0122) or `*Spaces*`' (ADR 0131), in place of a worker's. Nothing changes when they do not cover the
    /// text, or for a buffer of the person's: then they come back. The highlights before are
    /// dropped here; [`Buffer::take_generated_highlights`] takes them first.
    pub(crate) fn set_generated_highlights(
        &mut self,
        highlights: Highlights,
    ) -> Option<Highlights> {
        if !self.generated() || highlights.len() != self.text.len() {
            return Some(highlights);
        }
        self.highlighting.highlights = Some(highlights);
        self.highlighting.changes += 1;
        None
    }

    /// Takes a generated buffer's highlights out, for the host to free off the UI thread
    /// (ADR 0122). `None` for a buffer of the person's, whose highlights stay.
    pub(crate) fn take_generated_highlights(&mut self) -> Option<Highlights> {
        if !self.generated() {
            return None;
        }
        let taken = self.highlighting.highlights.take();
        self.highlighting.changes += 1;
        taken
    }

    /// Whether the host generates this buffer's text and highlights: a review, or, of the internal
    /// ones, `*Spaces*`, a directory's listing (ADR 0134), a git status (ADR 0127), a native
    /// session's conversation and what is docked under it but its composer (ADR 0165), a
    /// terminal's copy (ADR 0203), a web page's text (ADR 0206, B4c), a PDF's occur list (ADR
    /// 0231, step 6c), a space's pull requests (ADR 0243), a Flutter app's log (ADR 0343) or a
    /// server's description (ADR 0138); or a web page's buffer (ADR 0206).
    fn generated(&self) -> bool {
        if self.page || self.described {
            return true;
        }
        matches!(self.mode, Mode::Review | Mode::ReviewFiles)
            || (matches!(
                self.mode,
                Mode::Sessions
                    | Mode::NativeSession
                    | Mode::Card
                    | Mode::Request
                    | Mode::Questions
                    | Mode::Todo
                    | Mode::Enghi
                    | Mode::Directory
                    | Mode::GitStatus
                    | Mode::GitGraph
                    | Mode::GitBlame
                    | Mode::GitPr
                    | Mode::GitPrList
                    | Mode::GitIssueList
                    | Mode::GitIssue
                    | Mode::Jejeje
                    | Mode::Usage
                    | Mode::SideQuestion
                    | Mode::PageList
                    | Mode::Tangle
                    | Mode::TerminalCopy
                    | Mode::PageText
                    | Mode::PdfOccur
                    | Mode::SpacePulls
                    | Mode::FlutterLog
            ) && self.internal)
    }

    /// Stops showing highlights, as when highlighting is turned off.
    pub fn drop_highlights(&mut self) {
        self.highlighting.highlights = None;
        self.highlighting.defuns = None;
        self.highlighting.changes += 1;
    }

    /// One batch that takes the text at `revision` to the text now, for the worker's parse, or
    /// `None` if the log no longer reaches it, the buffer cannot be highlighted, or a load or a
    /// reload came since, so that the worker must parse from nothing.
    pub fn splices_since(&self, revision: u64) -> Option<Vec<Splice>> {
        if !self.highlightable(self.text.len()) || revision < self.highlighting.syntax_floor {
            return None;
        }
        self.highlighting.since(revision, self.revision)
    }
}

#[cfg(test)]
mod tests;
