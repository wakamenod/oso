//! Starting a review in a space whose orchestrator is recorded (ADR 0163, ADR 0322):
//! `review-layout`'s menu there opens `review-start`'s menu at once, what to review of the
//! space's trusted repositories: a pull request of the space (`p`), a worktree (`w`) or this
//! checkout (`.`). Each row is labelled with its repository, and the pick decides it. The
//! project chosen for `w` and `.` is the review menu's target until the menu closes; a pull
//! request opens on the worktree its head is checked out in, found before opening (ADR 0321).
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here runs git or looks at
//! the disk: the projects are found on the detector's thread, a pull request's head on
//! `oso-review-head` (`head`), and the rows are the record and the trees the host holds. As
//! `p`'s prompt opens, the record's reads that are due are asked for, on the worktree jobs'
//! threads, and its rows follow them (`pulls`).
//!
//! - A repository's or worktree's project comes from the detector's own answer, which judged its
//!   trust as for a buffer's file (ADR 0114), and is added with `Editor::add_project`.
//! - Every step checks its answer against what the host listed: a row of a repository of the
//!   space in front that oso still trusts, of the start that is still on.

mod pulls;
mod rows;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use oso_core::complete::Candidate;
use oso_core::minibuffer::PromptId;
use oso_core::project::{DirIdentity, Found, ProjectId, RootIdentity, same_place};

use super::super::App;
use super::RESTRICTED;
use crate::commands::review::{
    MAX_NAME, REVIEW_SPACE_PULLS_LIST, REVIEW_START_MENU, REVIEW_WORKTREES_LIST, one_line,
    selected_project,
};
use crate::project::RootAnswer;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::stored::{Member, is_plain};
use oso_core::editor::ReviewStart;
use pulls::Reads;
use rows::{
    Named, PullRow, WorktreeRow, default_repository, named_pull, pull_rows, worktree_rows,
    worktrees_of,
};

/// What a start in a space keeps between its steps, until it ends: once neither of its menus
/// nor a prompt a head of theirs opened is open, and nothing it asked for is on its way.
#[derive(Default)]
pub(in crate::app) struct Starting {
    /// The space in front the start began in: an answer that comes once another is in front
    /// is dropped.
    space: Option<SpaceId>,
    /// The start is on: its menu opened, and it has not ended.
    begun: bool,
    /// The space's trusted repositories, by name, as the start listed them.
    members: Vec<(String, Member)>,
    /// The repository a typed number goes to, by its index in `members`.
    default: Option<usize>,
    /// The pull requests `review-space-pull-request` lists.
    pulls: Vec<PullRow>,
    /// What `review-space-pull-request`'s prompt shows of the record's reads.
    reads: Reads,
    /// The worktrees `review-worktree` lists.
    worktrees: Vec<WorktreeRow>,
    /// The repository picked.
    chosen: Option<Chosen>,
    /// A root being found, and what follows once it is.
    finding: Option<Finding>,
    /// The review menu's target is the start's.
    targeted: bool,
    /// One of the start's menus was open at the last sync, so that a prompt open now is a
    /// head's.
    menu_seen: bool,
    /// The prompt a head of the start's menus opened, which goes on with the start.
    head_prompt: Option<PromptId>,
    /// The projects of the repositories found so far, by root, kept across starts, so that a
    /// repository found once goes on at once. Each is taken only while it is trusted and its
    /// root is still the directory it was, by device and inode: where the system has none, the
    /// detector is asked again.
    known: Vec<(PathBuf, ProjectId)>,
}

/// The repository a start's pick named: its root and identity as the space holds them.
struct Chosen {
    root: PathBuf,
    identity: Option<DirIdentity>,
}

struct Finding {
    root: PathBuf,
    then: Then,
}

/// What follows once a root's project is found.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Then {
    /// A worktree's: the review menu for it.
    ReviewMenu,
    /// The repository's: the review of the pull request this number names, once its head's
    /// worktree is looked for.
    Pull(u64),
}

