//! `worktree-remove` (ADR 0121): the worktree to remove, its checks on a job, the question
//! that names what git ignores there, and its branch if that is not merged with the sessions
//! ready for review the removal stops (ADR 0220), and the removal, never with `--force`, which
//! keeps the branch. The person's `y` runs every check again, in the job that removes it; once they hold,
//! the worktree's idle sessions are stopped before git removes it, and once it has, the space
//! that held it forgets it (ADR 0136) and its sessions are archived.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::path::{Path, PathBuf};

use oso_core::project::ProjectId;

use super::super::super::App;
use super::{QUESTION_NAMES, Removing, hosted_state, settled};
use crate::git::printable;
use crate::sessions::worker::SessionKey;
use crate::sessions::worktree::checks::{self, Check};
use crate::sessions::worktree::jobs::{Asked, Checked, Go};
use crate::sessions::worktree::list;

impl App {
    /// `worktree-remove`: the worktree at `path`, else the row at point in `*Worktrees*`, else
    /// the selected buffer's project, checked on a job first.
    pub(super) fn remove_worktree(&mut self, path: Option<PathBuf>) {
        let target = match path {
            Some(path) => self.project_here().map(|project| (project, path)),
            None => self.worktree_at_point(),
        };
        let (project, path, trust) = match target
            .and_then(|(project, path)| Ok((project, path, self.trust_for(project)?)))
        {
            Ok(target) => target,
            Err(why) => return self.editor.message(why),
        };
        let token = self.worktree_token();
        let snapshot = self.worktree_snapshot();
        self.worktree_jobs()
            .check(token, trust, path.clone(), snapshot);
        self.editor.message(format!(
            "Checking worktree {}…",
            printable(&path.display().to_string(), 200)
        ));
        self.hosting.worktrees.removing = Some(Removing {
            token,
            project,
            path,
            checked: None,
        });
    }

    /// The row at point when `*Worktrees*` is the selected buffer: its project, and the
    /// worktree on that line if there is one.
    pub(super) fn row_at_point(&self) -> Option<(ProjectId, Option<PathBuf>)> {
        let (current, buffer) = (self.editor.window().buffer(), self.editor.current().1);
        let list = (self.hosting.worktrees.list.as_ref()).filter(|l| l.buffer == current)?;
        let cursor = self.editor.window().selections.primary().cursor;
        let line = buffer.text().offset_to_point(cursor).row;
        let row = list::row_at(&list.shown, line).map(Path::to_path_buf);
        Some((list.project, row))
    }

    /// The worktree `worktree-remove` takes with no path given.
    pub(super) fn worktree_at_point(&self) -> Result<(ProjectId, PathBuf), String> {
        if let Some((project, row)) = self.row_at_point() {
            return row
                .map(|path| (project, path))
                .ok_or_else(|| "No worktree on this line".to_owned());
        }
        let project = self.project_here()?;
        let root = self
            .editor
            .project(project)
            .map(|found| found.root().to_owned())
            .ok_or("This buffer's project is gone")?;
        Ok((project, root))
    }

    pub(super) fn worktree_checked(
        &mut self,
        token: u64,
        path: &Path,
        result: Result<Checked, Check>,
    ) {
        if self
            .hosting
            .worktrees
            .removing
            .as_ref()
            .is_none_or(|r| r.token != token)
        {
            return;
        }
        let shown = printable(&path.display().to_string(), 200);
        // What the UI holds is looked at again now, as it may have changed during the checks.
        let checked = result.and_then(|checked| match checks::held_refusal(&self.held_at(path)) {
            Some(check) => Err(check),
            None => Ok(checked),
        });
        let checked = match checked {
            Ok(checked) => checked,
            Err(check) => {
                self.hosting.worktrees.removing = None;
                return self
                    .editor
                    .message(format!("Worktree {shown} kept: {}", check.why()));
            }
        };
        let question = question(&shown, &checked);
        if let Some(removing) = self.hosting.worktrees.removing.as_mut() {
            removing.checked = Some(checked);
        }
        if let Err(e) = self.editor.ask(question, "worktree-remove-confirmed") {
            self.hosting.worktrees.removing = None;
            self.editor.message(e.to_string());
        }
    }

    /// The person's `y`: the worktree is removed by a job that runs every check again first,
    /// if nothing changed that the UI holds.
    pub(super) fn remove_confirmed(&mut self) {
        let Some(removing) = self.hosting.worktrees.removing.take() else {
            return self.editor.message("No worktree waits to be removed");
        };
        let Some(asked) = removing.checked.as_ref().map(|checked| Asked::Named {
            ignored: checked.ignored.len(),
            unmerged: checked.unmerged.clone(),
        }) else {
            return self
                .editor
                .message("The worktree's checks have not finished");
        };
        let shown = printable(&removing.path.display().to_string(), 200);
        if let Some(check) = checks::held_refusal(&self.held_at(&removing.path)) {
            return self
                .editor
                .message(format!("Worktree {shown} kept: {}", check.why()));
        }
        let trust = match self.trust_for(removing.project) {
            Ok(trust) => trust,
            Err(why) => return self.editor.message(why),
        };
        let token = self.worktree_token();
        let snapshot = self.worktree_snapshot();
        self.worktree_jobs()
            .remove(token, trust, removing.path.clone(), snapshot, asked);
        self.editor.message(format!("Removing worktree {shown}…"));
        self.hosting.worktrees.removing = Some(Removing { token, ..removing });
    }

