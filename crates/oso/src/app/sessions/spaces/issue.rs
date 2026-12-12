//! A space's issue (ADR 0275, section 8, step 7a): `space-new` asks for one after the
//! description, `space-set-issue` sets it later, both through `space-issue-to`'s prompt; an
//! agent's `space_new` may give one. `#N` is kept as typed, then read against the repository on
//! GitHub that the space's first member's remote names, on the worktree jobs' pool and only in
//! a trusted project; with none it stays as typed (Q7-2). `o` and `y` on the space's row open
//! and copy its address, which oso builds and never fetches, for `github.com` or the host
//! `GH_HOST` names only (Q7-1).
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::collections::HashMap;

use oso_core::editor::PullAct;
use oso_core::minibuffer::PromptId;

use crate::app::App;
use crate::commands::agent_sessions::SPACE_ISSUE_TO;
use crate::git::printable;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::issue::Issue;
use crate::sessions::spaces::stored::now_ms;

/// What `space-issue-to`'s prompt was opened for.
#[derive(Debug)]
pub(in crate::app) enum IssueFor {
    /// A `space-new` that read this description: the answer makes the space.
    New(String),
    /// `space-set-issue` of this space.
    Space(SpaceId),
}

/// The issue prompt open, and the reads of a remote under way.
#[derive(Debug, Default)]
pub(in crate::app) struct IssueWork {
    /// The prompt `space-issue-to` opened, and what for: dropped once it closed unanswered.
    asked: Option<(PromptId, IssueFor)>,
    /// The reads of a first member's remote, by token: the space, and its issue as it was asked
    /// about, which a later answer replaces.
    reads: HashMap<u64, (SpaceId, String)>,
    /// The tokens given so far.
    next: u64,
}

impl App {
    /// After the space requests of an event: an issue prompt that closed with no answer is
    /// forgotten, and with it the description a `space-new` waited with.
    pub(super) fn forget_unanswered_issue(&mut self) {
        let asked = &self.hosting.spaces.issue.asked;
        if let Some((prompt, _)) = asked
            && !self.editor.prompts().iter().any(|p| p.id() == *prompt)
        {
            self.hosting.spaces.issue.asked = None;
        }
    }

    /// `space-new`'s second question, after the description: the issue, empty for none.
    pub(super) fn ask_new_space_issue(&mut self, description: String) {
        let Some(prompt) = self.open_host_prompt(SPACE_ISSUE_TO) else {
            return self.new_space(description, String::new());
        };
        self.hosting.spaces.issue.asked = Some((prompt, IssueFor::New(description)));
    }

    /// `space-set-issue`: opens `space-issue-to`'s prompt holding the issue of the space in
    /// front.
    pub(super) fn ask_space_issue(&mut self) {
        let Some(at) = self.watch.spaces().current() else {
            return self.editor.message("No space in front".to_owned());
        };
        let Some(stored) = self.watch.spaces().stored(at) else {
            return;
        };
        let (id, issue) = (stored.id.clone(), stored.issue.clone());
        let Some(prompt) = self.open_host_prompt(SPACE_ISSUE_TO) else {
            return self
                .editor
                .message("Cannot ask for the issue now".to_owned());
        };
        self.editor.offer_prompt_default(prompt, issue);
        let _ = self.editor.walk_history(false);
        self.hosting.spaces.issue.asked = Some((prompt, IssueFor::Space(id)));
    }