impl App {
    /// Whether the space in front has its orchestrator recorded, where `review-layout`'s menu
    /// opens `review-start`: the dispatcher leaves that menu to the host there. A space whose
    /// repositories are all untrusted goes the host's way too, which then opens the review menu
    /// as before, as judging trust at each sync would cost more.
    pub(super) fn sync_review_start(&mut self) {
        let spaces = self.watch.spaces();
        let orchestrated = (spaces.current())
            .and_then(|at| spaces.stored(at))
            .is_some_and(|stored| stored.orchestrator.is_some() && !stored.members.is_empty());
        self.dispatcher.set_review_menu_by_host(orchestrated);
    }

    /// After the requests: the start's target stays while one of its menus is open, or the
    /// prompt a head of theirs opened; it goes as another prompt opens or once none is, and
    /// the start ends once nothing it asked for is on its way.
    pub(super) fn sync_review_target(&mut self) {
        self.sync_start_pulls();
        let starting = &mut self.reviews.starting;
        if !starting.begun && !starting.targeted {
            return;
        }
        let menu = self.dispatcher.menu_name();
        if matches!(menu, Some(REVIEW_START_MENU | "review")) {
            starting.menu_seen = true;
            starting.head_prompt = None;
            return;
        }
        let prompt = self.editor.prompt().map(oso_core::minibuffer::Prompt::id);
        if let Some(prompt) = prompt {
            if std::mem::take(&mut starting.menu_seen) {
                starting.head_prompt = Some(prompt);
            }
            if starting.head_prompt == Some(prompt) {
                return;
            }
        }
        starting.menu_seen = false;
        starting.head_prompt = None;
        if std::mem::take(&mut starting.targeted) {
            self.editor.set_review_target(None);
        }
        if self.reviews.starting.finding.is_none() && !self.start_head_pending() {
            self.forget_review_start();
        }
    }

    /// `review-layout`'s menu in a space whose orchestrator is recorded: lists the space's
    /// pull requests and worktrees of its trusted repositories, and opens `review-start`. False,
    /// doing nothing, outside such a space or with no trusted repository, where the review menu
    /// opens as before.
    pub(super) fn start_review_in_space(&mut self) -> bool {
        let spaces = self.watch.spaces();
        let Some(at) = spaces.current() else {
            return false;
        };
        let Some(stored) = spaces.stored(at).filter(|s| s.orchestrator.is_some()) else {
            return false;
        };
        let trusted: Vec<(String, Member)> = (spaces.member_names(at).into_iter())
            .filter_map(|(name, root)| Some((name, stored.member(&root)?.clone())))
            .filter(|(_, member)| self.trusts(member))
            .collect();
        if trusted.is_empty() {
            return false;
        }
        let named: Vec<(String, PathBuf)> = (trusted.iter())
            .map(|(name, member)| (name.clone(), member.root.clone()))
            .collect();
        let pulls = pull_rows(self.watch.pulls().of_space(&stored.id), &named);
        let used = self.hosting.spaces.used.get(&stored.id).cloned();
        self.forget_review_start();
        let selected = (selected_project(&self.editor))
            .and_then(|id| self.editor.project(id))
            .map(|project| project.root().to_path_buf());
        let default = default_repository(&named, selected.as_deref(), used.as_deref(), |p| {
            self.listed_repository_of(p)
        });
        let worktrees = worktree_rows(
            &named,
            |root| self.repository_worktrees(root),
            |text| text.chars().all(is_plain),
        );
        self.list_start_rows(&named, &pulls, &worktrees);
        self.reviews.starting = Starting {
            space: self.front_space_id(),
            begun: true,
            members: trusted,
            default,
            pulls,
            worktrees,
            known: std::mem::take(&mut self.reviews.starting.known),
            ..Starting::default()
        };
        if self.editor.prompt().is_some() {
            self.editor
                .message("A prompt is open: C-u C-c a v asks again");
            return true;
        }
        let effects = (self.dispatcher).open_menu_named(&mut self.editor, REVIEW_START_MENU);
        if effects.redraw {
            self.request_redraw();
        }
        true
    }

