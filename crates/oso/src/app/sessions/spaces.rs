//! The issue space commands in the app (ADR 0136, step 1b): what `space-new`, `space-add-repo`
//! and the others ask, carried out on the UI thread, with the disk work (a space's directory,
//! whether a path is a repository, the instructions' directory) on the sessions worker, and
//! the lists their prompts complete over. An orchestrator's `space_add_repo` looks at its
//! repository through the same checks (ADR 0161, `agent`).
//!
//! Must not depend on: key presses or how a frame is drawn.

mod add_dir;
mod agent;
mod closing;
mod delete;
mod duplicate;
mod finish;
mod handover;
mod issue;
mod lists;
mod members;
mod move_worktree;
mod naming;
mod native;
mod new_space;
mod offers;
mod orchestrator;

pub(in crate::app) use new_space::scratch;
pub(in crate::app) use offers::Gave;
pub(in crate::app) use orchestrator::Orchestrator;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use oso_core::editor::{ListingRequest, SpaceRequest};

use crate::app::App;
use crate::sessions::spaces::edit::NotAdded;
use crate::sessions::spaces::probe::Made;
use crate::sessions::spaces::probe::RepoCheck;
use crate::sessions::spaces::stored::MAX_MEMBERS;
use crate::sessions::spaces::stored::{is_plain, now_ms};
use crate::sessions::spaces::{Member, SpaceId};
use crate::sessions::worker::{Job, SpaceJob};

/// What the echo area says while a prompt keeps the frame's tree.
const PROMPT_OPEN: &str = "Close the prompt first";

/// A repository looked at on the worker, and what it is for.
#[derive(Debug)]
enum Pending {
    /// The first repository of a new space for what this description says, with its issue as
    /// [`crate::sessions::spaces::issue::Issue::stored`] gives it.
    New { description: String, issue: String },
    /// One more repository of this space.
    Add { space: SpaceId },
    /// The repository an agent's `space_add_repo` names (ADR 0161).
    Agent(Box<super::tools::AddLook>),
}

/// What the space commands wait for.
#[derive(Debug, Default)]
pub(in crate::app) struct SpaceWork {
    /// The repositories being looked at.
    pending: HashMap<RepoCheck, Pending>,
    /// The checks asked for so far.
    checks: u64,
    /// A description `space-new` read with no repository to start from, and its issue: the
    /// next `space-add-repo` answer makes its space.
    description: Option<(String, String)>,
    /// `space-issue-to`'s prompt, and the reads of a remote for an issue (ADR 0275).
    pub(in crate::app) issue: issue::IssueWork,
    /// The prompt `space-rename` opened, and the space it renames (ADR 0159): dropped once
    /// it closed with no answer.
    pub(in crate::app) renaming: Option<(oso_core::minibuffer::PromptId, SpaceId)>,
    /// The `*scratch*` each new space shows until its orchestrator: shown in its place only if
    /// the selected window still shows it (ADR 0159).
    pub(in crate::app) placeholders: HashMap<SpaceId, oso_core::buffer::BufferId>,
    /// The spaces the person's `claude` is naming, with what each was called when it was asked,
    /// so that a name the person gave meanwhile stays (ADR 0159, step 2).
    pub(in crate::app) asked_names: HashMap<SpaceId, String>,
    /// The run of the person's `claude` that names a space, while one is out: at most one,
    /// which an exit or a restart stops.
    pub(in crate::app) summary_run: Option<crate::sessions::oneshot::Running>,
    /// The spaces whose directory is being made: one job a space at a time.
    pub(in crate::app) making: HashSet<SpaceId>,
    /// The spaces whose directory is shown once it is made.
    show_directory: HashSet<SpaceId>,
    /// The spaces agents made whose orchestrator has not started yet, with how it starts and
    /// the call that waits for it (ADR 0265).
    pub(in crate::app) agent_made:
        HashMap<SpaceId, crate::app::sessions::tools::space_new::AgentMade>,
    /// The spaces whose orchestrator starts once their directory is made (step 3).
    pub(in crate::app) start_after: HashSet<SpaceId>,
    /// The spaces whose orchestrator's start waits for the configuration's first look: it is
    /// starting for every other start's checks (ADR 0173).
    pub(in crate::app) waiting: HashSet<SpaceId>,
    /// The sessions being got ready as an orchestrator, by key: their space.
    pub(in crate::app) starting: HashMap<crate::sessions::worker::SessionKey, SpaceId>,
    /// The `/add-dir`s oso types into running terminal orchestrators (ADR 0185).
    pub(in crate::app) add_dirs: add_dir::AddDirs,
    /// A replacement of an orchestrator asked about, which `y` does (step 5).
    pub(in crate::app) replace_asked: Option<handover::Asked>,
    /// A permanent space whose close was asked about, which `y` closes (ADR 0275).
    pub(in crate::app) close_asked: Option<SpaceId>,
    /// A `space-new` that duplicates another space, asked about (ADR 0275).
    pub(in crate::app) duplicate: Option<duplicate::Asked>,
    /// A deletion of closed spaces, its plan read, shown or carried out (ADR 0275).
    pub(in crate::app) delete: Option<delete::Deleting>,
    /// The orchestrators being stopped for a successor, by key: what starts once each ended.
    pub(in crate::app) replacing: HashMap<crate::sessions::worker::SessionKey, handover::Successor>,
    /// The spaces whose replacement's probe is out: a second asks nothing.
    pub(in crate::app) probing: HashSet<SpaceId>,
    /// The open spaces' trusted repositories as last seen, to tell one trusted since; none
    /// while the trust list is unread.
    pub(in crate::app) trusted_seen: Option<Vec<(SpaceId, PathBuf)>>,
    /// The repositories each space's orchestrator was given, at its start or typed since.
    pub(in crate::app) given: HashMap<SpaceId, Vec<PathBuf>>,
    /// The repository `space-use-repo` chose for project commands from each space's
    /// orchestrator's buffer (ADR 0136, step 4).
    pub(in crate::app) used: HashMap<SpaceId, PathBuf>,
    /// The directories each session being started also reads, until it is in the table.
    pub(in crate::app) reads:
        HashMap<crate::sessions::worker::SessionKey, Vec<crate::sessions::spaces::Member>>,
    /// The gates of native starts under way in spaces' directories (ADR 0176).
    gates: native::SpaceGates,
    /// A space's finish, its plan read, shown or carried out (ADR 0275).
    pub(in crate::app) finish: Option<finish::Finishing>,
    /// `M`'s prompt and question, moving a worktree to another space (ADR 0275, step 9).
    pub(in crate::app) moves: move_worktree::WorktreeMoves,
}

