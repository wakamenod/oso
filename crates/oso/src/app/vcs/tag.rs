//! Tags in the app (ADR 0127, step 3c, part 3): the tag menu's heads, the prompts they open in
//! turn (a tag, then a remote for a push or a remote's delete), the question before each act,
//! and starting it on the repository's run thread.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here runs git or waits for
//! it: the repository's run thread lists the tags and remotes, plans and runs.
//!
//! - Each step reads on the run thread first, then opens its prompt or question as its keys
//!   would, but only while the person is still in that status with no prompt open; an answer
//!   counts only for the status and the prompt it was asked over, and one closed without it is
//!   forgotten, as a branch's is.
//! - A local delete and a push take a tag the prompt listed; a remote's delete takes any name
//!   typed, as a remote may have tags this repository has not.
//! - A remote is asked for only when there are several.
//! - Every act asks first, naming the tag, its id and the remote; its `y` runs exactly what the
//!   question named.

use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::editor::{GitRequest, TagAction};
use oso_core::minibuffer::PromptId;

use super::super::App;
use super::runs::{MAX_SAID, RUNNING};
use crate::commands::review::one_line;
use crate::commands::vcs::tag::{TAG_REMOTES_LIST, TAGS_LIST};
use crate::vcs::run::RunRequest;
use crate::vcs::tag::{TagAct, TagPlan, TagRead, TagReport};

/// What a tag's prompt reads.
enum Reads {
    /// The tag to `act` on, of those listed.
    Tag(TagAct, Vec<String>),
    /// The remote to `act` on the tag `name` at, of those `remotes`.
    Remote {
        act: TagAct,
        name: String,
        remotes: Vec<String>,
    },
}

/// What the run thread is reading for a head.
enum Waiting {
    /// The tags, for `act`'s prompt.
    Tags(TagAct),
    /// The remotes, for `act` on the tag named.
    Remotes(TagAct, String),
    /// An act's plan, for its question.
    Plan,
}

/// A prompt waiting for its answer, opened over the status `status`.
struct Prompted {
    status: BufferId,
    prompt: PromptId,
    reads: Reads,
}

/// An act waiting for the `y` to the question `prompt`, asked over `status`.
struct Asked {
    status: BufferId,
    prompt: PromptId,
    plan: TagPlan,
}

/// A repository's tag heads waiting: a read from the run thread, a prompt, a question.
#[derive(Default)]
pub(super) struct Tagging {
    reading: Option<(BufferId, Waiting)>,
    prompt: Option<Prompted>,
    asked: Option<Asked>,
}

impl Tagging {
    /// Whether the run thread has a list or a plan to give back.
    pub(super) fn planning(&self) -> bool {
        self.reading.is_some()
    }

    /// Forgets a prompt or a question that `open` says is no longer open.
    pub(super) fn forget_closed(&mut self, open: impl Fn(PromptId) -> bool) {
        self.prompt.take_if(|wait| !open(wait.prompt));
        self.asked.take_if(|asked| !open(asked.prompt));
    }
}

impl App {
    /// Carries out what the tag menu's heads, and the prompts and question they open, asked.
    pub(super) fn git_tag_request(&mut self, request: GitRequest) {
        let GitRequest::Tag { buffer, action } = request else {
            // The others are not a tag's (`requests::concern`).
            return;
        };
        let Some((project, root, _)) = self.trusted_status(buffer) else {
            return;
        };
        let index = self.git_repo(project, &root);
        if self.repo_busy(project) {
            return self.editor.message(RUNNING);
        }
        let tags = &mut self.gits.commits.repos[index].branches.tags;
        let reads = (tags.prompt.take())
            .filter(|wait| wait.status == buffer)
            .map(|wait| wait.reads);
        let asked = tags.asked.take().filter(|wait| wait.status == buffer);
        let act = match action {
            TagAction::Delete => TagAct::Delete,
            TagAction::Push => TagAct::Push,
            TagAction::DeleteRemote => TagAct::DeleteRemote,
            TagAction::Picked(text) => return self.tag_picked(index, buffer, reads, &text),
            TagAction::Remote(text) => return self.tag_remote_picked(index, buffer, reads, &text),
            TagAction::Confirmed => {
                return match asked {
                    Some(Asked { plan, .. }) => self.run_tag(index, plan),
                    None => self
                        .editor
                        .message("What was asked about is gone: t asks again"),
                };
            }
        };
        self.read_for_tag(index, buffer, TagRead::List, Waiting::Tags(act));
    }

    /// Asks the run thread for `read`, keeping what waits for it over the status `status`.
    fn read_for_tag(&mut self, index: usize, status: BufferId, read: TagRead, waiting: Waiting) {
        if self.ask_runner(index, RunRequest::TagRead(read)) {
            self.gits.commits.repos[index].branches.tags.reading = Some((status, waiting));
        }
    }

