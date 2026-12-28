//! What an apply's steps work on (ADR 0368): a list's changes, or what its last apply did, to be
//! taken back (step 8). Both change buffers one a turn, save them and write the list again.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - Taking back opens no file: only a buffer's undo has the text before.
//! - A buffer the apply opened, or saved, is left open as the apply left it.

use oso_core::buffer::BufferId;
use oso_core::editor::{
    Editor, ResultOutcome, ResultsApplied, ResultsApply, ResultsChanged, ResultsTakeBack,
};

use super::super::super::App;
use super::saving::Said;
use super::{Applying, Outcomes, Running, Stage};

#[derive(Clone)]
pub(super) enum Job {
    Apply(ResultsApply),
    TakeBack(ResultsTakeBack),
}

impl Job {
    /// The words it is told in.
    pub(super) fn words(&self) -> Said {
        match self {
            Self::Apply(apply) => Said::applied(apply.listed_file().is_some()),
            Self::TakeBack(_) => Said::TAKEN_BACK,
        }
    }

    /// The question before only some of the lines of `outcomes` go in, if so.
    pub(super) fn question(&self, outcomes: &Outcomes) -> Option<String> {
        question_of(outcomes, matches!(self, Self::TakeBack(_)))
    }

    /// Has the list take no typing: `false` if it changed since.
    pub(super) fn hold(&self, editor: &mut Editor) -> bool {
        match self {
            Self::Apply(apply) => editor.hold_results(apply),
            Self::TakeBack(back) => editor.hold_results_to_take_back(back),
        }
    }

    /// The list after it, for `oso-apply`.
    pub(super) fn finish(
        &self,
        outcomes: &[(usize, ResultOutcome)],
        changed: &[ResultsChanged],
    ) -> ResultsApplied {
        match self {
            Self::Apply(apply) => apply.finish(outcomes, changed),
            Self::TakeBack(back) => back.finish(outcomes, changed),
        }
    }

    pub(super) fn show(&self, editor: &mut Editor, applied: ResultsApplied) {
        match self {
            Self::Apply(apply) => editor.results_applied(apply, applied),
            Self::TakeBack(back) => editor.results_taken_back(back, applied),
        }
    }

    /// It failed, and the list is not written again.
    pub(super) fn release(&self, editor: &mut Editor) {
        match self {
            Self::Apply(apply) => editor.release_results(apply),
            Self::TakeBack(back) => editor.release_results_taken_back(back),
        }
    }
}

/// The question before a change of only some lines, or with `back` before taking some back.
pub(super) fn question_of(outcomes: &Outcomes, back: bool) -> Option<String> {
    let all = outcomes.len();
    let refused = (outcomes.iter())
        .filter(|(_, outcome)| outcome.refused().is_some())
        .count();
    let can = all - refused;
    let s = if can == 1 { "" } else { "s" };
    (refused > 0 && can > 0).then(|| {
        if back {
            format!(
                "{can} of {all} lines can be taken back, {refused} cannot: take the {can} line{s} back?"
            )
        } else {
            format!("{can} of {all} lines can be changed, {refused} cannot: apply the {can} line{s}?")
        }
    })
}

impl Applying {
    /// Why no apply or taking back begins now, if one runs.
    pub(super) fn busy(&self) -> Option<&'static str> {
        let running = self.running.as_ref()?;
        Some(match (&running.stage, &running.job) {
            (Stage::Asking(..), _) => "A question about the list's changes waits: answer it first",
            (_, Job::TakeBack(_)) => "Changes are being taken back already",
            (Stage::Saving(_), Job::Apply(_)) => "The changes are still being saved",
            (_, Job::Apply(_)) => "Changes are being applied already",
        })
    }
}

impl App {
    /// Takes back what the last apply of the list in `list` did, asking first if a file cannot be.
    pub(super) fn begin_taking_back(&mut self, list: BufferId) {
        self.request_redraw();
        if let Some(why) = self.applying.busy() {
            return self.editor.error(why);
        }
        if self.server_edit_waits() {
            return self
                .editor
                .error("A language server's edit waits: answer it first");
        }
        let back = match self.editor.results_to_take_back(list) {
            Ok(back) => back,
            Err(why) => return self.editor.error(why),
        };
        let placed = self.editor.judge_taking_back(&back);
        self.applying.begun += 1;
        self.applying.running = Some(Running {
            job: Job::TakeBack(back),
            outcomes: Outcomes::new(),
            opened: Vec::new(),
            stage: Stage::Placing,
        });
        self.applying_placed(placed, Outcomes::new());
    }
}