impl SpaceWork {
    /// The next look at a repository.
    fn check(&mut self) -> RepoCheck {
        self.checks += 1;
        RepoCheck(self.checks)
    }
}

impl App {
    /// Carries out a space command's request.
    pub(in crate::app) fn space_request(&mut self, request: SpaceRequest) {
        match request {
            SpaceRequest::New(description) => self.ask_new_space_issue(description),
            SpaceRequest::AskIssue => self.ask_space_issue(),
            SpaceRequest::Issue(typed) => self.space_issue_answered(&typed),
            SpaceRequest::EnterDuplicate => self.enter_duplicate(),
            SpaceRequest::Delete(name) => self.space_delete(&name),
            SpaceRequest::DeleteGo => self.delete_go(),
            SpaceRequest::DeleteClosed(days) => self.spaces_delete_closed(days),
            SpaceRequest::MoveWorktree(name) => self.worktree_move_answered(&name),
            SpaceRequest::AddRepo(text) => self.add_repository(&text),
            SpaceRequest::RemoveRepo(name) => self.remove_repository(&name),
            SpaceRequest::UseRepo(name) => self.use_repository(&name),
            SpaceRequest::Close(name) => self.close_named_space(&name),
            SpaceRequest::Reopen(name) => self.reopen_space(&name),
            SpaceRequest::AskRename => self.ask_space_rename(),
            SpaceRequest::Rename(display) => self.rename_space(&display),
            SpaceRequest::Instructions => self.space_instructions(),
            SpaceRequest::Directory => self.space_directory(),
            SpaceRequest::StartOrchestrator { remake_directory } => {
                self.start_orchestrator(remake_directory);
            }
            SpaceRequest::Confirmed => self.space_confirmed(),
            SpaceRequest::ReplaceOrchestrator => self.replace_orchestrator(),
            SpaceRequest::Pulls { all } => self.show_space_pulls(all),
            SpaceRequest::PullsRefresh => self.refresh_space_pulls(),
            SpaceRequest::Pull(act) => self.space_pull_act(act),
            SpaceRequest::PullAdd(typed) => self.add_space_pull(&typed),
            SpaceRequest::TogglePermanent => self.toggle_permanent(),
            SpaceRequest::Finish(name) => self.space_finish(name.as_deref()),
            SpaceRequest::FinishGo => self.finish_go(),
            SpaceRequest::FinishRefresh => self.refresh_finish(),
            SpaceRequest::FinishMark { line } => self.mark_finish(line),
        }
        self.sessions_touched();
        self.request_redraw();
    }

