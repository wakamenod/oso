//! A space's finish carried out (ADR 0275, section 4), in the ADR's order, once the person
//! said `y` to its one question: the space's sessions stopped, the busy ones the question named
//! among them (the author's Q-b answer), and archived; then, once they ended, each worktree
//! marked `x` removed by the job every removal uses, its checks run again there, one that
//! changed kept and said; then the space closed, unless a session the plan kept still runs.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_core::project::ProjectId;

use super::super::printable;
use crate::app::App;
use crate::sessions::spaces::finish::Verdict;
use crate::sessions::tools::close::pages_said;
use crate::sessions::worker::SessionKey;
use crate::sessions::worktree::checks::{Check, Unmerged};
use crate::sessions::worktree::jobs::{Asked, Checked, Go, Report};

/// How long a finish waits for the sessions it stopped to end before it removes worktrees:
/// a removal's own checks refuse one that still runs.
const STOPPING: Duration = Duration::from_secs(10);

/// Where a finish is.
#[derive(Debug)]
pub(in crate::app) enum Phase {
    /// Its listings run.
    Reading,
    /// Its plan is shown.
    Ready,
    /// Its question is open.
    Asked,
    /// The sessions it stopped are ending; then the worktrees in `queue` are removed.
    Stopping {
        keys: Vec<SessionKey>,
        until: Instant,
        queue: VecDeque<Removal>,
    },
    /// Its worktrees are being removed, one at a time: the one whose job runs, and the rest.
    Removing {
        token: Option<u64>,
        /// The branch not landed the running removal agreed to, if any.
        agreed: Option<Unmerged>,
        queue: VecDeque<Removal>,
        done: Done,
    },
}

impl Phase {
    /// Whether the finish is being carried out.
    pub(in crate::app) fn runs(&self) -> bool {
        matches!(self, Self::Stopping { .. } | Self::Removing { .. })
    }
}

/// A worktree to remove, its project, and how many names git ignores there the plan showed.
#[derive(Debug)]
pub(in crate::app) struct Removal {
    path: PathBuf,
    project: ProjectId,
    ignored: usize,
    /// Its branch, not landed, when the person marked it (ADR 0220's agreement).
    unmerged: Option<Unmerged>,
}

/// What the removals did.
#[derive(Debug, Default)]
pub(in crate::app) struct Done {
    removed: usize,
    kept: Vec<(PathBuf, String)>,
}

impl App {
    /// `x` or `y` in the plan: its one question, once it is read.
    pub(in crate::app) fn finish_go(&mut self) {
        let Some(finishing) = &self.hosting.spaces.finish else {
            return self.editor.message("No finish to carry out".to_owned());
        };
        let question = match (&finishing.phase, &finishing.plan) {
            (Phase::Reading, _) | (_, None) => {
                return self
                    .editor
                    .message("The plan is still being read".to_owned());
            }
            (phase, _) if phase.runs() => {
                return self.editor.message("The finish is under way".to_owned());
            }
            (_, Some(plan)) => plan.question(),
        };
        match self.ask_confirm(question) {
            Ok(_) => {
                if let Some(finishing) = self.hosting.spaces.finish.as_mut() {
                    finishing.phase = Phase::Asked;
                }
            }
            Err(e) => self.editor.message(e.to_string()),
        }
    }

    /// Forgets a finish's open question, as another opens.
    pub(in crate::app) fn forget_finish_asked(&mut self) {
        if let Some(finishing) = self.hosting.spaces.finish.as_mut()
            && matches!(finishing.phase, Phase::Asked)
        {
            finishing.phase = Phase::Ready;
        }
    }

