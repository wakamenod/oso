//! `*pulls: SPACE*` in the app (ADR 0243): `space-pulls` shows what the record holds of the
//! space in front, every open space's with `C-u`, at once, and asks for the reads that are due;
//! each answer lays the lists out again, point staying on its pull request. The list's keys act
//! on the pull request at point: open it in the browser area, copy its address, show it in
//! `*pr: #N*`, or forget it; `+` adds one by hand (`hand`). `o` and `y` on a row of `*Spaces*`
//! do the first two, through `row`.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! Nothing here waits on `gh`: the tree's reads run on the worktree jobs' threads, and the
//! system's opener, where oso has no browser, on a thread of its own.

mod hand;

pub(in crate::app) use hand::{Asker, PullAdds};

use std::path::{Path, PathBuf};

use oso_core::buffer::{BufferId, Mode};
use oso_core::complete::Candidate;
use oso_core::editor::{Editor, PullAct};
use oso_core::selection::SelectionSet;
use oso_core::syntax::Highlights;

use crate::app::App;
use crate::commands::agent_sessions::PULL_REPOSITORIES;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::SpacePull;
use crate::sessions::spaces::pulls::view::{Laid, NotAdded, Section, Seen, Target, lay_out};
use crate::sessions::spaces::stored::now_ms;
use crate::sessions::worktree::jobs::Trust;

/// How often a repository's pull requests may be read, as the tree reads them (ADR 0127, step
/// 5b-2).
const READ_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// One `*pulls: SPACE*` buffer.
#[derive(Debug)]
pub(in crate::app) struct PullsList {
    buffer: BufferId,
    /// The space it shows, or every open one.
    space: Option<SpaceId>,
    laid: Laid,
    /// What `+` last added none for, until the next `+`, `g` or opening.
    not_added: Option<NotAdded>,
}

impl App {
    /// `space-pulls`: the space in front's list, or every open space's when `all`, shown from
    /// the record, and the reads that are due asked for.
    pub(in crate::app) fn show_space_pulls(&mut self, all: bool) {
        let space = if all {
            None
        } else {
            let front = (self.watch.spaces.current()).and_then(|at| self.watch.spaces.get(at));
            match front {
                Some(space) => Some(space.id().clone()),
                None => {
                    return self
                        .editor
                        .message("No space in front: C-u lists every space's");
                }
            }
        };
        self.forget_killed_lists();
        let kept = (self.watch.pulls_lists.iter()).position(|list| list.space == space);
        let at = kept.unwrap_or_else(|| {
            let name = match &space {
                Some(id) => self.pulls_space_name(id),
                None => "every space".to_owned(),
            };
            let buffer = self
                .editor
                .add_internal_buffer(format!("*pulls: {name}*"), Mode::SpacePulls);
            self.editor.set_wraps(buffer, false);
            self.watch.pulls_lists.push(PullsList {
                buffer,
                space,
                laid: Laid::default(),
                not_added: None,
            });
            self.watch.pulls_lists.len() - 1
        });
        let buffer = self.watch.pulls_lists[at].buffer;
        self.watch.pulls_lists[at].not_added = None;
        self.read_listed_pulls(at, false);
        self.lay_out_pulls_lists();
        self.editor.show(buffer);
        self.request_redraw();
    }

    /// `g` in a list: its repositories read again, each at most once a minute.
    pub(in crate::app) fn refresh_space_pulls(&mut self) {
        let Some(at) = self.list_here() else {
            return self.editor.message("Not in a *pulls* buffer");
        };
        self.watch.pulls_lists[at].not_added = None;
        self.read_listed_pulls(at, true);
        self.lay_out_pulls_lists();
    }