    /// The checks held again in the job that removes the worktree: what the UI holds is looked
    /// at once more, then its idle sessions are stopped before the job goes on. Not saying
    /// [`Go`] calls the removal off.
    pub(super) fn worktree_clear(&mut self, token: u64, path: &Path, go: Go) {
        if self
            .hosting
            .worktrees
            .removing
            .as_ref()
            .is_none_or(|r| r.token != token)
        {
            return;
        }
        // A removal stopped meanwhile clears nothing: its job ends saying so.
        if self.removal_was_stopped(token) {
            return;
        }
        let asked = (self.hosting.worktrees.removing.as_ref())
            .and_then(|removing| removing.checked.as_ref())
            .and_then(|checked| checked.unmerged.as_ref());
        if let Err(why) = super::super::tools::held_still(&self.held_at(path), asked) {
            self.hosting.worktrees.removing = None;
            let shown = printable(&path.display().to_string(), 200);
            return self.editor.message(format!("Worktree {shown} kept: {why}"));
        }
        self.stop_idle_sessions_in(path);
        go.proceed();
    }

    /// Forgets the worktree at `path`, which git removed, in the space that held it (ADR
    /// 0136): the space stays, with its tree. Its sessions are archived, of every space, those
    /// the removal hung up among them, so that none is shown under the repository's main
    /// checkout, which holds the path now (ADR 0121, "Removal archives its sessions"); their
    /// images go. Gives how many were archived.
    pub(in crate::app) fn forget_removed_worktree(&mut self, path: &Path) -> usize {
        let now = crate::sessions::spaces::stored::now_ms();
        self.watch.spaces_mut().forget_worktree(path, now);
        let watch = &self.watch;
        let archived = (self.hosting.table).archive_under(path, |key| watch.is_hung_up(key));
        let count = archived.len();
        for id in archived {
            let key = (self.hosting.table.iter())
                .find(|s| s.id == id)
                .map(|s| s.key);
            if let Some(key) = key {
                self.archived_buffers_close(key);
            }
            self.drop_session_images(id);
        }
        if count > 0 {
            self.remember_sessions();
        }
        self.request_redraw();
        count
    }

    /// Stops the [`settled`] hosted sessions in the worktree at `path`, which check 4 let through, as
    /// `session-stop` stops one that is not busy: a hang-up oso made, so that each becomes
    /// stopped, not failed, and keeps its buffer, read-only. The job goes on without waiting
    /// for their processes to end.
    pub(in crate::app) fn stop_idle_sessions_in(&mut self, path: &Path) {
        let idle: Vec<SessionKey> = self
            .hosting
            .table
            .all()
            .iter()
            .filter(|session| session.runs() && session.directory.starts_with(path))
            .filter(|session| settled(hosted_state(session, &self.watch)))
            .map(|session| session.key)
            .collect();
        for key in idle {
            self.hang_up_session(key);
        }
    }

    pub(super) fn worktree_removed(
        &mut self,
        token: u64,
        path: &Path,
        result: Result<Vec<PathBuf>, String>,
    ) {
        let shown = printable(&path.display().to_string(), 200);
        if self
            .hosting
            .worktrees
            .removing
            .as_ref()
            .is_none_or(|r| r.token != token)
        {
            // An earlier removal, whose git ran on while the person went on to another: what
            // it removed is still forgotten, and how it ended said.
            match result {
                Ok(_) => {
                    let archived = self.forget_removed_worktree(path);
                    self.editor.message(format!(
                        "Removed worktree {shown}; its branch is kept{}",
                        archived_note(archived)
                    ));
                }
                Err(why) => self.editor.message(format!("Worktree {shown} kept: {why}")),
            }
            return self.relist_if_shown();
        }
        self.hosting.worktrees.removing = None;
        match result {
            Ok(_) => {
                let archived = self.forget_removed_worktree(path);
                self.editor.message(format!(
                    "Removed worktree {shown}; its branch is kept{}",
                    archived_note(archived)
                ));
            }
            Err(why) => self.editor.message(format!("Worktree {shown} kept: {why}")),
        }
        self.relist_if_shown();
    }

    /// Lists the worktrees again if `*Worktrees*` is the selected buffer, as a removal ended:
    /// its row no longer says "removing…".
    pub(in crate::app) fn relist_if_shown(&mut self) {
        let listing = self.hosting.worktrees.list.as_ref().map(|l| l.buffer);
        if listing == Some(self.editor.window().buffer()) {
            self.list_worktrees();
        }
    }
}

/// What a removal's echo adds for the `count` sessions it archived: nothing for none.
pub(in crate::app) fn archived_note(count: usize) -> String {
    if count == 0 {
        return String::new();
    }
    let counted = sessions_counted(count);
    format!("; {counted} in it archived")
}

/// `count` sessions, in words: "1 session", "3 sessions".
pub(in crate::app) fn sessions_counted(count: usize) -> String {
    if count == 1 {
        "1 session".to_owned()
    } else {
        format!("{count} sessions")
    }
}

/// The removal's question for the worktree shown as `shown`, naming its branch if that is not
/// merged, with the sessions ready for review it stops (ADR 0220), and what git ignores there.
fn question(shown: &str, checked: &Checked) -> String {
    let ignored = &checked.ignored;
    let names: Vec<String> = ignored
        .iter()
        .take(QUESTION_NAMES)
        .map(|name| printable(&name.display().to_string(), 60))
        .collect();
    let deletes = match ignored.len() {
        0 => String::new(),
        n if n > QUESTION_NAMES => format!(
            " It also deletes what git ignores there: {} and {} more.",
            names.join(", "),
            n - QUESTION_NAMES
        ),
        _ => format!(
            " It also deletes what git ignores there: {}.",
            names.join(", ")
        ),
    };
    match &checked.unmerged {
        Some(unmerged) => format!(
            "{}. Keep the branch and remove worktree {shown}?{deletes}",
            unmerged.said()
        ),
        None => format!("Remove worktree {shown}? Its branch is kept.{deletes}"),
    }
}