    /// `y` to a finish's question: its sessions are stopped and archived, then its worktrees
    /// removed once they ended. A session that became busy since the plan was read stops
    /// nothing: `g` reads it again. Whether the question was a finish's.
    pub(in crate::app) fn finish_confirmed(&mut self) -> bool {
        let Some(finishing) = self.hosting.spaces.finish.as_mut() else {
            return false;
        };
        if !matches!(finishing.phase, Phase::Asked) {
            return false;
        }
        finishing.phase = Phase::Ready;
        let (space, asked) = (finishing.space.clone(), finishing.busy.clone());
        let Some(at) = self.watch.spaces().find(&space).filter(|&at| {
            (self.watch.spaces().get(at)).is_some_and(|s| s.is_open() && !s.stored.permanent)
        }) else {
            self.editor
                .message("That space is no longer open to finish".to_owned());
            return true;
        };
        let (plan, busy) = self.finish_plan(at);
        if let Some(new) = busy.iter().find(|key| !asked.contains(key)) {
            let name =
                (self.hosting.table().get(*new)).map_or_else(String::new, |s| s.name.clone());
            self.editor.message(format!(
                "Session {} became busy since the plan was read: g reads it again",
                printable(&name)
            ));
            return true;
        }
        let kept: Vec<&str> = (plan.sessions.kept.iter())
            .map(|r| r.name.as_str())
            .collect();
        let stopping: Vec<SessionKey> = (self.hosting.table().iter())
            .filter(|s| s.runs() && !s.archived && self.space_of_session(s) == Some(at))
            .filter(|s| !kept.contains(&s.name.as_str()))
            .map(|s| s.key)
            .collect();
        for &key in &stopping {
            self.stop_quietly(key);
        }
        self.archive_space_sessions(at, &stopping);
        let queue = (plan.rows.iter())
            .filter(|row| row.removes())
            .filter_map(|row| {
                let finishing = self.hosting.spaces.finish.as_ref()?;
                let (looked, project) =
                    (finishing.looked.iter()).find(|(l, _)| l.listed.path == row.path)?;
                Some(Removal {
                    path: row.path.clone(),
                    project: *project,
                    ignored: row.ignored.len(),
                    // A marked row whose branch has not landed: the person agreed to it.
                    unmerged: (row.verdict != Verdict::Remove)
                        .then(|| looked.unmerged(&[]))
                        .flatten(),
                })
            })
            .collect();
        if let Some(finishing) = self.hosting.spaces.finish.as_mut() {
            finishing.plan = Some(plan);
            finishing.phase = Phase::Stopping {
                keys: stopping,
                until: Instant::now() + STOPPING,
                queue,
            };
        }
        self.wake_after(STOPPING);
        self.editor
            .message("Finishing: stopping its sessions\u{2026}".to_owned());
        self.sync_finish();
        true
    }

    /// After each event: once the sessions a finish stopped ended, or it waited long enough,
    /// its removals start.
    pub(in crate::app) fn sync_finish(&mut self) {
        let Some(finishing) = &self.hosting.spaces.finish else {
            return;
        };
        let Phase::Stopping { keys, until, .. } = &finishing.phase else {
            return;
        };
        let table = self.hosting.table();
        let ended = keys
            .iter()
            .all(|&key| table.get(key).is_none_or(|s| !s.runs()));
        if !ended && Instant::now() < *until {
            return;
        }
        if let Some(finishing) = self.hosting.spaces.finish.as_mut()
            && let Phase::Stopping { queue, .. } = &mut finishing.phase
        {
            let queue = std::mem::take(queue);
            finishing.phase = Phase::Removing {
                token: None,
                agreed: None,
                queue,
                done: Done::default(),
            };
        }
        self.next_finish_removal();
    }

    /// Starts the next removal, or closes the space once none is left.
    fn next_finish_removal(&mut self) {
        let next = match self.hosting.spaces.finish.as_mut().map(|f| &mut f.phase) {
            Some(Phase::Removing { queue, token, .. }) => {
                *token = None;
                queue.pop_front()
            }
            _ => return,
        };
        let Some(removal) = next else {
            return self.finish_close();
        };
        let trust = match self.trust_for(removal.project) {
            Ok(trust) => trust,
            Err(why) => {
                self.finish_kept(&removal.path, why);
                return self.next_finish_removal();
            }
        };
        let token = self.worktree_token();
        let snapshot = self.worktree_snapshot();
        let asked = Asked::Named {
            ignored: removal.ignored,
            unmerged: removal.unmerged.clone(),
        };
        (self.worktree_jobs()).remove(token, trust, removal.path.clone(), snapshot, asked);
        self.editor.message(format!(
            "Finishing: removing worktree {}\u{2026}",
            printable(&removal.path.display().to_string())
        ));
        if let Some(Phase::Removing {
            token: running,
            agreed,
            ..
        }) = self.hosting.spaces.finish.as_mut().map(|f| &mut f.phase)
        {
            *running = Some(token);
            *agreed = removal.unmerged;
        }
    }

