//! A pull request's review opens on the worktree its head is checked out in (ADR 0321, A): every
//! person's open of one, from `review-start`'s `p`, the review menu's `p`, or `r` in a pull
//! request's buffer or list, looks for that worktree first, on `oso-review-head`, and opens
//! there; else on the project it was asked from, and the echo area says why.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here runs git or looks at
//! the disk: `gh` and git run on `oso-review-head`, and the worktree's project is found on the
//! detector's thread.
//!
//! - **One look at a time:** a newer open drops the one before, whose answer is then ignored.
//! - **A start's look** keeps the start's space: its answer is dropped once another space is in
//!   front. Its root is revoked as its project stops being trusted, as a review's is.
//! - **The worktree's project** must be the root the look named and trusted, as a buffer's would
//!   be (ADR 0114); else the review opens where it was asked.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use oso_core::editor::ScopeKind;
use oso_core::project::{ProjectId, same_place};

use super::super::{App, UserEvent};
use super::{ReviewEvent, state};
use crate::git::{Git, TrustedRoot, empty_hooks};
use crate::project::RootAnswer;
use crate::review::pr::HeadPlace;
use crate::sessions::spaces::SpaceId;

/// Why a pull request's review opened where its head is not checked out, after "its", as the
/// echo area says it once its reading names the pull request.
pub(super) const NOWHERE: &str = "head is checked out in no worktree here";
pub(super) const NOT_HELD: &str = "head is not in the worktree of its branch";
pub(super) const SEVERAL: &str = "head is in more than one worktree here";
pub(super) const FORK: &str = "head is a fork's";
pub(super) const NOT_TRUSTED: &str = "worktree is not trusted";
pub(super) const NOT_FOUND: &str = "worktree is no project oso finds";
pub(super) const NOT_LOOKED: &str = "worktree was not looked for: gh failed";

/// The looks for pull requests' heads, and why reviews opened where they did.
#[derive(Default)]
pub(in crate::app) struct Looking {
    /// Which look this is: answers of an earlier one are dropped.
    serial: u64,
    look: Option<Look>,
    /// The head's worktree's project being found.
    finding: Option<Finding>,
    /// Why the review of pull request `.1` in project `.0` opened where its head is not checked
    /// out, until its reading names the pull request.
    why: Vec<(ProjectId, u64, &'static str)>,
}

/// A look for pull request `number`'s head, from `project`.
struct Look {
    serial: u64,
    asked: Asked,
    /// The root the look runs git in, revoked as its project stops being trusted.
    root: TrustedRoot,
    stop: Arc<AtomicBool>,
}

/// What a look was asked: the pull request, the project it was asked from, and for a start in
/// a space, that space.
#[derive(Clone)]
struct Asked {
    project: ProjectId,
    number: u64,
    space: Option<SpaceId>,
}

/// The project of the worktree at `root`, being found.
struct Finding {
    root: PathBuf,
    asked: Asked,
}

/// What `oso-review-head` found of a pull request's head: where it is, or that `gh` or git
/// failed.
#[derive(Debug)]
pub(crate) struct HeadFound {
    serial: u64,
    place: Option<HeadPlace>,
}

impl App {
    /// Opens the review of pull request `number` asked from `project`, once its head's worktree
    /// is looked for; `space` is the space in front of a start that asked. With no trusted root
    /// to look from, or no thread, it opens as asked at once.
    pub(in crate::app) fn open_pull_request(
        &mut self,
        project: ProjectId,
        number: u64,
        space: Option<SpaceId>,
    ) {
        let revision = Some(number.to_string());
        let (Some(root), Some(state)) = (TrustedRoot::of(&self.editor, project), state()) else {
            return self.open_review(project, ScopeKind::PullRequest, revision);
        };
        self.stop_head_look();
        let looking = &mut self.reviews.looking;
        looking.finding = None;
        looking.serial += 1;
        let serial = looking.serial;
        let stop = Arc::new(AtomicBool::new(false));
        let waker = self.waker.clone();
        let (stopped, looked) = (Arc::clone(&stop), root.clone());
        let started = std::thread::Builder::new()
            .name("oso-review-head".into())
            .spawn(move || {
                let place = find_head(&looked, &state, number, &stopped);
                waker.send(UserEvent::Review(ReviewEvent::Head(HeadFound {
                    serial,
                    place,
                })));
            });
        if let Err(e) = started {
            log::warn!("cannot look for a pull request's head: {e}");
            return self.open_review(project, ScopeKind::PullRequest, revision);
        }
        let asked = Asked {
            project,
            number,
            space,
        };
        self.reviews.looking.look = Some(Look {
            serial,
            asked,
            root,
            stop,
        });
        self.editor
            .message(format!("Finding #{number}'s worktree\u{2026}"));
    }