    /// Gives the start's rows to the editor's lists: a pull request's as `NAME #N` with its
    /// state, branch and title; a worktree's as its path with its repository's name.
    fn list_start_rows(
        &mut self,
        named: &[(String, PathBuf)],
        pulls: &[PullRow],
        worktrees: &[WorktreeRow],
    ) {
        let pulls = pulls::candidates(pulls);
        let worktrees: Arc<[Candidate]> = (worktrees.iter())
            .filter_map(|row| {
                let name = &named[row.member].0;
                Some(Candidate::new(row.path.to_str()?, "", name.as_str()))
            })
            .collect();
        self.editor.set_listed(REVIEW_SPACE_PULLS_LIST, pulls);
        self.editor.set_listed(REVIEW_WORKTREES_LIST, worktrees);
    }

    /// What a step of a start asked.
    pub(super) fn review_start(&mut self, step: ReviewStart) {
        match step {
            ReviewStart::PullRequest(text) => self.start_pull_request(&text),
            ReviewStart::Worktree(path) => self.start_worktree(&path),
            ReviewStart::Checkout => self.start_checkout(),
        }
    }

    /// `p`'s answer: a row, or a number typed, of a repository that is still a trusted one of
    /// the space the start began in.
    fn start_pull_request(&mut self, text: &str) {
        if !self.start_on() {
            return self.editor.message(NOT_STARTED);
        }
        let starting = &self.reviews.starting;
        let names: Vec<String> = (starting.members.iter())
            .map(|(name, _)| name.clone())
            .collect();
        let (member, number) = match named_pull(text, &starting.pulls, &names, starting.default) {
            Named::Pull { member, number } => (member, number),
            Named::NoRepository(number) => {
                return (self.editor).message(format!(
                    "Which repository's #{number}? Pick a row, or type NAME #{number}"
                ));
            }
            Named::Nothing => {
                return (self.editor).message("A pull request is a row, a number, or NAME #N");
            }
        };
        let Some(member) = self.still_member(member) else {
            return self.editor.message(GONE);
        };
        self.choose(&member);
        self.find_review_root(member.root, member.identity, Then::Pull(number));
    }

    /// `w`'s answer: a worktree listed, of a repository that is still a trusted one of the
    /// space the start began in.
    fn start_worktree(&mut self, text: &str) {
        if !self.start_on() {
            return self.editor.message(NOT_STARTED);
        }
        let path = PathBuf::from(text);
        let row = (self.reviews.starting.worktrees.iter()).find(|row| same_place(&row.path, &path));
        let Some(row) = row.cloned() else {
            let shown = one_line(text, MAX_NAME);
            return (self.editor).message(format!("No worktree {shown} is listed"));
        };
        let Some(member) = self.still_member(row.member) else {
            return self.editor.message(GONE);
        };
        self.choose(&member);
        if same_place(&member.root, &row.path) {
            self.find_review_root(member.root, member.identity, Then::ReviewMenu);
        } else {
            self.find_review_root(row.path, None, Then::ReviewMenu);
        }
    }

    /// `.`: the selected buffer's worktree of one of the space's repositories, else the one
    /// repository's main checkout, else `w`'s list.
    fn start_checkout(&mut self) {
        if !self.start_on() {
            return self.editor.message(NOT_STARTED);
        }
        let worktrees = &self.reviews.starting.worktrees;
        let selected = selected_project(&self.editor).filter(|&id| {
            self.editor.project_trusted(id)
                && (self.editor.project(id))
                    .is_some_and(|p| worktrees.iter().any(|row| same_place(&row.path, p.root())))
        });
        if let Some(selected) = selected {
            return self.review_menu_for(selected);
        }
        if self.reviews.starting.members.len() == 1 {
            let Some(member) = self.still_member(0) else {
                return self.editor.message(GONE);
            };
            self.choose(&member);
            return self.find_review_root(member.root, member.identity, Then::ReviewMenu);
        }
        let Some(prompt) = self.open_host_prompt("review-worktree") else {
            return self.editor.message("Cannot ask for the worktree now");
        };
        // Its answer goes on with the start.
        self.reviews.starting.head_prompt = Some(prompt);
    }