    /// Takes a report of the finish's removal; gives back any other.
    pub(super) fn finish_removal_report(&mut self, report: Report) -> Option<Report> {
        let running = match self.hosting.spaces.finish.as_ref().map(|f| &f.phase) {
            Some(Phase::Removing { token, .. }) => *token,
            _ => None,
        };
        let ours = |token: u64| running == Some(token);
        match report {
            Report::Clear { token, path, go } if ours(token) => self.finish_clear(&path, go),
            Report::Checked {
                token,
                path,
                result,
            } if ours(token) => {
                self.finish_kept(&path, checked_why(result));
                self.next_finish_removal();
            }
            Report::Removed {
                token,
                path,
                result,
            } if ours(token) => {
                match result {
                    Ok(_) => {
                        self.forget_removed_worktree(&path);
                        if let Some(Phase::Removing { done, .. }) =
                            self.hosting.spaces.finish.as_mut().map(|f| &mut f.phase)
                        {
                            done.removed += 1;
                        }
                    }
                    Err(why) => self.finish_kept(&path, why),
                }
                self.next_finish_removal();
            }
            report => return Some(report),
        }
        None
    }

    /// A removal's checks held again in its job: what the UI holds is looked at once more, as
    /// the person's removal does, then the worktree's idle sessions are stopped and it goes on.
    fn finish_clear(&mut self, path: &Path, go: Go) {
        let agreed = match self.hosting.spaces.finish.as_ref().map(|f| &f.phase) {
            Some(Phase::Removing { agreed, .. }) => agreed.clone(),
            _ => None,
        };
        let held = self.held_at(path);
        if let Err(why) = crate::app::sessions::tools::held_still(&held, agreed.as_ref()) {
            self.finish_kept(path, why);
            return self.next_finish_removal();
        }
        self.stop_idle_sessions_in(path);
        go.proceed();
    }

    /// Notes the worktree at `path` kept by the finish, and why.
    fn finish_kept(&mut self, path: &Path, why: String) {
        if let Some(Phase::Removing { done, .. }) =
            self.hosting.spaces.finish.as_mut().map(|f| &mut f.phase)
        {
            done.kept.push((path.to_owned(), why));
        }
    }

    /// The last step: the space is closed, unless a session of it still runs, and what was
    /// done is said, in the plan's buffer and the echo area.
    fn finish_close(&mut self) {
        let Some(finishing) = self.hosting.spaces.finish.take() else {
            return;
        };
        let Phase::Removing { done, .. } = finishing.phase else {
            return;
        };
        let kept_rows = (finishing.plan.iter())
            .flat_map(|plan| plan.rows.iter())
            .filter(|row| !row.removes())
            .count();
        let mut said = format!("removed {}", counted(done.removed, "worktree"));
        let kept = kept_rows + done.kept.len();
        if kept > 0 {
            said.push_str(&format!(", kept {}", counted(kept, "worktree")));
        }
        let at = self.watch.spaces().find(&finishing.space);
        let running = at.and_then(|at| {
            (self.hosting.table().iter())
                .find(|s| s.runs() && !s.archived && self.space_of_session(s) == Some(at))
                .map(|s| s.name.clone())
        });
        let name = at.map(|at| self.space_label(at)).unwrap_or_default();
        let closed = match (at, running) {
            (Some(_), Some(session)) => format!(
                "; the space stays open, as session {} runs",
                printable(&session)
            ),
            (Some(at), None) => match self.archive_space(at, Vec::new(), false) {
                Some(pages) => format!("; the space is closed{}", pages_said(pages)),
                None => "; the space stays open: close it once no prompt is open".to_owned(),
            },
            (None, _) => String::new(),
        };
        let mut text = format!("Finished space {}: {said}{closed}.\n", printable(&name));
        for (path, why) in &done.kept {
            text.push_str(&format!(
                "  -  {}  kept: {}\n",
                printable(&path.display().to_string()),
                printable(why)
            ));
        }
        self.editor.set_internal_text(finishing.buffer, &text);
        self.editor.message(format!(
            "Space {} finished: {said}{closed}",
            printable(&name)
        ));
        self.sessions_touched();
        self.request_redraw();
    }
}

/// Why a removal's checks, run again, keep its worktree: the check that refused, or a question
/// the finish did not ask.
fn checked_why(result: Result<Checked, Check>) -> String {
    match result {
        Err(check) => check.why(),
        Ok(_) => "it changed since the plan: its branch is not known to have landed".to_owned(),
    }
}

/// `count` of `thing`, in words.
fn counted(count: usize, thing: &str) -> String {
    if count == 1 {
        format!("1 {thing}")
    } else {
        format!("{count} {thing}s")
    }
}
