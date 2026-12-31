//! `M` on a linked worktree's row of `*Spaces*` (ADR 0275, step 9): the space to move it to,
//! read with completion, the one its branch names first; then, in one step, the worktree held
//! in that space and in no other, its hosted sessions' records, archived ones too, in that
//! space, and the pull requests found in it given to that space. A space that lacks the
//! worktree's repository is asked about once, then given it. No agent is told.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk: a
//! linked worktree lives in its repository, and only the records change.
//!
//! - Refused while a hosted session in the worktree runs: it was given the old space's
//!   directories and orchestrator. Stopped, moved and resumed, it reads the new space's.
//! - A moved session's link to the old space's orchestrator, or an earlier one, is dropped, so
//!   that the old orchestrator no longer reaches it as its child.

use std::path::{Path, PathBuf};

use oso_core::complete::Candidate;
use oso_core::minibuffer::PromptId;

use crate::app::App;
use crate::commands::agent_sessions::WORKTREE_MOVE_TO;
use crate::git::printable;
use crate::sessions::list::{Key, Line, NO_SPACE};
use crate::sessions::recap::clean;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::belongs::Belongs;
use crate::sessions::spaces::edit::NotAdded;
use crate::sessions::spaces::stored::{MAX_MEMBERS, MAX_WORKTREES, last_component, now_ms};
use crate::sessions::worker::SessionKey;

/// What `M` says off a linked worktree's row.
const NOT_HERE: &str = "M moves a worktree or a session: on a linked worktree's or a session's row";

/// A worktree `M` asked about: where it is, its repository's root, and its space.
#[derive(Clone, Debug)]
pub(in crate::app) struct Moving {
    worktree: PathBuf,
    root: PathBuf,
    from: SpaceId,
}

impl Moving {
    pub(super) fn worktree(&self) -> &Path {
        &self.worktree
    }
}

/// What `M` asked about.
#[derive(Clone, Debug)]
pub(in crate::app) enum Asked {
    Worktree(Moving),
    /// A session on its own row (`move_session`).
    Session(SessionKey),
}

/// The prompt and the question of a move.
#[derive(Debug, Default)]
pub(in crate::app) struct WorktreeMoves {
    /// The prompt of where to, and what it asks about.
    pub(super) asked: Option<(PromptId, Asked)>,
    /// The question of giving the target the repository it lacks, and the move it is of.
    pub(super) adding: Option<(PromptId, Asked, SpaceId)>,
}

impl App {
    /// `M` on row `row`: the prompt of the space to move its worktree, or its session, to.
    pub(in crate::app) fn worktree_move_on_row(&mut self, row: &Line) {
        if let Line::Session(Key::Hosted(key)) = row {
            return self.session_move_asked(*key);
        }
        let Line::Worktree(id, path) = row else {
            return self.editor.message(NOT_HERE.to_owned());
        };
        let tree = self.watch.tree();
        let Some((root, worktree)) = tree.worktree_of(id, path) else {
            return;
        };
        if worktree.primary {
            return self.editor.message(NOT_HERE.to_owned());
        }
        let offered = (tree.branch_space(id, worktree)).map(|space| clean(&space.name));
        let moving = Moving {
            worktree: path.clone(),
            root: root.to_owned(),
            from: id.clone(),
        };
        if let Some(why) = self.move_refusal(&moving) {
            return self.editor.message(why);
        }
        self.offer_moves(vec![Candidate::new(NO_SPACE, "", "with its sessions")]);
        let Some(prompt) = self.open_host_prompt(WORKTREE_MOVE_TO) else {
            return (self.editor).message("Cannot ask for the space now".to_owned());
        };
        if let Some(name) = offered {
            self.editor.fill_prompt(prompt, name);
        }
        self.hosting.spaces.moves.asked = Some((prompt, Asked::Worktree(moving)));
    }