    /// `oso-review-head` found where a pull request's head is checked out: the review opens on
    /// that worktree's project once it is found, else where it was asked, saying why.
    pub(super) fn review_head_found(&mut self, found: HeadFound) {
        let looking = &mut self.reviews.looking;
        let Some(look) = looking.look.take_if(|look| look.serial == found.serial) else {
            return;
        };
        let asked = look.asked;
        if !self.still_front(asked.space.as_ref()) {
            return;
        }
        let here = (self.editor.project(asked.project)).map(|p| p.root().to_path_buf());
        let why = match found.place {
            Some(HeadPlace::At(worktree))
                if here
                    .as_deref()
                    .is_some_and(|here| same_place(here, &worktree)) =>
            {
                let revision = Some(asked.number.to_string());
                return self.open_review(asked.project, ScopeKind::PullRequest, revision);
            }
            Some(HeadPlace::At(worktree)) => {
                let trusted = self.trusted_list();
                self.projects.find_root(worktree.clone(), trusted);
                self.reviews.looking.finding = Some(Finding {
                    root: worktree,
                    asked,
                });
                return;
            }
            Some(HeadPlace::Fork) => FORK,
            Some(HeadPlace::Nowhere) => NOWHERE,
            Some(HeadPlace::NotHeld) => NOT_HELD,
            Some(HeadPlace::Several) => SEVERAL,
            None => NOT_LOOKED,
        };
        self.open_pull_request_asked(asked, why);
    }

    /// Takes from `found` the answer for the head's worktree being found, if any: the review
    /// opens on its project when that is the root asked for and trusted, else where it was
    /// asked.
    pub(in crate::app) fn head_roots_found(&mut self, found: &mut Vec<RootAnswer>) {
        let Some(finding) = self.reviews.looking.finding.take() else {
            return;
        };
        let Some(at) = found.iter().position(|(root, _)| *root == finding.root) else {
            self.reviews.looking.finding = Some(finding);
            return;
        };
        let (_, answer) = found.remove(at);
        if !self.still_front(finding.asked.space.as_ref()) {
            return;
        }
        let answer = answer.filter(|answer| same_place(&answer.root.path, &finding.root));
        let Some(answer) = answer else {
            return self.open_pull_request_asked(finding.asked, NOT_FOUND);
        };
        let project = self.editor.add_project(answer);
        if !self.editor.project_trusted(project) {
            return self.open_pull_request_asked(finding.asked, NOT_TRUSTED);
        }
        let revision = Some(finding.asked.number.to_string());
        self.open_review(project, ScopeKind::PullRequest, revision);
    }

    /// Opens the review as `asked`, its head not checked out there for the reason `why`, which
    /// the echo area says now and once its reading names the pull request.
    fn open_pull_request_asked(&mut self, asked: Asked, why: &'static str) {
        let Asked {
            project, number, ..
        } = asked;
        let looking = &mut self.reviews.looking;
        looking.why.retain(|&(p, n, _)| (p, n) != (project, number));
        looking.why.push((project, number, why));
        self.open_review(project, ScopeKind::PullRequest, Some(number.to_string()));
        self.editor.message(format!(
            "#{number}'s {why}: the review shows its head commit"
        ));
    }

    /// Why the review of pull request `number` in `project` opened where its head is not
    /// checked out, taken once its reading names it.
    pub(super) fn take_head_why(
        &mut self,
        project: ProjectId,
        number: u64,
    ) -> Option<&'static str> {
        let why = &mut self.reviews.looking.why;
        let at = why
            .iter()
            .position(|&(p, n, _)| (p, n) == (project, number))?;
        Some(why.remove(at).2)
    }

    /// Whether a look or a find that a start in a space asked is on its way.
    pub(super) fn start_head_pending(&self) -> bool {
        let looking = &self.reviews.looking;
        let look = looking.look.as_ref().map(|look| &look.asked);
        let finding = looking.finding.as_ref().map(|finding| &finding.asked);
        look.into_iter()
            .chain(finding)
            .any(|asked| asked.space.is_some())
    }

    /// Stops a start's look and find, as the start ends.
    pub(super) fn stop_start_head_look(&mut self) {
        if self.start_head_pending() {
            self.stop_head_look();
            self.reviews.looking.finding = None;
        }
    }

    /// Revokes the root of a look whose project is no longer trusted, so that it runs no more
    /// git, before anything else runs (ADR 0122, "Restricted projects").
    pub(super) fn revoke_untrusted_head_look(&mut self) {
        let untrusted = (self.reviews.looking.look.as_ref())
            .is_some_and(|look| !self.editor.project_trusted(look.asked.project));
        if untrusted {
            self.stop_head_look();
        }
    }

    fn stop_head_look(&mut self) {
        if let Some(look) = self.reviews.looking.look.take() {
            look.root.revoke();
            look.stop.store(true, Ordering::SeqCst);
        }
    }

    /// Whether the space a start asked from, if any, is still the one in front.
    fn still_front(&self, space: Option<&SpaceId>) -> bool {
        space.is_none_or(|space| self.front_space_id().as_ref() == Some(space))
    }
}

/// Where pull request `number`'s head is checked out in the repository at `root`, on
/// `oso-review-head`; `None` when `gh` or git failed.
fn find_head(
    root: &TrustedRoot,
    state: &std::path::Path,
    number: u64,
    stop: &AtomicBool,
) -> Option<HeadPlace> {
    let look = || -> Result<HeadPlace, String> {
        root.check()?;
        let hooks = empty_hooks(state, "review-head")?;
        let git = Git::new(root.path(), &hooks).map_err(|e| e.to_string())?;
        let stopped = || stop.load(Ordering::SeqCst) || root.revoked();
        crate::review::pr::head_worktree(&git, state, number, &stopped)
            .map_err(|e| format!("{e:?}"))
    };
    match look() {
        Ok(place) => Some(place),
        Err(why) => {
            log::debug!("a pull request's head was not looked for: {why}");
            None
        }
    }
}