    /// `space-new`: the selected buffer's repository is looked at, then the space is made and
    /// its orchestrator started; with none, `space-add-repo`'s prompt reads one (P1).
    fn new_space(&mut self, description: String, issue: String) {
        if self.watch.spaces().full() {
            return self.editor.message("No more spaces can be kept".to_owned());
        }
        match self.selected_repository() {
            Some(repo) => {
                let token = self.hosting.spaces.check();
                self.hosting
                    .spaces
                    .pending
                    .insert(token, Pending::New { description, issue });
                self.check_repository(token, repo, None);
            }
            None => {
                self.hosting.spaces.description = Some((description, issue));
                let effects = self
                    .dispatcher
                    .run_from_host(&mut self.editor, "space-add-repo");
                if effects.redraw {
                    self.request_redraw();
                }
            }
        }
    }

    /// `space-add-repo`: the path is looked at, then added to the space in front, or makes the
    /// space a `space-new` with no repository waits for.
    fn add_repository(&mut self, text: &str) {
        let path = PathBuf::from(text);
        if !path.is_absolute() {
            return self
                .editor
                .message("A repository's path must be absolute".to_owned());
        }
        let pending = match self.hosting.spaces.description.take() {
            Some((description, issue)) => Pending::New { description, issue },
            None => match self.front_space() {
                Some(space) => Pending::Add { space },
                None => return self.editor.message("No space in front".to_owned()),
            },
        };
        let token = self.hosting.spaces.check();
        self.hosting.spaces.pending.insert(token, pending);
        self.check_repository(token, path, None);
    }

    /// Asks the worker whether `path` is a repository's main checkout, for `token`; for an
    /// agent's path, `known` the repositories oso knows, and the path must name it with no link
    /// on the way.
    fn check_repository(&mut self, token: RepoCheck, path: PathBuf, known: Option<Vec<PathBuf>>) {
        let as_named = known.is_some();
        match &self.sessions {
            Some(worker) => worker.send(Job::Space(SpaceJob::CheckRepository {
                check: token,
                path,
                as_named,
                known: known.unwrap_or_default(),
            })),
            None => {
                self.hosting.spaces.pending.remove(&token);
                self.editor
                    .message("Spaces need the sessions worker, which did not start".to_owned());
            }
        }
    }

    /// The worker looked at `path` for `token`.
    pub(in crate::app) fn repository_checked(
        &mut self,
        token: RepoCheck,
        path: &Path,
        member: Result<Member, String>,
        known: bool,
    ) {
        let pending = match self.hosting.spaces.pending.remove(&token) {
            Some(Pending::Agent(look)) => {
                return self.agent_repository_checked(*look, member, known);
            }
            Some(pending) => pending,
            None => return,
        };
        let member = match member {
            Ok(member) => member,
            Err(why) => return self.editor.message(printable(&why)),
        };
        let now = now_ms();
        match pending {
            Pending::New { description, issue } => {
                self.make_new_space_checked(description, issue, member, now);
            }
            Pending::Agent(_) => {}
            Pending::Add { space } => {
                let spaces = self.watch.spaces_mut();
                let Some(at) = spaces.find(&space) else {
                    return;
                };
                let shown = printable(&path.display().to_string());
                match spaces.add_member(at, member, now) {
                    // A running orchestrator not given it is given it once trusted, after
                    // this event (ADR 0136, Q5; ADR 0185).
                    Ok(()) => self
                        .editor
                        .message(format!("Added {shown} to space {}", self.space_label(at))),
                    Err(NotAdded::Already) => self
                        .editor
                        .message(format!("The space has {shown} already")),
                    Err(NotAdded::Full) => self
                        .editor
                        .message(format!("A space holds at most {MAX_MEMBERS} repositories")),
                }
            }
        }
        self.sessions_touched();
        self.request_redraw();
    }

    /// `[spaces] root` as it is now, its `~/` expanded; `None` with no home directory for it.
    pub(in crate::app) fn spaces_root_now(&self) -> Option<PathBuf> {
        let home = oso_platform::privacy::home();
        crate::config::expand(self.configuration.spaces_root(), home.as_deref())
    }