    /// Whether the start is on, in the space in front it began in.
    fn start_on(&self) -> bool {
        let starting = &self.reviews.starting;
        starting.begun && starting.space.is_some() && starting.space == self.front_space_id()
    }

    /// The start's repository at `index`, while it is still a trusted repository of the space
    /// in front.
    fn still_member(&self, index: usize) -> Option<Member> {
        let (_, listed) = self.reviews.starting.members.get(index)?;
        let spaces = self.watch.spaces();
        let stored = spaces.stored(spaces.current()?)?;
        let member = stored.member(&listed.root)?;
        self.trusts(member).then(|| member.clone())
    }

    /// The repository `member` is the one the start goes on in.
    fn choose(&mut self, member: &Member) {
        self.reviews.starting.chosen = Some(Chosen {
            root: member.root.clone(),
            identity: member.identity,
        });
    }

    /// The review menu, for `project`, if it opens.
    fn review_menu_for(&mut self, project: ProjectId) {
        if self.editor.prompt().is_some() {
            return self
                .editor
                .message("A prompt is open: C-u C-c a v asks again");
        }
        self.editor.set_review_target(Some(project));
        self.reviews.starting.targeted = true;
        self.open_review_menu_now();
    }

    /// Goes on from `root`'s project: at once if a start found it before, it is still trusted
    /// and its root is still the directory `identity` names, else once the detector finds it.
    fn find_review_root(&mut self, root: PathBuf, identity: Option<DirIdentity>, then: Then) {
        let editor = &self.editor;
        let known = (self.reviews.starting.known.iter())
            .find(|(known, _)| *known == root)
            .map(|(_, id)| *id)
            .filter(|&id| {
                let project = editor.project(id);
                editor.project_trusted(id)
                    && identity.is_some()
                    && project.is_some_and(|p| p.identity() == identity)
            });
        if let Some(project) = known {
            return self.review_root_found(&root, then, Some(project));
        }
        let trusted = self.trusted_list();
        self.projects.find_root(root.clone(), trusted);
        self.reviews.starting.finding = Some(Finding { root, then });
    }

    /// The detector found the roots `found`: the start's goes on from its project, which must
    /// be the chosen repository's or one of its worktrees, by its root or the main repository
    /// its claim was checked against.
    pub(in crate::app) fn review_roots_found(&mut self, found: Vec<RootAnswer>) {
        for (root, found) in found {
            let front = self.front_space_id();
            let starting = &mut self.reviews.starting;
            let Some(finding) = starting.finding.take_if(|f| f.root == root) else {
                continue;
            };
            if starting.space.is_none() || starting.space != front {
                continue;
            }
            let Some(chosen) = self.reviews.starting.chosen.as_ref() else {
                continue;
            };
            let (main, identity) = (chosen.root.clone(), chosen.identity);
            let found = found.filter(|found| belongs(found, &main, identity));
            let project = found.map(|found| self.editor.add_project(found));
            if let Some(project) = project.filter(|_| root == main) {
                let known = &mut self.reviews.starting.known;
                known.retain(|(known, _)| *known != root);
                known.push((root.clone(), project));
            }
            self.review_root_found(&root, finding.then, project);
        }
    }

    /// What follows once `root`'s project is known to be `project`, or none.
    fn review_root_found(&mut self, root: &Path, then: Then, project: Option<ProjectId>) {
        let trusted = project.filter(|&id| self.editor.project_trusted(id));
        match (then, trusted) {
            (Then::ReviewMenu, Some(project)) => self.review_menu_for(project),
            (Then::Pull(number), Some(project)) => {
                let space = self.reviews.starting.space.clone();
                self.open_pull_request(project, number, space);
            }
            (_, None) if project.is_some() => self.editor.message(RESTRICTED),
            (_, None) => {
                let shown = shown(root, self.editor.home());
                (self.editor).message(format!(
                    "{shown} is no repository or worktree of it oso finds"
                ));
            }
        }
    }

