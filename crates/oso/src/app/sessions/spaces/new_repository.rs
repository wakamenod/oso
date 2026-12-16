//! `space-new`'s repository (ADR 0136, as amended 2026-12-16): after the description and the
//! issue, a prompt reads it, with completion over the main checkouts oso knows, the selected
//! buffer's first, so that `RET` takes it. Any path may be typed, and `Another directory…`
//! opens a directory's prompt with completion. The sessions worker keeps only main checkouts
//! among the candidates before the prompt opens, and looks at the answer as `space-add-repo`'s.
//! One oso does not trust is asked about before the space is made: `y` trusts it, as
//! `trust-project`'s `y` does (ADR 0072), and `n` or `C-g` makes no space.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::path::PathBuf;
use std::sync::Arc;

use oso_core::complete::Candidate;
use oso_core::editor::TrustRefused;
use oso_core::minibuffer::PromptId;
use oso_core::project::{Found, ProjectId, RootIdentity};

use super::{Pending, printable, spelled};
use crate::app::App;
use crate::commands::agent_sessions::{
    ANOTHER_DIRECTORY, NEW_REPOSITORIES_LIST, SPACE_NEW_DIRECTORY, SPACE_NEW_REPOSITORY,
};
use crate::sessions::spaces::Member;
use crate::sessions::spaces::probe::RepoCheck;
use crate::sessions::spaces::stored::{is_plain, last_component};
use crate::sessions::worker::{Job, SpaceJob};

/// What the echo area says when the trust question closes with no `y`.
pub(super) const NOT_TRUSTED: &str = "No space made: the repository is not trusted";

/// The trust question's words for `root`, as `trust-project` asks it.
fn trust_question(root: &str) -> String {
    format!("Trust {root}? Its code may run through language servers, formatters and git hooks")
}

/// A `space-new` reading its repository, and its trust question.
#[derive(Debug, Default)]
pub(in crate::app) struct NewRepository {
    choosing: Option<Choosing>,
    trust: Option<TrustAsked>,
}

/// A `space-new`'s description and issue, waiting for its repository.
#[derive(Debug)]
struct Choosing {
    description: String,
    issue: String,
    stage: Stage,
}

/// Where a [`Choosing`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The worker is looking at the candidates.
    Listing(RepoCheck),
    /// The prompt is open, the list's or the directory's.
    Asked(PromptId),
}

/// A `space-new` whose repository oso does not trust, asked about.
#[derive(Debug)]
struct TrustAsked {
    prompt: PromptId,
    project: ProjectId,
    description: String,
    issue: String,
    member: Member,
    now: u64,
}

impl App {
    /// `space-new`, once its description and issue are read: the worker keeps the main
    /// checkouts among the repositories oso knows, the selected buffer's first, and the prompt
    /// opens over them.
    pub(super) fn new_space(&mut self, description: String, issue: String) {
        if self.watch.spaces().full() {
            return self.editor.message("No more spaces can be kept".to_owned());
        }
        let mut seen = std::collections::HashSet::new();
        let roots: Vec<PathBuf> = (self.selected_repository().into_iter())
            .chain(self.known_roots())
            .filter(|root| seen.insert(spelled(root)))
            .collect();
        let check = self.hosting.spaces.check();
        let Some(worker) = &self.sessions else {
            return self
                .editor
                .message("Spaces need the sessions worker, which did not start".to_owned());
        };
        worker.send(Job::Space(SpaceJob::MainCheckouts { check, roots }));
        self.hosting.spaces.new_repository = NewRepository {
            choosing: Some(Choosing {
                description,
                issue,
                stage: Stage::Listing(check),
            }),
            trust: None,
        };
    }

    /// The worker kept `roots` for the look `check`: the repository prompt opens over them.
    pub(in crate::app) fn main_checkouts_listed(&mut self, check: RepoCheck, roots: Vec<PathBuf>) {
        let new = &mut self.hosting.spaces.new_repository;
        if new.choosing.as_ref().map(|c| c.stage) != Some(Stage::Listing(check)) {
            return;
        }
        let candidates: Arc<[Candidate]> = (roots.iter())
            .filter_map(|root| {
                let text = root.to_str().filter(|text| text.chars().all(is_plain))?;
                Some(Candidate::new(text, "", last_component(root)))
            })
            .chain([Candidate::new(ANOTHER_DIRECTORY, "", "")])
            .collect();
        self.editor.set_listed(NEW_REPOSITORIES_LIST, candidates);
        self.ask_new_repository(SPACE_NEW_REPOSITORY);
    }

    /// Opens the prompt of `command` for the waiting `space-new`'s repository.
    fn ask_new_repository(&mut self, command: &str) {
        let Some(prompt) = self.open_host_prompt(command) else {
            self.hosting.spaces.new_repository.choosing = None;
            return self
                .editor
                .message("Cannot ask for the repository now".to_owned());
        };
        if let Some(choosing) = &mut self.hosting.spaces.new_repository.choosing {
            choosing.stage = Stage::Asked(prompt);
        }
        self.request_redraw();
    }

