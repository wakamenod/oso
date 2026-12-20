//! `*pulls: SPACE*` in the app (ADR 0243): `space-pulls` shows what the record holds of the
//! space in front, every open space's with `C-u`, at once, in a float (`float`), and asks for the
//! reads that are due; each answer lays the list out again, the bar staying on its pull request.
//! The list's keys act on that one: open it in the browser area or show it in `*pr: #N*`, which
//! close the list, copy its address, or forget it; `+` adds one by hand (`hand`). `o` and `y` on a
//! row of `*Spaces*` do the first and the third, through `row`.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! Nothing here waits on `gh`: the tree's reads run on the worktree jobs' threads, and the
//! system's opener, where oso has no browser, on a thread of its own.

mod float;
mod hand;
mod laid;

pub(in crate::app) use float::PullsList;
use float::closes;
pub(in crate::app) use hand::{Asker, PullAdds};

use std::path::{Path, PathBuf};

use oso_core::complete::Candidate;
use oso_core::editor::PullAct;

use crate::app::App;
use crate::commands::agent_sessions::PULL_REPOSITORIES;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::SpacePull;
use crate::sessions::spaces::pulls::view::Target;
use crate::sessions::spaces::stored::now_ms;
use crate::sessions::worktree::jobs::Trust;

/// How often a repository's pull requests may be read, as the tree reads them (ADR 0127, step
/// 5b-2).
const READ_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

impl App {
    /// `space-pulls`: the space in front's list, or every open space's when `all`, shown from
    /// the record in its float, and the reads that are due asked for. Asked for `all` from every
    /// space's own list, as its `a` asks, it goes back to the space in front's.
    pub(in crate::app) fn show_space_pulls(&mut self, all: bool) {
        let shows_all = (self.watch.pulls_list.as_ref())
            .is_some_and(|list| list.space.is_none() && list.is_open(&self.editor));
        let front = (self.watch.spaces.current()).and_then(|at| self.watch.spaces.get(at));
        let space = match front {
            _ if all && !shows_all => None,
            Some(space) => Some(space.id().clone()),
            None if all => return self.editor.message("No space in front"),
            None => {
                return self
                    .editor
                    .message("No space in front: C-u lists every space's");
            }
        };
        self.close_pulls_list();
        let name = match &space {
            Some(id) => self.pulls_space_name(id),
            None => "every space".to_owned(),
        };
        self.watch.pulls_list = Some(PullsList::new(&mut self.editor, &name, space));
        self.read_listed_pulls(false);
        // Written before it shows, so that it opens at its top.
        self.lay_out_pulls_list();
        if let Some(mut list) = self.watch.pulls_list.take() {
            match list.open(&mut self.editor) {
                Ok(()) => self.watch.pulls_list = Some(list),
                Err(why) => {
                    list.close(&mut self.editor);
                    self.editor
                        .error(format!("Cannot show the pull requests: {why}"));
                }
            }
        }
        self.request_redraw();
    }

    /// After each event, while the list is there: its buffer taken away once its float closed,
    /// its text laid out again for the float's columns, and its bar where the cursor went.
    pub(in crate::app) fn settle_pulls_list(&mut self) {
        let Some(list) = &mut self.watch.pulls_list else {
            return;
        };
        if !list.is_open(&self.editor) {
            return self.close_pulls_list();
        }
        list.settle(&mut self.editor);
        let columns = self.editor.buffer_float_layout().map(|at| at.inner.columns);
        if let Some(columns) = columns.filter(|columns| *columns != list.columns) {
            list.columns = columns;
            self.lay_out_pulls_list();
        }
    }

    /// Takes the list away, if it is there, its float closed.
    fn close_pulls_list(&mut self) {
        if let Some(list) = self.watch.pulls_list.take() {
            list.close(&mut self.editor);
        }
    }

    /// `g` in the list: its repositories read again, each at most once a minute.
    pub(in crate::app) fn refresh_space_pulls(&mut self) {
        let Some(list) = &mut self.watch.pulls_list else {
            return self.editor.message("Not in a *pulls* buffer");
        };
        list.ask_again();
        self.read_listed_pulls(true);
        self.lay_out_pulls_list();
    }