    /// Asks the worker to make space `at`'s directory under `[spaces] root`, showing it after
    /// when `show`, and starting its orchestrator after when `start`. Its slug is first made
    /// unlike every session's name, as it is fixed once the directory is made (ADR 0159). One
    /// job a space at a time: a second would make another directory and rename the space.
    pub(in crate::app) fn make_space_directory(&mut self, at: usize, show: bool, start: bool) {
        let Some(id) = self.watch.spaces().stored(at).map(|s| s.id.clone()) else {
            return;
        };
        // Under `[spaces] root` as the person has it (ADR 0173): the space found again by its
        // id, as others may have come or gone meanwhile.
        if self.starts_wait() {
            return self.hold_start(move |app| {
                if let Some(at) = app.watch.spaces().find(&id) {
                    app.make_space_directory(at, show, start);
                }
            });
        }
        if self.hosting.spaces.making.contains(&id) {
            return self
                .editor
                .message("The space's directory is being made".to_owned());
        }
        let home = oso_platform::privacy::home();
        let root = crate::config::expand(self.configuration.spaces_root(), home.as_deref());
        let Some(root) = root else {
            let why = "[spaces] root starts with ~/, and oso found no home directory";
            if let Some(made) = self.hosting.spaces.agent_made.remove(&id) {
                made.fail(why);
            }
            return self.editor.message(why.to_owned());
        };
        if self.sessions.is_none() {
            if let Some(made) = self.hosting.spaces.agent_made.remove(&id) {
                made.fail("the sessions worker did not start");
            }
            return;
        }
        let taken = self.session_name_taken();
        (self.watch.spaces_mut()).free_slug(at, &taken, now_ms());
        let Some(stored) = self.watch.spaces().stored(at) else {
            return;
        };
        let (name, members) = (stored.name.clone(), stored.members.clone());
        let taken: Vec<String> = (self.watch.spaces().iter())
            .filter(|space| space.id() != &id)
            .map(|space| space.name().to_owned())
            .collect();
        if let Some(worker) = &self.sessions {
            worker.send(Job::Space(SpaceJob::MakeDirectory {
                id: id.clone(),
                root,
                name,
                members,
                taken,
                exact: false,
            }));
        }
        let spaces = &mut self.hosting.spaces;
        if show {
            spaces.show_directory.insert(id.clone());
        }
        if start {
            spaces.start_after.insert(id.clone());
        }
        spaces.making.insert(id);
    }

    /// The worker made space `id`'s directory, or said why not, and looked at its
    /// repositories.
    pub(in crate::app) fn space_directory_made(
        &mut self,
        id: &SpaceId,
        made: Result<Made, String>,
        identities: Vec<Member>,
    ) {
        self.hosting.spaces.making.remove(id);
        let show = self.hosting.spaces.show_directory.remove(id);
        let start = self.hosting.spaces.start_after.remove(id);
        let taken = self.session_name_taken();
        let spaces = self.watch.spaces_mut();
        let Some(at) = spaces.find(id) else {
            return;
        };
        for looked in &identities {
            spaces.set_identity(at, looked);
        }
        match made {
            Ok(Made {
                path,
                identity,
                device,
                name,
                asked,
            }) => {
                let names = (name.as_str(), asked.as_str());
                let kept = (identity, device);
                spaces.set_directory(at, path.clone(), kept, names, &taken, now_ms());
                if show {
                    self.show_listing(path);
                }
                if start {
                    self.launch_orchestrator(at, None);
                }
            }
            Err(why) => {
                // `o` later is the person's own key, shown where it is pressed.
                self.hosting.spaces.placeholders.remove(id);
                if let Some(made) = self.hosting.spaces.agent_made.remove(id) {
                    made.fail(&printable(&why));
                }
                self.editor.message(printable(&why));
            }
        }
        self.sessions_touched();
        self.request_redraw();
    }

    /// `space-remove-repo`: refused while a session of the space runs in the repository.
    fn remove_repository(&mut self, name: &str) {
        let Some(at) = self.watch.spaces().current() else {
            return self.editor.message("No space in front".to_owned());
        };
        let Some(root) = self.watch.spaces().member_named(name) else {
            return self
                .editor
                .message(format!("The space has no repository {}", printable(name)));
        };
        let busy = self.hosting.table().iter().find(|session| {
            session.runs()
                && self.space_of_session(session) == Some(at)
                && session.directory.starts_with(&root)
        });
        if let Some(session) = busy {
            let who = printable(&session.name);
            return self
                .editor
                .message(format!("Session {who} runs in it; stop it first"));
        }
        if self.watch.spaces_mut().remove_member(at, &root, now_ms()) {
            self.editor
                .message(format!("Took {} out of the space", printable(name)));
        }
    }

    /// `space-reopen`.
    fn reopen_space(&mut self, name: &str) {
        let Some(at) = self.watch.spaces().archived_named(name) else {
            return self
                .editor
                .message(format!("No closed space {}", printable(name)));
        };
        self.watch.spaces_mut().reopen(at, now_ms());
        self.enter_space(at);
        let name = self.space_label(at);
        self.editor.message(format!("Space {name} open again"));
    }