    /// `text`, the answer of `space-new`'s repository prompt if one was open and is now
    /// closed: `Another directory…` opens the directory's prompt, and a path is looked at for
    /// the new space. Whether it was that prompt's answer.
    pub(super) fn new_repository_answered(&mut self, text: &str) -> bool {
        let new = &mut self.hosting.spaces.new_repository;
        let Some(Stage::Asked(prompt)) = new.choosing.as_ref().map(|c| c.stage) else {
            return false;
        };
        if self.editor.prompts().iter().any(|p| p.id() == prompt) {
            return false;
        }
        if text == ANOTHER_DIRECTORY {
            self.ask_new_repository(SPACE_NEW_DIRECTORY);
            return true;
        }
        let Some(choosing) = self.hosting.spaces.new_repository.choosing.take() else {
            return true;
        };
        let path = self.typed_path(text);
        if !path.is_absolute() {
            self.editor
                .message("A repository's path must be absolute".to_owned());
            return true;
        }
        let token = self.hosting.spaces.check();
        let Choosing {
            description, issue, ..
        } = choosing;
        (self.hosting.spaces.pending).insert(token, Pending::New { description, issue });
        self.check_repository(token, path, None);
        true
    }

    /// `text` as a path, `~/` read as the home directory.
    fn typed_path(&self, text: &str) -> PathBuf {
        let home = self.editor.home();
        match (text.strip_prefix("~/"), home) {
            (Some(rest), Some(home)) => home.join(rest),
            _ if text == "~" => home.map_or_else(|| PathBuf::from(text), PathBuf::from),
            _ => PathBuf::from(text),
        }
    }

    /// The worker found `member` for a `space-new`: one oso trusts makes the space, or is asked
    /// about first if it does not.
    pub(super) fn new_space_repository_checked(
        &mut self,
        description: String,
        issue: String,
        member: Member,
        now: u64,
    ) {
        if self.trusts(&member) {
            return self.make_new_space_checked(description, issue, member, now);
        }
        let found = Found {
            root: RootIdentity {
                path: member.root.clone(),
                identity: member.identity,
            },
            worktree_of: None,
            checked_main: None,
        };
        let project = self.editor.add_project(found);
        let root = crate::commands::shown_place(&member.root, self.editor.home(), 60);
        match self.editor.trust_project(project, false) {
            Err(TrustRefused::Unconfirmed) => {}
            Err(TrustRefused::Already) => {
                return self.make_new_space_checked(description, issue, member, now);
            }
            Err(TrustRefused::Unread) => {
                return self.editor.message(
                    "No space made: trusted-projects is not read, so trust cannot change now"
                        .to_owned(),
                );
            }
            Err(TrustRefused::NotRecordable(why)) => {
                return self.editor.message(format!(
                    "No space made: this repository cannot be trusted: {why}"
                ));
            }
            Ok(()) | Err(_) => return self.editor.message(NOT_TRUSTED.to_owned()),
        }
        let question = trust_question(&printable(&root));
        let asked = (self.editor).ask_with(question, "space-confirm", ["trust", "make no space"]);
        match asked {
            Ok(prompt) => {
                self.hosting.spaces.new_repository.trust = Some(TrustAsked {
                    prompt,
                    project,
                    description,
                    issue,
                    member,
                    now,
                });
            }
            Err(e) => self.editor.message(e.to_string()),
        }
        self.request_redraw();
    }

    /// `y` to the trust question: the repository is trusted and the space made, its duplicate
    /// asked about first. Whether one was asked.
    pub(super) fn new_trust_confirmed(&mut self) -> bool {
        let Some(asked) = self.hosting.spaces.new_repository.trust.take() else {
            return false;
        };
        let TrustAsked {
            project,
            description,
            issue,
            member,
            now,
            ..
        } = asked;
        match self.editor.trust_project(project, true) {
            Ok(()) | Err(TrustRefused::Already) => {
                self.make_new_space_checked(description, issue, member, now);
            }
            Err(_) => self.editor.message(NOT_TRUSTED.to_owned()),
        }
        true
    }

    /// After the space requests of an event: a repository prompt or a trust question that
    /// closed with no answer forgets its `space-new`, and a trust question says no space was
    /// made.
    pub(super) fn forget_unanswered_repository(&mut self) {
        let open =
            |app: &Self, prompt: PromptId| app.editor.prompts().iter().any(|p| p.id() == prompt);
        let new = &self.hosting.spaces.new_repository;
        if let Some(Stage::Asked(prompt)) = new.choosing.as_ref().map(|c| c.stage)
            && !open(self, prompt)
        {
            self.hosting.spaces.new_repository.choosing = None;
        }
        if let Some(asked) = &self.hosting.spaces.new_repository.trust
            && !open(self, asked.prompt)
        {
            self.hosting.spaces.new_repository.trust = None;
            self.editor.message(NOT_TRUSTED.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::trust_question;

    #[test]
    fn the_trust_question_is_trust_projects() {
        assert_eq!(
            trust_question("~/src/web"),
            "Trust ~/src/web? Its code may run through language servers, formatters and git hooks"
        );
    }
}
