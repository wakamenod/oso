//! Pushes, pulls and fetches in the app (ADR 0127, step 2): where a push goes, the prompt it
//! opens when the branch has no target, the question before a forced one, and starting each run
//! on the repository's run thread.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here runs git or waits for
//! it: the repository's run thread, `oso-vcs-run`, plans each push and runs it, and reports
//! here.
//!
//! - A push is planned on the run thread first, from git's own configuration (Q4): with no
//!   target, the remotes go to a prompt (`git-push-to-remote`), and `e`'s remote branches to
//!   another that takes any name (`git-push-to`), each opened as its keys would open it.
//! - A forced push asks first, naming the commits it would drop; the `y` runs what was asked,
//!   with the lease read as it was planned, so that git refuses it if the remote moved since.
//! - A plan that asks the person, a prompt or a question, opens it only while they are still
//!   in the status with no prompt open; one that comes back late says to ask again.
//! - One run at a time in a repository, a plan waiting counted as one.
//! - A pull's `e` (ADR 0225) asks the run thread for the remote branches to pick from, waiting
//!   as a push's plan does, and its prompt (`git-pull-from`) is held as a push's, with how the
//!   menu said to pull; each prompt takes only its own kind's answer.

use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::editor::{FetchFrom, GitRequest, PullFrom, PullHow, PushSwitches, PushTarget};
use oso_core::minibuffer::PromptId;

use super::super::App;
use super::pr::AfterRun;
use super::runs::{MAX_SAID, RUNNING};
use crate::commands::review::one_line;
use crate::commands::vcs::remote::{REMOTES_LIST, SOURCES_LIST, TARGETS_LIST};
use crate::git::printable;
use crate::vcs::remote::{Push, fetch_title, pull_title, pull_title_from};
use crate::vcs::run::{Planned, RemoteRun, RunRequest, Source, Want};

/// A push being planned, or a pull's list being read, asked from the status `status`.
pub(super) struct Planning {
    status: BufferId,
    plans: Plans,
}

/// What the run thread is asked to plan.
enum Plans {
    /// A push from the push menu, with its `switches`.
    Push(PushSwitches),
    /// A pull request's push (step 5a-2): the branch it must push, and what follows it.
    PrPush(String, AfterRun),
    /// The remote branches a pull's `e` picks from, to pull as `how` says (ADR 0225).
    PullSources(PullHow),
}

/// A push or a pull waiting for the answer to the prompt `prompt` it opened over the status
/// `status`.
pub(super) struct Prompted {
    status: BufferId,
    prompt: PromptId,
    reads: Reads,
}

/// A forced push waiting for the `y` to the question `prompt`, asked over the status `status`.
pub(super) struct Asked {
    status: BufferId,
    prompt: PromptId,
    push: Push,
}

/// What a push's or a pull's prompt reads, and how what it reads is pushed or pulled.
#[derive(Clone, Copy)]
enum Reads {
    /// A remote, to push to the branch's own name there with `switches`, set as the upstream if
    /// `set_upstream`.
    Remote {
        set_upstream: bool,
        switches: PushSwitches,
    },
    /// `REMOTE/BRANCH` to push to with `switches`.
    Branch { switches: PushSwitches },
    /// `REMOTE/BRANCH` to pull from, as `how` says (ADR 0225).
    Source { how: PullHow },
}

impl Reads {
    fn pulls(self) -> bool {
        matches!(self, Reads::Source { .. })
    }
}

/// A repository's pushes and pulls waiting: one being planned, its prompt, and the question
/// asked. A prompt or a question closed without its answer is forgotten, so that nothing runs
/// what was refused, and an answer runs only for the status it was asked over.
#[derive(Default)]
pub(super) struct Pushes {
    pub(super) planning: Option<Planning>,
    prompt: Option<Prompted>,
    asked: Option<Asked>,
}

impl App {
    /// Carries out what the push, pull and fetch menus' heads asked.
    pub(super) fn git_remote_request(&mut self, request: GitRequest) {
        match request {
            GitRequest::Push {
                buffer,
                target,
                switches,
            } => self.push_git(buffer, target, switches),
            GitRequest::Pull { buffer, how, from } => self.pull_git(buffer, how, from),
            GitRequest::Fetch { buffer, from } => self.fetch_git(buffer, from),
            // The others are not a remote's (`requests::concern`).
            _ => {}
        }
    }