    /// The run thread read what a tag's head waited for in the repository at `index`.
    pub(super) fn tag_reported(&mut self, index: usize, report: TagReport) {
        let tags = &mut self.gits.commits.repos[index].branches.tags;
        let Some((status, waiting)) = tags.reading.take() else {
            return;
        };
        let said = |why: String| one_line(&why, MAX_SAID);
        match (report, waiting) {
            (TagReport::Listed(Err(why)) | TagReport::Remotes(Err(why)), _) => {
                self.editor.message(format!("git: {}", said(why)));
            }
            (TagReport::Planned(Err(why)), _) => self.editor.message(said(why)),
            _ if !self.still_at(status) => self.editor.message("The tags are read: t asks again"),
            (TagReport::Listed(Ok(names)), Waiting::Tags(act)) => {
                self.tags_listed(index, status, act, names);
            }
            (TagReport::Remotes(Ok(remotes)), Waiting::Remotes(act, name)) => {
                self.tag_remotes_listed(index, status, (act, name), remotes);
            }
            (TagReport::Planned(Ok(plan)), Waiting::Plan) => self.tag_planned(index, status, plan),
            // A report that is not the one waited for: forgotten, as the run thread answers in
            // order.
            _ => {}
        }
    }

    /// The tags for `act`'s prompt, over the status `status`.
    fn tags_listed(&mut self, index: usize, status: BufferId, act: TagAct, names: Vec<String>) {
        // A remote may have tags this repository has not: its delete takes a name typed.
        if names.is_empty() && act != TagAct::DeleteRemote {
            return self.editor.message("There are no tags here");
        }
        let items: Arc<[Candidate]> = (names.iter())
            .map(|name| Candidate::new(name.as_str(), "", ""))
            .collect();
        self.editor.set_listed(TAGS_LIST, items);
        self.open_tag_prompt(index, status, "git-tag-pick", Reads::Tag(act, names));
    }

    /// The tag a prompt read as `text`: a local delete plans at once, the others ask for a
    /// remote first.
    fn tag_picked(&mut self, index: usize, status: BufferId, reads: Option<Reads>, text: &str) {
        let Some(Reads::Tag(act, names)) = reads else {
            return self.editor.message("The prompt is gone: t asks again");
        };
        let name = text.trim();
        if name.is_empty() {
            return self.editor.message("No tag was named");
        }
        if act != TagAct::DeleteRemote && !names.iter().any(|listed| listed == name) {
            return self.editor.message(format!(
                "{} is not one of the tags listed",
                one_line(name, 80)
            ));
        }
        let name = name.to_owned();
        if act.remote() {
            self.read_for_tag(index, status, TagRead::Remotes, Waiting::Remotes(act, name));
        } else {
            let read = TagRead::Plan {
                name,
                act,
                remote: None,
            };
            self.read_for_tag(index, status, read, Waiting::Plan);
        }
    }

    /// The remotes for `act` on the tag `name`: the only one is taken, several are asked about.
    fn tag_remotes_listed(
        &mut self,
        index: usize,
        status: BufferId,
        (act, name): (TagAct, String),
        remotes: Vec<String>,
    ) {
        match remotes.as_slice() {
            [] => self
                .editor
                .message("The repository has no remote: git remote add makes one"),
            [remote] => {
                let remote = Some(remote.clone());
                let read = TagRead::Plan { name, act, remote };
                self.read_for_tag(index, status, read, Waiting::Plan);
            }
            _ => {
                let items: Arc<[Candidate]> = (remotes.iter())
                    .map(|remote| Candidate::new(remote.as_str(), "", ""))
                    .collect();
                self.editor.set_listed(TAG_REMOTES_LIST, items);
                let reads = Reads::Remote { act, name, remotes };
                self.open_tag_prompt(index, status, "git-tag-remote", reads);
            }
        }
    }

    /// The remote a prompt read as `text`, one of those it listed.
    fn tag_remote_picked(
        &mut self,
        index: usize,
        status: BufferId,
        reads: Option<Reads>,
        text: &str,
    ) {
        let Some(Reads::Remote { act, name, remotes }) = reads else {
            return self.editor.message("The prompt is gone: t asks again");
        };
        let text = text.trim();
        let Some(remote) = remotes.into_iter().find(|remote| remote == text) else {
            return self.editor.message(format!(
                "{} is not one of the remotes listed",
                one_line(text, 80)
            ));
        };
        let read = TagRead::Plan {
            name,
            act,
            remote: Some(remote),
        };
        self.read_for_tag(index, status, read, Waiting::Plan);
    }

    /// Asks before `plan` runs, over the status `status`.
    fn tag_planned(&mut self, index: usize, status: BufferId, plan: TagPlan) {
        let verbs = match plan.act {
            TagAct::Push => ["push", "keep"],
            TagAct::Delete | TagAct::DeleteRemote => ["delete", "keep"],
        };
        if let Some(prompt) = self.ask_bound(&plan.question(), "git-tag-confirmed", verbs) {
            self.gits.commits.repos[index].branches.tags.asked = Some(Asked {
                status,
                prompt,
                plan,
            });
        }
    }

    /// Opens `command`'s prompt over the status `status`, and keeps it for its answer.
    fn open_tag_prompt(&mut self, index: usize, status: BufferId, command: &str, reads: Reads) {
        if let Some(prompt) = self.open_host_prompt(command) {
            self.gits.commits.repos[index].branches.tags.prompt = Some(Prompted {
                status,
                prompt,
                reads,
            });
        }
    }

    /// Starts `plan` in the repository at `index`.
    fn run_tag(&mut self, index: usize, plan: TagPlan) {
        let (title, done) = (plan.title(), plan.done());
        let pass = self.pass_env();
        if self.ask_runner(index, RunRequest::Tag { run: plan, pass }) {
            self.run_began(index, title, done);
        }
    }
}