    /// Drops what a start kept and its lists, as another begins or it ends; the projects found
    /// stay.
    fn forget_review_start(&mut self) {
        self.stop_start_head_look();
        let starting = std::mem::take(&mut self.reviews.starting);
        if starting.targeted {
            self.editor.set_review_target(None);
        }
        self.reviews.starting.known = starting.known;
        self.editor
            .set_listed(REVIEW_SPACE_PULLS_LIST, Arc::from([]));
        self.editor.set_listed(REVIEW_WORKTREES_LIST, Arc::from([]));
    }

    /// The worktrees of the repository at `root` a start lists: its main checkout, those git
    /// listed, and those the open spaces hold in it.
    fn repository_worktrees(&self, root: &Path) -> Vec<PathBuf> {
        let listed = self.listed_worktrees_of(root);
        let held = self.held_worktrees_in(root);
        worktrees_of(root, &listed, &held)
    }
}

/// Whether `found` is the repository at `root` with `identity`, or a worktree whose claim was
/// checked against it: by its identity where both are known, else by path.
fn belongs(found: &Found, root: &Path, identity: Option<DirIdentity>) -> bool {
    let same = |known: &RootIdentity| match (known.identity, identity) {
        (Some(a), Some(b)) => a == b,
        _ => same_place(&known.path, root),
    };
    same(&found.root) || found.checked_main.as_ref().is_some_and(same)
}

/// `path` as a message shows it: under the home as `~`, its last 60 characters, its control
/// and invisible characters escaped.
fn shown(path: &Path, home: Option<&Path>) -> String {
    crate::sessions::recap::clean(&crate::commands::shown_place(path, home, 60))
}

/// Why a step has nothing to go on.
const NOT_STARTED: &str = "No review is being started here: C-u C-c a v starts one";
/// Why a row's repository is no longer one to go on in.
const GONE: &str =
    "That repository is no longer a trusted one of the space: C-u C-c a v asks again";

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use oso_core::project::{DirIdentity, Found, RootIdentity};

    use super::belongs;

    fn root(path: &str, identity: Option<DirIdentity>) -> RootIdentity {
        RootIdentity {
            path: PathBuf::from(path),
            identity,
        }
    }

    #[test]
    fn a_root_found_belongs_to_the_repository_as_itself_or_its_checked_worktree() {
        let main = Path::new("/w/front");
        let at = |path: &str, inode: u64, checked: Option<RootIdentity>| Found {
            root: root(path, Some(DirIdentity::Device { device: 1, inode })),
            worktree_of: checked.as_ref().map(|main| main.path.clone()),
            checked_main: checked,
        };
        // By device and inode where both are known.
        assert!(belongs(
            &at("/private/w/front", 7, None),
            main,
            Some(DirIdentity::Device {
                device: 1,
                inode: 7
            })
        ));
        assert!(!belongs(
            &at("/w/front", 8, None),
            main,
            Some(DirIdentity::Device {
                device: 1,
                inode: 7
            })
        ));
        let checked = Some(root(
            "/w/front",
            Some(DirIdentity::Device {
                device: 1,
                inode: 7,
            }),
        ));
        assert!(belongs(
            &at("/w/front-wt", 9, checked),
            main,
            Some(DirIdentity::Device {
                device: 1,
                inode: 7
            })
        ));
        // A worktree of another repository, or one whose claim was not checked, is not its.
        let other = Some(root(
            "/w/back",
            Some(DirIdentity::Device {
                device: 1,
                inode: 3,
            }),
        ));
        assert!(!belongs(
            &at("/w/back-wt", 9, other),
            main,
            Some(DirIdentity::Device {
                device: 1,
                inode: 7
            })
        ));
        assert!(!belongs(
            &at("/w/front-wt", 9, None),
            main,
            Some(DirIdentity::Device {
                device: 1,
                inode: 7
            })
        ));
        // By path where an identity is missing.
        assert!(belongs(&at("/w/front", 8, None), main, None));
    }
}