    /// The answer of where to: the open space called `name`, or no space. A space that lacks the
    /// repository is asked about first.
    pub(super) fn worktree_move_answered(&mut self, name: &str) {
        const NONE_ASKED: &str = "Nothing was asked about: M on a row asks";
        let Some((prompt, asked)) = self.hosting.spaces.moves.asked.take() else {
            return self.editor.message(NONE_ASKED.to_owned());
        };
        if self.editor.prompts().iter().any(|p| p.id() == prompt) {
            return self.editor.message(NONE_ASKED.to_owned());
        }
        let moving = match asked {
            Asked::Worktree(moving) => moving,
            Asked::Session(key) => return self.session_move_answered(key, name.trim()),
        };
        if name.trim() == NO_SPACE {
            return match self.move_refusal(&moving) {
                Some(why) => self.editor.message(why),
                None => self.worktree_leaves(&moving),
            };
        }
        let Ok(to) = self.watch.spaces().open_named(name.trim()) else {
            let name = printable(name.trim(), 80);
            return self.editor.message(format!("No open space {name}"));
        };
        let Some(target) = self.watch.spaces().stored(to).map(|s| s.id.clone()) else {
            return;
        };
        if let Some(why) = self
            .move_refusal(&moving)
            .or_else(|| self.target_refusal(&moving, to))
        {
            return self.editor.message(why);
        }
        if self
            .watch
            .spaces()
            .stored(to)
            .is_some_and(|s| s.has_member(&moving.root))
        {
            return self.move_worktree(&moving, &target);
        }
        let question = format!(
            "Space {} doesn't have repo {}: add it and move worktree {}?",
            self.space_label(to),
            printable(&last_component(&moving.root), 80),
            printable(&last_component(&moving.worktree), 80),
        );
        match self.ask_confirm(question) {
            Ok(prompt) => {
                self.hosting.spaces.moves.adding = Some((prompt, Asked::Worktree(moving), target))
            }
            Err(e) => self.editor.error(e.to_string()),
        }
    }

    /// `y` to the question of giving the target the repository: the move, checked again.
    /// Whether it was asked.
    pub(super) fn move_confirmed(&mut self) -> bool {
        let Some((_, asked, target)) = self.hosting.spaces.moves.adding.take() else {
            return false;
        };
        let moving = match asked {
            Asked::Worktree(moving) => moving,
            Asked::Session(key) => {
                self.session_move_confirmed(key, &target);
                return true;
            }
        };
        let refused = match self.watch.spaces().find(&target) {
            Some(to) => self
                .move_refusal(&moving)
                .or_else(|| self.target_refusal(&moving, to)),
            None => Some("The space is gone".to_owned()),
        };
        if let Some(why) = refused {
            self.editor.message(why);
        } else {
            self.move_worktree(&moving, &target);
        }
        true
    }

    /// Forgets the question of giving a repository, before another `space-confirm` one.
    pub(super) fn forget_move_asked(&mut self) {
        self.hosting.spaces.moves.adding = None;
    }

    /// After the space requests of an event: a prompt that closed unanswered is forgotten.
    pub(super) fn forget_unanswered_move(&mut self) {
        let open = |prompt: PromptId| self.editor.prompts().iter().any(|p| p.id() == prompt);
        let moves = &self.hosting.spaces.moves;
        let asked = moves
            .asked
            .as_ref()
            .is_some_and(|(prompt, _)| !open(*prompt));
        let adding = moves
            .adding
            .as_ref()
            .is_some_and(|(prompt, ..)| !open(*prompt));
        if asked {
            self.hosting.spaces.moves.asked = None;
        }
        if adding {
            self.hosting.spaces.moves.adding = None;
        }
    }

    /// Why the worktree of `moving` may not move now: its space is gone or closed, no longer
    /// holds it, is being finished, or a hosted session in it runs.
    fn move_refusal(&self, moving: &Moving) -> Option<String> {
        let spaces = self.watch.spaces();
        let Some(from) = spaces.find(&moving.from).filter(|&at| {
            (spaces.get(at))
                .is_some_and(|s| s.is_open() && s.stored.holds_worktree(&moving.worktree))
        }) else {
            return Some("The worktree is no longer in that space".to_owned());
        };
        let name = printable(&last_component(&moving.worktree), 80);
        if self.finish_open(&moving.from) {
            let label = self.space_label(from);
            return Some(format!("Space {label}'s finish is open: q it first"));
        }
        if self
            .hosted_in(&moving.worktree)
            .iter()
            .any(|&(_, runs)| runs)
        {
            return Some(format!(
                "Worktree {name} has a session running: stop it first"
            ));
        }
        None
    }