    /// The repository of the status `buffer`, if it may start a run now; else says why not,
    /// `no_upstream` when the run needs an upstream the branch lacks, and refusing while
    /// something is stopped if `not_stopped` (a pull, step 3a, Q6).
    fn remote_repo(
        &mut self,
        buffer: BufferId,
        no_upstream: Option<&str>,
        not_stopped: bool,
    ) -> Option<usize> {
        let (project, root, built) = self.trusted_status(buffer)?;
        let index = self.git_repo(project, &root);
        if self.repo_busy(project) {
            self.editor.message(RUNNING);
            return None;
        }
        if not_stopped && self.refused_while_stopped(&built) {
            return None;
        }
        if built.branch.head.is_none() {
            self.editor
                .message("HEAD is detached: check out a branch first");
            return None;
        }
        if let Some(why) = no_upstream.filter(|_| built.branch.upstream.is_none()) {
            self.editor.message(why);
            return None;
        }
        Some(index)
    }

    fn push_git(&mut self, buffer: BufferId, target: PushTarget, switches: PushSwitches) {
        if target == PushTarget::Asked {
            return self.push_asked(buffer);
        }
        let Some(index) = self.remote_repo(buffer, None, false) else {
            return;
        };
        let pushes = &mut self.gits.commits.repos[index].pushes;
        pushes.asked = None;
        // A pull's prompt takes no push's answer, and stays.
        let prompted = pushes.prompt.take_if(|wait| !wait.reads.pulls());
        let (want, switches) = match target {
            PushTarget::PushRemote => (Want::PushRemote, switches),
            PushTarget::Upstream => (Want::Upstream, switches),
            PushTarget::Elsewhere => (Want::Elsewhere, switches),
            PushTarget::Named(_) if prompted.as_ref().is_some_and(|p| p.status != buffer) => {
                return self
                    .editor
                    .message("That prompt was for another status's push: P again there");
            }
            PushTarget::Named(answer) => match prompted.map(|wait| wait.reads) {
                Some(Reads::Remote {
                    set_upstream,
                    switches,
                }) => (
                    Want::Remote {
                        remote: answer,
                        set_upstream,
                    },
                    switches,
                ),
                Some(Reads::Branch { switches }) => (Want::Branch(answer), switches),
                Some(Reads::Source { .. }) => return,
                // Run by name, with no menu before it: a `/` names a branch.
                None if answer.contains('/') => (Want::Branch(answer), switches),
                None => (
                    Want::Remote {
                        remote: answer,
                        set_upstream: false,
                    },
                    switches,
                ),
            },
            PushTarget::Asked => return,
        };
        if self.ask_runner(
            index,
            RunRequest::Remote(RemoteRun::Plan { want, switches }),
        ) {
            self.gits.commits.repos[index].pushes.planning = Some(Planning {
                status: buffer,
                plans: Plans::Push(switches),
            });
        }
    }

    /// Pushes `branch`, the status `buffer`'s, to `remote`'s branch of that name before a pull
    /// request is made of it (step 5a-2), setting the upstream if `set_upstream`; `then` follows
    /// the push it plans, and nothing else. Whether the push was asked for.
    pub(super) fn push_for_pr(
        &mut self,
        buffer: BufferId,
        (remote, set_upstream): (String, bool),
        branch: String,
        then: AfterRun,
    ) -> bool {
        let Some(index) = self.remote_repo(buffer, None, false) else {
            return false;
        };
        let want = Want::Remote {
            remote,
            set_upstream,
        };
        let switches = PushSwitches::default();
        let asked = self.ask_runner(
            index,
            RunRequest::Remote(RemoteRun::Plan { want, switches }),
        );
        if asked {
            let pushes = &mut self.gits.commits.repos[index].pushes;
            pushes.planning = Some(Planning {
                status: buffer,
                plans: Plans::PrPush(branch, then),
            });
        }
        asked
    }

    /// `y` to the question before a forced push: runs what it asked about.
    fn push_asked(&mut self, buffer: BufferId) {
        let Some(index) = self.remote_repo(buffer, None, false) else {
            return;
        };
        match self.gits.commits.repos[index].pushes.asked.take() {
            Some(asked) if asked.status == buffer => self.run_push(index, asked.push),
            _ => self
                .editor
                .message("The forced push asked about is gone: P -f asks again"),
        }
    }