    /// `space-issue-to`'s answer, for what its prompt was opened for.
    pub(super) fn space_issue_answered(&mut self, typed: &str) {
        const NONE_ASKED: &str = "No issue was asked: space-set-issue asks";
        let Some((prompt, asked)) = self.hosting.spaces.issue.asked.take() else {
            return self.editor.message(NONE_ASKED.to_owned());
        };
        if self.editor.prompts().iter().any(|p| p.id() == prompt) {
            return self.editor.message(NONE_ASKED.to_owned());
        }
        let issue = Issue::parse(typed);
        match asked {
            IssueFor::New(description) => self.new_space(description, issue.stored()),
            IssueFor::Space(id) => {
                let Some(at) = self.watch.spaces().find(&id) else {
                    return self.editor.message("The space is gone".to_owned());
                };
                match self.watch.spaces_mut().set_issue(at, &issue, now_ms()) {
                    Ok(label) => {
                        let said = match issue.stored() {
                            text if text.is_empty() => format!("Space {label} has no issue"),
                            text => format!("Space {label}'s issue is {}", printable(&text, 80)),
                        };
                        self.editor.message(said);
                        self.read_issue_remote(&id);
                    }
                    Err(why) => self.editor.message(why),
                }
                self.sessions_touched();
                self.request_redraw();
            }
        }
    }

    /// Reads the repository on GitHub of space `id`'s first member, for an issue `#N`: only
    /// in a trusted project of it, else the issue stays as typed.
    pub(in crate::app) fn read_issue_remote(&mut self, id: &SpaceId) {
        let Some(stored) =
            (self.watch.spaces().find(id)).and_then(|at| self.watch.spaces().stored(at))
        else {
            return;
        };
        let typed = stored.issue.clone();
        let Some(root) = (stored.members.first()).map(|member| member.root.clone()) else {
            return;
        };
        if !Issue::parse(&typed).needs_remote() {
            return;
        }
        let Some(trust) = self.trusted_project(&root) else {
            return;
        };
        let work = &mut self.hosting.spaces.issue;
        work.next += 1;
        let token = work.next;
        work.reads.insert(token, (id.clone(), typed));
        self.worktree_jobs().github_of(token, trust);
    }

    /// The repository on GitHub a space's first member's remote names, if one: its issue `#N`
    /// becomes that repository's, unless it changed meanwhile.
    pub(in crate::app) fn issue_remote_read(&mut self, token: u64, repo: Option<&str>) {
        let Some((id, typed)) = self.hosting.spaces.issue.reads.remove(&token) else {
            return;
        };
        let Some(repo) = repo else {
            return;
        };
        let Some(at) = self.watch.spaces().find(&id) else {
            return;
        };
        if self
            .watch
            .spaces()
            .stored(at)
            .is_none_or(|s| s.issue != typed)
        {
            return;
        }
        let issue = Issue::parse(&typed).resolved(Some(repo));
        if self
            .watch
            .spaces_mut()
            .set_issue(at, &issue, now_ms())
            .is_ok()
        {
            self.sessions_touched();
            self.request_redraw();
        }
    }

    /// `o` or `y` on a space's row of `*Spaces*`: its issue's address, opened in the browser
    /// area or copied.
    pub(in crate::app) fn row_issue(&mut self, id: &SpaceId, act: PullAct) {
        let Some(at) = self.watch.spaces().find(id) else {
            return;
        };
        let Some(stored) = self.watch.spaces().stored(at) else {
            return;
        };
        let (typed, root) = (
            stored.issue.clone(),
            stored.members.first().map(|m| m.root.clone()),
        );
        let label = self.space_label(at);
        if typed.is_empty() {
            return self.editor.message(format!(
                "Space {label} has no issue: space-set-issue sets one"
            ));
        }
        let gh_host = self.worktree_jobs().gh_host().map(str::to_owned);
        let Some(address) = Issue::parse(&typed).address(gh_host.as_deref()) else {
            return self.editor.message(format!(
                "No address for {}: only an issue on github.com or GH_HOST's host has one",
                printable(&typed, 80)
            ));
        };
        match act {
            PullAct::CopyLink => {
                self.editor.kill_new(&address, false);
                self.write_clipboard();
                self.editor.message(format!("Copied {address}"));
            }
            PullAct::Open => {
                let said = format!("Opening {}", printable(&typed, 80));
                self.open_from_pane(address, root.unwrap_or_default(), said);
            }
            PullAct::View | PullAct::Forget => {}
        }
    }
}