    /// What a list's key asked of the pull request at point.
    pub(in crate::app) fn space_pull_act(&mut self, act: PullAct) {
        let Some(at) = self.list_here() else {
            return self.editor.message("Not in a *pulls* buffer");
        };
        let line = self.point_line();
        let Some(target) = self.watch.pulls_lists[at].laid.at(line).cloned() else {
            return self.editor.message("No pull request on this line");
        };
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

    /// Lays every list out again from the record, point staying on its pull request, and has a
    /// review's start make its rows again: after a read came, or one was asked for.
    pub(in crate::app) fn lay_out_pulls_lists(&mut self) {
        self.start_pulls_moved();
        self.forget_killed_lists();
        self.offer_pull_repositories();
        for at in 0..self.watch.pulls_lists.len() {
            let laid = self.laid_list(at);
            let list = &mut self.watch.pulls_lists[at];
            if laid == list.laid {
                continue;
            }
            let buffer = list.buffer;
            let shown = self.editor.window().buffer() == buffer;
            let kept = shown
                .then(|| {
                    let line = self.point_line();
                    let list = &self.watch.pulls_lists[at];
                    (line, list.laid.at(line).cloned())
                })
                .map(|(line, target)| {
                    let found = target.and_then(|target| {
                        (laid.targets.iter())
                            .find(|(_, t)| *t == target)
                            .map(|(l, _)| *l)
                    });
                    found.unwrap_or(line)
                });
            write(&mut self.editor, buffer, &laid);
            self.watch.pulls_lists[at].laid = laid;
            if let Some(line) = kept {
                let (window, shown) = self.editor.current_mut();
                let rows = shown.text().line_count();
                let offset = shown.text().line_start(line.min(rows.saturating_sub(1)));
                window.selections = SelectionSet::new(offset);
                self.editor.follow_cursor();
            }
            self.request_redraw();
        }
    }

    /// The text of list `at`, from the record and what the tree last read.
    fn laid_list(&self, at: usize) -> Laid {
        let wanted = self.watch.pulls_lists[at].space.clone();
        let spaces: Vec<(SpaceId, String)> = (self.watch.spaces.iter())
            .filter(|space| match &wanted {
                Some(id) => space.id() == id,
                None => space.is_open(),
            })
            .map(|space| (space.id().clone(), space.label().to_owned()))
            .collect();
        let pane = &self.watch.view.pane;
        let sections: Vec<Section<'_>> = (spaces.iter())
            .map(|(id, name)| {
                let pulls: Vec<&SpacePull> = self.watch.pulls.of_space(id).collect();
                let repositories = self.space_repositories(id, &pulls);
                let said = || {
                    (repositories.iter())
                        .filter_map(|(_, root)| pane.pulls_said.get_key_value(root))
                };
                let unread = said()
                    .filter_map(|(root, (_, why))| Some((root.as_path(), why.as_deref()?)))
                    .collect();
                let given = || said().filter(|(_, (_, why))| why.is_none());
                let open = |(root, _): (&PathBuf, _)| pane.pulls.get(root).map_or(0, Vec::len);
                Section {
                    name,
                    pulls,
                    read: given().map(|(_, (read, _))| *read).max(),
                    unread,
                    reading: (repositories.iter())
                        .any(|(_, root)| pane.pulls_reading.contains(root)),
                    whole: given().count() == repositories.len(),
                    open: given().map(open).sum(),
                    full: given().any(|(root, _)| pane.pulls_full.contains(root)),
                    adds: wanted.is_some(),
                    not_added: self.watch.pulls_lists[at].not_added.as_ref(),
                    repositories,
                }
            })
            .collect();
        let checks = |pull: &SpacePull| {
            let open = pane.pulls.get(&pull.root)?;
            let found = open.iter().find(|open| open.number == pull.number)?;
            Some(found.checks())
        };
        let gone = |pull: &SpacePull| {
            let space =
                (self.watch.spaces.find(&pull.space)).and_then(|at| self.watch.spaces.get(at));
            !space.is_some_and(|space| space.stored.holds_worktree(&pull.worktree))
        };
        let seen = Seen {
            now: now_ms(),
            offset: self.editor.utc_offset().unwrap_or(0),
            checks: &checks,
            gone: &gone,
        };
        lay_out(&sections, &seen)
    }

    /// The repositories of space `id`, by their names in it and their roots: its members', and
    /// those its pull requests were found in, by their names on GitHub.
    fn space_repositories(&self, id: &SpaceId, pulls: &[&SpacePull]) -> Vec<(String, PathBuf)> {
        let spaces = &self.watch.spaces;
        let mut named = (spaces.find(id)).map_or_else(Vec::new, |at| spaces.member_names(at));
        for pull in pulls {
            if !named.iter().any(|(_, root)| *root == pull.root) {
                let name = pull.repo.rsplit('/').next().unwrap_or_default().to_owned();
                named.push((name, pull.root.clone()));
            }
        }
        named
    }

    /// Asks for the reads of list `at`'s repositories that are due, the person's key alone, and
    /// notes those `gh` may not run in, which the list names; with `said`, the person's `g`, says
    /// what could not be read yet and why.
    fn read_listed_pulls(&mut self, at: usize, said: bool) {
        let wanted = self.watch.pulls_lists[at].space.clone();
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
            for (_, root) in self.space_repositories(id, &pulls) {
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
            let why = "oso does not trust it".to_owned();
            (self.watch.view.pane.pulls_said).insert(root.clone(), (now_ms(), Some(why)));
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

    /// Tells `+`'s prompt the repositories of each list, by its buffer's name.
    fn offer_pull_repositories(&mut self) {
        let mut offered = Vec::new();
        for list in &self.watch.pulls_lists {
            let at = (list.space.as_ref()).and_then(|space| self.watch.spaces.find(space));
            let Some((at, buffer)) = at.zip(self.editor.buffer(list.buffer)) else {
                continue;
            };
            let names = self.watch.spaces.member_names(at);
            offered.extend(
                (names.iter()).map(|(name, _)| Candidate::new(name.as_str(), "", buffer.name())),
            );
        }
        self.editor.set_listed(PULL_REPOSITORIES, offered.into());
    }

    /// The list the selected window shows, if it shows one.
    fn list_here(&mut self) -> Option<usize> {
        self.forget_killed_lists();
        let current = self.editor.window().buffer();
        (self.watch.pulls_lists.iter()).position(|list| list.buffer == current)
    }

    /// The line point is on in the selected window.
    fn point_line(&self) -> usize {
        let (window, buffer) = self.editor.current();
        (buffer.text())
            .offset_to_point(window.selections.primary().cursor)
            .row
    }

    /// Forgets the lists whose buffers were killed.
    fn forget_killed_lists(&mut self) {
        let editor = &self.editor;
        self.watch.pulls_lists.retain(|list| {
            editor
                .buffer(list.buffer)
                .is_some_and(|buffer| buffer.is_internal() && buffer.mode() == Mode::SpacePulls)
        });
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
        self.open_page_in_area(address, crate::app::browser::Echo::Withheld, Some(said));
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

/// Puts `laid` in the list's `buffer`: its text, in its faces.
fn write(editor: &mut Editor, buffer: BufferId, laid: &Laid) {
    editor.set_internal_text(buffer, &laid.text);
    let mut faces = Highlights::new(laid.text.len());
    for (range, face) in &laid.faces {
        faces.replace(range.clone(), [(range.len(), Some(*face))]);
    }
    let _ = editor.set_internal_highlights(buffer, faces);
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::{Buffer, Mode};
    use oso_core::editor::Editor;
    use oso_core::syntax::Highlight;

    use super::{Section, Seen, lay_out, write};

    #[test]
    fn a_list_s_text_is_shown_in_its_faces() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a", "a"));
        let list = editor.add_internal_buffer("*pulls: s*", Mode::SpacePulls);
        let section = Section {
            name: "oso-2",
            pulls: Vec::new(),
            repositories: Vec::new(),
            read: None,
            unread: Vec::new(),
            reading: false,
            whole: false,
            open: 0,
            full: false,
            adds: true,
            not_added: None,
        };
        let seen = Seen {
            now: 0,
            offset: 0,
            checks: &|_| None,
            gone: &|_| false,
        };
        let laid = lay_out(&[section], &seen);
        write(&mut editor, list, &laid);
        let buffer = editor.buffer(list).unwrap();
        assert_eq!(buffer.text().to_string(), laid.text);
        let faces = buffer.highlights().expect("the mode takes a host's faces");
        assert_eq!(laid.faces[0], (0..5, Highlight::SessionStrong));
        for (range, face) in &laid.faces {
            assert_eq!(faces.at(range.start), Some(*face));
        }
        assert_eq!(faces.at(5), Some(Highlight::SessionQuiet));
    }
}