    /// What a key of the list asked of the pull request its bar is on. What shows it elsewhere
    /// closes the list first, so that it opens as from the window beneath.
    pub(in crate::app) fn space_pull_act(&mut self, act: PullAct) {
        self.settle_pulls_list();
        let Some(list) = &self.watch.pulls_list else {
            return self.editor.message("Not in a *pulls* buffer");
        };
        let Some(target) = list.chosen().cloned() else {
            return self.editor.message("No pull request in this list");
        };
        if closes(act, self.trusted_project_of(&target.root).is_some()) {
            self.close_pulls_list();
        }
        self.act_on_pull(&target, act);
    }

    /// Does `act` to the pull request `target` names: from a list's line, or a row of
    /// `*Spaces*`.
    pub(in crate::app) fn act_on_pull(&mut self, target: &Target, act: PullAct) {
        match act {
            PullAct::Open => self.open_space_pull(target),
            PullAct::CopyLink => {
                let address = target.address();
                self.editor.kill_new(&address, false);
                self.write_clipboard();
                self.editor.message(format!("Copied {address}"));
            }
            PullAct::View => match self.trusted_project_of(&target.root) {
                Some(project) => self.show_pr(project, Some(target.number), false, false),
                None => self.editor.message(format!(
                    "No trusted project of {} is open: *pr: #{}* runs gh in one",
                    target.root.display(),
                    target.number
                )),
            },
            PullAct::Forget => self.forget_space_pull(&target.repo, target.number),
        }
    }

    /// Lays the list out again from the record, its bar staying on its pull request, and has a
    /// review's start make its rows again: after a read came, or one was asked for.
    pub(in crate::app) fn lay_out_pulls_list(&mut self) {
        self.start_pulls_moved();
        self.offer_pull_repositories();
        let Some(list) = &self.watch.pulls_list else {
            return;
        };
        let at = (now_ms(), self.editor.utc_offset().unwrap_or(0));
        let laid = self.watch.laid_list(list, at);
        if let Some(list) = &mut self.watch.pulls_list
            && list.write(&mut self.editor, laid)
        {
            self.request_redraw();
        }
    }