    /// `space-instructions`: the file is found, its directory made, on the worker.
    fn space_instructions(&mut self) {
        let Some(id) = self.front_space() else {
            return self.editor.message("No space in front".to_owned());
        };
        match (&self.sessions, self.hosting.state_directory()) {
            (Some(worker), Some(state)) => {
                worker.send(Job::Space(SpaceJob::Instructions { id, state }));
            }
            _ => self
                .editor
                .message("Instructions need oso's state directory".to_owned()),
        }
    }

    /// The worker found space `id`'s instructions' file: it is visited.
    pub(in crate::app) fn instructions_ready(
        &mut self,
        id: &SpaceId,
        file: Result<PathBuf, String>,
    ) {
        if self.watch.spaces().find(id).is_none() {
            return;
        }
        match file {
            // Through the editor's visits, so that a buffer of it already open is shown.
            Ok(file) => {
                self.editor.request_visit(file, oso_core::load::UNASKED);
                self.serve_files();
            }
            Err(why) => self.editor.message(printable(&why)),
        }
        self.request_redraw();
    }

    /// `space-directory`: listed, made first when it has none.
    fn space_directory(&mut self) {
        let Some(at) = self.watch.spaces().current() else {
            return self.editor.message("No space in front".to_owned());
        };
        match self
            .watch
            .spaces()
            .stored(at)
            .and_then(|s| s.directory.clone())
        {
            Some(directory) => self.show_listing(directory),
            None => self.make_space_directory(at, true, false),
        }
    }

    /// Lists `directory` in the selected window, as `dired` does.
    fn show_listing(&mut self, directory: PathBuf) {
        self.editor.request_listing(ListingRequest::Open {
            directory,
            point: None,
        });
        self.serve_listings();
        self.request_redraw();
    }

    /// The repository of the selected buffer: its project's root, or for a worktree, the
    /// repository git listed it under, else the deepest repository of a space above it.
    fn selected_repository(&self) -> Option<PathBuf> {
        let side = self.editor.side_window();
        let window = self.editor.window();
        let buffer = if Some(window.id()) == side {
            self.editor
                .windows()
                .find(|w| Some(w.id()) != side)
                .map(oso_core::window::Window::buffer)?
        } else {
            window.buffer()
        };
        let project = self.editor.buffer(buffer)?.project()?;
        let root = self.editor.project(project)?.root().to_path_buf();
        if let Some(repo) = self.listed_repository_of(&root) {
            return Some(repo);
        }
        let above = self
            .watch
            .spaces()
            .members()
            .into_iter()
            .filter(|member| root.starts_with(member) && *member != root)
            .max_by_key(|member| member.components().count());
        Some(above.unwrap_or(root))
    }

    /// The id of the space in front.
    fn front_space(&self) -> Option<SpaceId> {
        let spaces = self.watch.spaces();
        spaces
            .current()
            .and_then(|at| spaces.get(at))
            .map(|space| space.id().clone())
    }

    /// Space `at` as the person sees it called (ADR 0159).
    pub(in crate::app) fn space_label(&self, at: usize) -> String {
        self.watch
            .spaces()
            .get(at)
            .map_or_else(String::new, |space| space.label().to_owned())
    }

    /// After the space requests of an event: a description `space-new` waited with is dropped
    /// once no prompt is open, as `space-add-repo`'s was closed without an answer, and so is a
    /// rename whose prompt closed.
    pub(in crate::app) fn forget_unanswered_space(&mut self) {
        if self.hosting.spaces.description.is_some() && self.editor.prompt().is_none() {
            self.hosting.spaces.description = None;
        }
        // A rename whose prompt closed with no answer: a later answer names no space.
        if let Some((prompt, _)) = self.hosting.spaces.renaming
            && !self.editor.prompts().iter().any(|p| p.id() == prompt)
        {
            self.hosting.spaces.renaming = None;
        }
        self.forget_unanswered_issue();
        self.forget_unanswered_duplicate();
        self.forget_unanswered_delete();
        self.forget_unanswered_move();
    }
}

/// `path` as its components spell it, for comparing paths through a set.
pub(in crate::app) fn spelled(path: &Path) -> PathBuf {
    path.components().collect()
}

/// `text` as the echo area may show it, whole: no control or invisible character, as such a
/// one in a directory's name could make the line read otherwise than it is.
pub(in crate::app) fn printable(text: &str) -> String {
    text.chars().filter(|&c| is_plain(c)).collect()
}