    /// The run thread planned a push in the repository at `index`.
    pub(super) fn push_planned(&mut self, index: usize, planned: Result<Planned, String>) {
        let Some(wait) = self.gits.commits.repos[index].pushes.planning.take() else {
            return;
        };
        let switches = match wait.plans {
            Plans::Push(switches) => switches,
            Plans::PrPush(branch, then) => {
                return self.pr_push_planned(index, planned, (branch, then));
            }
            // A pull's list comes as its own report, not as a push's plan.
            Plans::PullSources(_) => return,
        };
        let (list, command, reads, items) = match planned {
            Err(why) => {
                // Echoed, not logged: git's words may quote the repository.
                return self
                    .editor
                    .message(format!("git: {}", one_line(&why, MAX_SAID)));
            }
            // What asks the person opens only while they are still in that status with no prompt
            // open: a plan that comes back late opens nothing over what they do now.
            Ok(Planned::Ready(push))
                if push.switches.force_with_lease && !self.still_at(wait.status) =>
            {
                return self.editor.message("The push is planned: P asks again");
            }
            Ok(Planned::Ready(push)) if push.switches.force_with_lease => {
                let question = push.question();
                let yes = "git-push-confirmed";
                if let Some(prompt) = self.ask_bound(&question, yes, ["push", "keep"]) {
                    self.gits.commits.repos[index].pushes.asked = Some(Asked {
                        status: wait.status,
                        prompt,
                        push,
                    });
                }
                return;
            }
            Ok(Planned::Ready(push)) => return self.run_push(index, push),
            Ok(Planned::Remote {
                remotes,
                set_upstream,
            }) => (
                REMOTES_LIST,
                "git-push-to-remote",
                Reads::Remote {
                    set_upstream,
                    switches,
                },
                remotes,
            ),
            Ok(Planned::Branch { targets }) => (
                TARGETS_LIST,
                "git-push-to",
                Reads::Branch { switches },
                targets,
            ),
        };
        self.open_remote_prompt(index, wait.status, (list, command, reads), &items);
    }

    /// The run thread listed the remote branches a pull's `e` picks from (ADR 0225).
    pub(super) fn pull_sources_listed(
        &mut self,
        index: usize,
        sources: Result<Vec<String>, String>,
    ) {
        let pushes = &mut self.gits.commits.repos[index].pushes;
        let waiting = pushes
            .planning
            .take_if(|wait| matches!(wait.plans, Plans::PullSources(_)));
        let Some(Planning {
            status,
            plans: Plans::PullSources(how),
        }) = waiting
        else {
            return;
        };
        match sources {
            Err(why) => self
                .editor
                .message(format!("git: {}", one_line(&why, MAX_SAID))),
            Ok(sources) => {
                let opens = (SOURCES_LIST, "git-pull-from", Reads::Source { how });
                self.open_remote_prompt(index, status, opens, &sources);
            }
        }
    }

    /// Opens `command`'s prompt over the status `status`, which reads as `reads`, completing
    /// over `items` as `list`; only while the person is still in that status with no prompt
    /// open, as a plan that comes back late opens nothing over what they do now.
    fn open_remote_prompt(
        &mut self,
        index: usize,
        status: BufferId,
        (list, command, reads): (&'static str, &'static str, Reads),
        items: &[String],
    ) {
        if !self.still_at(status) {
            return self.editor.message(if reads.pulls() {
                "The pull is planned: F e asks again"
            } else {
                "The push is planned: P asks again"
            });
        }
        let items: Arc<[Candidate]> = (items.iter())
            .map(|item| Candidate::new(item.as_str(), "", ""))
            .collect();
        self.editor.set_listed(list, items);
        // Only a prompt this opened takes the answer.
        if let Some(prompt) = self.open_host_prompt(command) {
            self.gits.commits.repos[index].pushes.prompt = Some(Prompted {
                status,
                prompt,
                reads,
            });
        }
    }

    /// A pull request's push runs only as planned for it: `branch`, to its own name there, with
    /// `then` after it.
    fn pr_push_planned(
        &mut self,
        index: usize,
        planned: Result<Planned, String>,
        (branch, then): (String, AfterRun),
    ) {
        match planned {
            Ok(Planned::Ready(push)) if push.branch == branch => {
                self.run_push_then(index, push, Some(then));
            }
            Ok(Planned::Ready(push)) => self.editor.message(format!(
                "{} is checked out, not {}: the pull request is not made",
                printable(&push.branch, 80),
                printable(&branch, 80)
            )),
            Err(why) => self.editor.message(format!(
                "git: {}; the pull request is not made",
                one_line(&why, MAX_SAID)
            )),
            Ok(_) => self
                .editor
                .message("The push is not planned as asked: the pull request is not made"),
        }
    }