    /// Asks for the reads of the list's repositories that are due, the person's key alone, and
    /// notes those `gh` may not run in, which the list names; with `said`, the person's `g`, says
    /// what could not be read yet and why.
    fn read_listed_pulls(&mut self, said: bool) {
        let Some(list) = &self.watch.pulls_list else {
            return;
        };
        let wanted = list.space.clone();
        let ids: Vec<SpaceId> = (self.watch.spaces.iter())
            .filter(|space| {
                wanted
                    .as_ref()
                    .map_or(space.is_open(), |id| space.id() == id)
            })
            .map(|space| space.id().clone())
            .collect();
        let mut roots: Vec<PathBuf> = Vec::new();
        for id in &ids {
            let pulls: Vec<&SpacePull> = self.watch.pulls.of_space(id).collect();
            for (_, root) in self.watch.space_repositories(id, &pulls) {
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
        }
        let (mut waits, mut untrusted) = (Vec::new(), Vec::new());
        for root in roots {
            if let Some(last) = self.watch.view.pane.pulls_read.get(&root) {
                let left = READ_EVERY.saturating_sub(last.elapsed());
                if !left.is_zero() {
                    waits.push(left.as_secs() + 1);
                    continue;
                }
            }
            if self.gits.by_agent {
                continue;
            }
            if self.relist(&root, true) || self.trusted_project_of(&root).is_some() {
                continue;
            }
            match self.trust_to_read(&ids, &root) {
                Some(trust) => self.read_aside(root, trust),
                None => untrusted.push(root),
            }
        }
        for root in &untrusted {
            self.watch.pulls_untrusted(root, now_ms());
        }
        if !said {
            return;
        }
        if let Some(root) = untrusted.first() {
            self.editor.message(format!(
                "Not read: oso does not trust {}, and gh runs only in a trusted repository",
                root.display()
            ));
        } else if let Some(wait) = waits.iter().max() {
            self.editor.message(format!(
                "Read less than a minute ago: g reads again in {wait} s"
            ));
        }
    }

    /// The trust the person's key in a list reads the repository at `root` under, one of spaces
    /// `ids`: that of an open project of it, else the spaces' member's, if the stored list trusts
    /// it by its path and its identity, with no buffer of it open (ADR 0243, as amended).
    fn trust_to_read(&self, ids: &[SpaceId], root: &Path) -> Option<Trust> {
        self.trusted_project(root).or_else(|| {
            let member = (self.watch.spaces.iter())
                .filter(|space| ids.contains(space.id()))
                .flat_map(|space| &space.stored.members)
                .find(|member| member.root == root)?;
            Some(Trust {
                root: self.member_trust(member)?,
                trusted: self.trusted_list(),
            })
        })
    }

    /// Reads the pull requests of the repository at `root`, no trusted project of which is open,
    /// under `trust`: as the tree reads one, but the tree shows nothing of it.
    fn read_aside(&mut self, root: PathBuf, trust: Trust) {
        if self.watch.view.pane.asked.contains(&root) {
            return;
        }
        let Some(pulls) = self.pulls_asked(&root) else {
            return;
        };
        let pane = &mut self.watch.view.pane;
        pane.asked.insert(root.clone());
        pane.asked_aside.insert(root.clone());
        self.worktree_jobs()
            .tree_worktrees(trust, root, Some(pulls));
    }

    /// Tells `+`'s prompt the repositories of the list's space, by its buffer's name.
    fn offer_pull_repositories(&mut self) {
        let mut offered = Vec::new();
        if let Some(list) = &self.watch.pulls_list
            && let Some(at) = (list.space.as_ref()).and_then(|id| self.watch.spaces.find(id))
            && let Some(buffer) = self.editor.buffer(list.buffer)
        {
            let names = self.watch.spaces.member_names(at);
            offered.extend(
                (names.iter()).map(|(name, _)| Candidate::new(name.as_str(), "", buffer.name())),
            );
        }
        self.editor.set_listed(PULL_REPOSITORIES, offered.into());
    }

    /// The display name of space `id`.
    fn pulls_space_name(&self, id: &SpaceId) -> String {
        (self.watch.spaces.find(id))
            .and_then(|at| self.watch.spaces.get(at))
            .map_or_else(|| id.as_str().to_owned(), |space| space.label().to_owned())
    }

    fn open_space_pull(&mut self, target: &Target) {
        let said = format!("Opening #{}", target.number);
        self.open_from_pane(target.address(), target.root.clone(), said);
    }

    /// Opens `address`, oso's own, in the browser area, the selection staying where it is
    /// (ADR 0234): a pull request's, or a space's issue's (ADR 0275).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(in crate::app) fn open_from_pane(&mut self, address: String, _: PathBuf, said: String) {
        use crate::app::browser::{Echo, Label};
        let said = Label::default().say(&said);
        self.open_page_in_area(address, Echo::Withheld, Some(said));
    }

    /// Opens `address` with the system's opener, from `project`, on a thread of its own, as
    /// `N o` does where oso has no browser.
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    pub(in crate::app) fn open_from_pane(&mut self, address: String, project: PathBuf, _: String) {
        use crate::app::sessions::VisitDone;
        use crate::app::user_event::UserEvent;
        let (url, waker) = (address.clone(), self.waker.clone());
        let spawned = std::thread::Builder::new()
            .name("oso-pull-open".into())
            .spawn(move || {
                let child = oso_platform::process::open_link(&url, Some(project.as_path()));
                let said = crate::app::opener::opened(child, &url);
                waker.send(UserEvent::TranscriptVisit(VisitDone::Said(said)));
            });
        match spawned {
            Ok(_) => self.editor.message(format!("Opening {address}")),
            Err(e) => self.editor.error(format!("Cannot open {address}: {e}")),
        }
    }
}
