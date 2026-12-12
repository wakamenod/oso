//! A `space-new` that duplicates another space (ADR 0275, section 8, step 7b): one with the
//! same issue, open or closed, or an open one whose slug differs only by a `-N`. The person is
//! asked once the repository is known, with the slug oso would make: `y` makes another, `n`
//! enters the one there, reopening it if it is closed (Q7-4), and `C-g` does nothing (the
//! author's (1a)).
//!
//! Must not depend on: key presses or how a frame is drawn.

use oso_core::editor::SpaceRequest;
use oso_core::minibuffer::PromptId;

use crate::app::App;
use crate::sessions::spaces::duplicates::{self, Duplicate};
use crate::sessions::spaces::issue::{self, Issue};
use crate::sessions::spaces::stored::{fallback_names, slug};
use crate::sessions::spaces::{Member, SpaceId};

/// The command `n` runs: enters the space the question named.
pub(in crate::app) const ENTER: &str = "space-enter-duplicate";

/// A `space-new` waiting on the duplicate question.
#[derive(Debug)]
pub(in crate::app) struct Asked {
    prompt: PromptId,
    description: String,
    issue: String,
    member: Member,
    now: u64,
    twin: SpaceId,
}

impl App {
    /// `space-new`'s space for `description` and `issue` over `member`, made at once unless it
    /// duplicates another, which the person is asked about first.
    pub(super) fn make_new_space_checked(
        &mut self,
        description: String,
        issue: String,
        member: Member,
        now: u64,
    ) {
        let Some(twin) = self.duplicate_for(&description, &issue, &member) else {
            return self.make_new_space(&description, &issue, member, now);
        };
        self.hosting.spaces.duplicate = None;
        let question = duplicates::question(&twin);
        self.drop_space_offers();
        match (self.editor).ask_with_no(question, "space-confirm", ENTER) {
            Ok(prompt) => {
                self.hosting.spaces.duplicate = Some(Asked {
                    prompt,
                    description,
                    issue,
                    member,
                    now,
                    twin: twin.id,
                });
            }
            Err(e) => self.editor.message(e.to_string()),
        }
    }

    /// The space a new one for `description` and `issue` over `member` would duplicate, by
    /// the slug oso's fallback names give it.
    fn duplicate_for(&self, description: &str, issue: &str, member: &Member) -> Option<Duplicate> {
        let (base, _) = fallback_names(description, &member.name());
        let base = issue::slug_with(&slug(&base), Issue::parse(issue).number());
        self.watch.spaces().duplicate_of(issue, &base, None)
    }

    /// `y` to the duplicate question: the space is made. Whether one was asked.
    pub(super) fn duplicate_confirmed(&mut self) -> bool {
        let Some(asked) = self.hosting.spaces.duplicate.take() else {
            return false;
        };
        let Asked {
            description,
            issue,
            member,
            now,
            ..
        } = asked;
        self.make_new_space(&description, &issue, member, now);
        true
    }

    /// `n` to the duplicate question: the space it named is entered, reopened first if it is
    /// closed (Q7-4).
    pub(super) fn enter_duplicate(&mut self) {
        let Some(asked) = self.hosting.spaces.duplicate.take() else {
            return self
                .editor
                .message("No duplicate was asked about".to_owned());
        };
        let Some(at) = self.watch.spaces().find(&asked.twin) else {
            return self.editor.message("The space is gone".to_owned());
        };
        let Some(space) = self.watch.spaces().get(at) else {
            return;
        };
        if space.is_open() {
            return self.jump_to_space(at);
        }
        let name = space.name().to_owned();
        self.space_request(SpaceRequest::Reopen(name));
    }

    /// After the space requests of an event: a duplicate question that closed with no answer,
    /// by `C-g`, is forgotten, and the space with it.
    pub(super) fn forget_unanswered_duplicate(&mut self) {
        if let Some(asked) = &self.hosting.spaces.duplicate
            && !self.editor.prompts().iter().any(|p| p.id() == asked.prompt)
        {
            self.hosting.spaces.duplicate = None;
        }
    }
}