    /// After the requests: forgets each push's or pull's prompt, or a push's question, that closed without its
    /// answer, by `n`, `C-g` or another prompt over it.
    pub(super) fn forget_closed_pushes(&mut self) {
        let editor = &self.editor;
        let open = |id: PromptId| editor.prompts().iter().any(|prompt| prompt.id() == id);
        for repo in &mut self.gits.commits.repos {
            let pushes = &mut repo.pushes;
            if pushes
                .prompt
                .as_ref()
                .is_some_and(|wait| !open(wait.prompt))
            {
                pushes.prompt = None;
            }
            if pushes
                .asked
                .as_ref()
                .is_some_and(|asked| !open(asked.prompt))
            {
                pushes.asked = None;
            }
        }
    }

    /// Starts `push`, planned, in the repository at `index`.
    fn run_push(&mut self, index: usize, push: Push) {
        self.run_push_then(index, push, None);
    }

    /// Starts `push`, with `then` to follow it once it ended.
    fn run_push_then(&mut self, index: usize, push: Push, then: Option<AfterRun>) {
        let title = push.title();
        let done = format!("Pushed {} to {}", push.branch, push.destination());
        let pass = self.pass_env();
        if self.ask_runner(index, RunRequest::Remote(RemoteRun::Push { push, pass })) {
            self.run_began(index, title, done);
            if let Some(run) = self.gits.commits.repos[index].run.as_mut() {
                run.then = then;
            }
        }
    }

    fn pull_git(&mut self, buffer: BufferId, how: PullHow, from: PullFrom) {
        let no_upstream = "The branch has no upstream: P u sets one";
        let upstream = (from == PullFrom::Upstream).then_some(no_upstream);
        let Some(index) = self.remote_repo(buffer, upstream, true) else {
            return;
        };
        let pushes = &mut self.gits.commits.repos[index].pushes;
        pushes.asked = None;
        // A push's prompt takes no pull's answer, and stays.
        let prompted = pushes.prompt.take_if(|wait| wait.reads.pulls());
        let (how, source, title) = match from {
            PullFrom::Upstream => (how, Source::Upstream, pull_title(how).to_owned()),
            // The run thread finds where `P p` pushes, and names it in the log.
            PullFrom::PushRemote => (
                how,
                Source::PushRemote,
                format!("{} from the push target", pull_title(how)),
            ),
            PullFrom::Elsewhere => return self.plan_pull_sources(index, buffer, how),
            PullFrom::Named(_) if prompted.as_ref().is_some_and(|p| p.status != buffer) => {
                return self
                    .editor
                    .message("That prompt was for another status's pull: F e again there");
            }
            PullFrom::Named(answer) => {
                let how = match prompted.map(|wait| wait.reads) {
                    Some(Reads::Source { how }) => how,
                    // Run by name, with no menu before it.
                    _ => how,
                };
                let title = pull_title_from(how, &printable(answer.trim(), 80));
                (how, Source::Branch(answer), title)
            }
        };
        let pass = self.pass_env();
        let done = match how {
            PullHow::FfOnly => "Pulled, fast-forward",
            PullHow::Rebase if source == Source::Upstream => "Pulled, rebased onto the upstream",
            PullHow::Rebase => "Pulled, rebased onto what came",
            PullHow::Merge => "Pulled, merged",
        };
        let run = RemoteRun::Pull {
            how,
            from: source,
            pass,
        };
        if self.ask_runner(index, RunRequest::Remote(run)) {
            self.run_began(index, title, done.to_owned());
        }
    }

    /// Asks the run thread for the remote branches a pull's `e` picks from, to pull as `how`
    /// says (ADR 0225).
    fn plan_pull_sources(&mut self, index: usize, buffer: BufferId, how: PullHow) {
        if self.ask_runner(index, RunRequest::Remote(RemoteRun::PullSources)) {
            self.gits.commits.repos[index].pushes.planning = Some(Planning {
                status: buffer,
                plans: Plans::PullSources(how),
            });
        }
    }

    fn fetch_git(&mut self, buffer: BufferId, from: FetchFrom) {
        let no_upstream = (from == FetchFrom::Upstream)
            .then_some("The branch has no upstream: f a fetches every remote");
        let Some(index) = self.remote_repo(buffer, no_upstream, false) else {
            return;
        };
        let pass = self.pass_env();
        let title = fetch_title(from);
        let done = match from {
            FetchFrom::Upstream => "Fetched from the upstream's remote",
            FetchFrom::All => "Fetched from every remote",
        };
        if self.ask_runner(index, RunRequest::Remote(RemoteRun::Fetch { from, pass })) {
            self.run_began(index, title.to_owned(), done.to_owned());
        }
    }

    /// The names `[git] pass_env` passes on to a run's hooks.
    pub(super) fn pass_env(&self) -> Vec<String> {
        (self.configuration.git().pass_env.clone()).unwrap_or_default()
    }
}