    /// Why the worktree of `moving` may not move into open space `to`.
    fn target_refusal(&self, moving: &Moving, to: usize) -> Option<String> {
        let stored = self.watch.spaces().stored(to)?;
        let name = printable(&last_component(&moving.worktree), 80);
        let label = self.space_label(to);
        if stored.id == moving.from {
            return Some(format!("Worktree {name} is in space {label} already"));
        }
        if stored.worktrees.len() >= MAX_WORKTREES {
            return Some(format!(
                "Space {label} holds {MAX_WORKTREES} worktrees, the most it may"
            ));
        }
        if stored.has_member(&moving.root) {
            return None;
        }
        if stored.members.len() >= MAX_MEMBERS {
            return Some(format!(
                "Space {label} holds {MAX_MEMBERS} repositories, the most it may"
            ));
        }
        let member = self.watch.spaces().find(&moving.from).and_then(|at| {
            self.watch
                .spaces()
                .stored(at)?
                .member(&moving.root)
                .cloned()
        });
        if member.is_none_or(|member| self.member_trust(&member).is_none()) {
            let repo = printable(&last_component(&moving.root), 80);
            return Some(format!("Repository {repo} is not trusted: trust it first"));
        }
        None
    }

    /// The hosted sessions whose directory is in `worktree`, with whether each runs.
    pub(super) fn hosted_in(&self, worktree: &Path) -> Vec<(SessionKey, bool)> {
        (self.hosting.table().iter())
            .filter(|session| session.directory.starts_with(worktree))
            .map(|session| (session.key, session.runs()))
            .collect()
    }

    /// Whether a finish of space `space` is open, shown or carried out.
    pub(super) fn finish_open(&self, space: &SpaceId) -> bool {
        (self.hosting.spaces.finish.as_ref()).is_some_and(|f| f.space() == space)
    }

    /// Moves the worktree of `moving` into space `target`, checked: its repository first if
    /// the space lacks it, then the worktree, its sessions and its pull requests.
    fn move_worktree(&mut self, moving: &Moving, target: &SpaceId) {
        let now = now_ms();
        let spaces = self.watch.spaces();
        let (Some(from), Some(to)) = (spaces.find(&moving.from), spaces.find(target)) else {
            return;
        };
        let member = (spaces.stored(from)).and_then(|s| s.member(&moving.root).cloned());
        let old: Vec<_> = (spaces.stored(from).into_iter())
            .flat_map(|s| s.orchestrator.iter().chain(&s.earlier).cloned())
            .collect();
        if let Some(member) = member {
            match self.watch.spaces_mut().add_member(to, member, now) {
                Ok(()) | Err(NotAdded::Already) => {}
                Err(NotAdded::Full) => {
                    return self.editor.message(format!(
                        "The space holds {MAX_MEMBERS} repositories, the most it may"
                    ));
                }
            }
        }
        self.watch
            .spaces_mut()
            .hold_worktree(to, &moving.worktree, now);
        let keys: Vec<SessionKey> = (self.hosted_in(&moving.worktree).into_iter())
            .map(|(key, _)| key)
            .collect();
        for &key in &keys {
            if let Some(session) = self.hosting.table.get_mut(key) {
                session.space = Belongs::In(target.clone());
                if session
                    .parent
                    .as_ref()
                    .is_some_and(|parent| old.contains(parent))
                {
                    session.parent = None;
                }
            }
        }
        self.hosting.unsaved |= !keys.is_empty();
        let pulls = self
            .watch
            .pulls_mut()
            .move_worktree(&moving.worktree, target);
        let name = printable(&last_component(&moving.worktree), 80);
        let mut said = format!("Worktree {name} moved to space {}", self.space_label(to));
        let counted = [(keys.len(), "session"), (pulls, "pull request")];
        let with: Vec<String> = (counted.iter())
            .filter(|(n, _)| *n > 0)
            .map(|(n, what)| {
                if *n == 1 {
                    format!("1 {what}")
                } else {
                    format!("{n} {what}s")
                }
            })
            .collect();
        if !with.is_empty() {
            said.push_str(", with ");
            said.push_str(&with.join(" and "));
        }
        self.editor.message(said);
        self.sessions_touched();
        self.request_redraw();
    }
}
