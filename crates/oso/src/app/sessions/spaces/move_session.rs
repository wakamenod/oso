//! `M` and sessions in no space (ADR 0275, "`M` and sessions in no space, as amended"): on a
//! session's row of `*Spaces*` it moves that session into an open space, into a new one for its
//! folder, or out to no space; and a worktree's move (`move_worktree`) may go to no space, its
//! sessions with it. One prompt reads where to, `no space` among the choices. No agent is told.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk: only
//! the records change.
//!
//! - Into a space: it must have the session's repository or folder, else it could not show the
//!   session; one it lacks is asked about once. A linked worktree is then held by that space.
//! - Out: refused for a session in a space's own directory, as nothing else may run there, and
//!   for a running one that was given something of its space.

use std::path::{Path, PathBuf};

use oso_core::complete::Candidate;

use super::move_worktree::{Asked, Moving};
use crate::app::App;
use crate::commands::agent_sessions::{MOVES_LIST, SESSION_MOVE_TO};
use crate::git::printable;
use crate::sessions::list::NO_SPACE;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::belongs::Belongs;
use crate::sessions::spaces::edit::NotAdded;
use crate::sessions::spaces::move_in::MoveIn;
use crate::sessions::spaces::stored::{MAX_MEMBERS, MAX_WORKTREES, Member, last_component, now_ms};
use crate::sessions::worker::SessionKey;

/// The choice of a new space of the session's own folder, by the usual rule.
const NEW_SPACE: &str = "new space";

/// Where a session is and what git says of it.
struct Place {
    path: PathBuf,
    /// The repository it is a linked worktree of.
    repo: Option<PathBuf>,
}

impl App {
    /// `M` on session `key`'s own row: the prompt of where to move it.
    pub(super) fn session_move_asked(&mut self, key: SessionKey) {
        let Some(session) = self.hosting.table().get(key) else {
            return;
        };
        let none = session.space.is_none();
        if !none && let Some(why) = self.leaving_refusal(key) {
            return self.editor.message(why);
        }
        let Some(place) = self.place_of_session(key) else {
            return;
        };
        let rule = self
            .watch
            .spaces()
            .would_join(&place.path, place.repo.as_deref());
        let offered = match rule {
            _ if !none => NO_SPACE.to_owned(),
            Some(at) => self.space_label(at),
            None => NEW_SPACE.to_owned(),
        };
        let mut more = Vec::new();
        if !none {
            more.push(Candidate::new(NO_SPACE, "", "the windows of spaces off"));
        } else if rule.is_none() {
            more.push(Candidate::new(NEW_SPACE, "", "of its folder"));
        }
        self.offer_moves(more);
        let Some(prompt) = self.open_host_prompt(SESSION_MOVE_TO) else {
            return (self.editor).message("Cannot ask for the space now".to_owned());
        };
        self.editor.fill_prompt(prompt, offered);
        self.hosting.spaces.moves.asked = Some((prompt, Asked::Session(key)));
    }

    /// The choices of a move's prompt: `more`, then the open spaces.
    pub(super) fn offer_moves(&mut self, more: Vec<Candidate>) {
        let all = self.watch.spaces().candidates_after(more);
        self.editor.set_listed(MOVES_LIST, all);
    }

    /// `session-move-to`'s answer `name` for session `key`.
    pub(super) fn session_move_answered(&mut self, key: SessionKey, name: &str) {
        let Some(session) = self.hosting.table().get(key) else {
            return self.editor.message("The session is gone".to_owned());
        };
        let none = session.space.is_none();
        if !none && let Some(why) = self.leaving_refusal(key) {
            return self.editor.message(why);
        }
        if name == NO_SPACE {
            if none {
                return self.editor.message("It is in no space already".to_owned());
            }
            self.session_goes(key, Belongs::NoSpace);
            return self.said_moved(key, "to no space");
        }
        let Some(place) = self.place_of_session(key) else {
            return;
        };
        let to = self.watch.spaces().open_named(name).ok();
        let Some(to) = to else {
            let joins = self
                .watch
                .spaces()
                .would_join(&place.path, place.repo.as_deref());
            if name == NEW_SPACE && none && joins.is_none() {
                // Placed by the usual rule at once, which makes the space.
                self.session_goes(key, Belongs::NotPlaced);
                return self.said_moved(key, "to a new space");
            }
            let name = printable(name, 80);
            return self.editor.message(format!("No open space {name}"));
        };
        self.session_into(key, &place, to);
    }

    /// Moves session `key`, at `place`, into open space `to`, or asks to add what it lacks.
    fn session_into(&mut self, key: SessionKey, place: &Place, to: usize) {
        let Some(target) = self.watch.spaces().stored(to).map(|s| s.id.clone()) else {
            return;
        };
        if let Some(why) = self.entering_refusal(key, place, to) {
            return self.editor.message(why);
        }
        let repo = place.repo.as_deref();
        match self.watch.spaces().move_in(to, &place.path, repo) {
            MoveIn::Ready => self.session_enters(key, place, &target),
            // Refused above.
            MoveIn::HeldBy(_) => {}
            MoveIn::Needs(root) => {
                let question = format!(
                    "Space {} doesn't have {}: add it and move session {}?",
                    self.space_label(to),
                    printable(&last_component(&root), 80),
                    self.session_called(key),
                );
                match self.ask_confirm(question) {
                    Ok(prompt) => {
                        let asked = Asked::Session(key);
                        self.hosting.spaces.moves.adding = Some((prompt, asked, target));
                    }
                    Err(e) => self.editor.error(e.to_string()),
                }
            }
        }
    }

    /// `y` to the question of giving `target` the repository or folder of session `key`: all of
    /// it checked again.
    pub(super) fn session_move_confirmed(&mut self, key: SessionKey, target: &SpaceId) {
        let (Some(place), Some(to)) =
            (self.place_of_session(key), self.watch.spaces().find(target))
        else {
            return self
                .editor
                .message("The session or the space is gone".to_owned());
        };
        let leaving = (self.hosting.table().get(key))
            .filter(|session| !session.space.is_none())
            .and_then(|_| self.leaving_refusal(key));
        if let Some(why) = leaving.or_else(|| self.entering_refusal(key, &place, to)) {
            return self.editor.message(why);
        }
        let repo = place.repo.as_deref();
        if let MoveIn::Needs(root) = self.watch.spaces().move_in(to, &place.path, repo) {
            let member = self.known_member(&root);
            match (self.watch.spaces_mut()).add_member(to, member, now_ms()) {
                Ok(()) | Err(NotAdded::Already) => {}
                Err(NotAdded::Full) => return self.editor.message(too_many()),
            }
        }
        self.session_enters(key, &place, target);
    }

    /// Session `key`, at `place`, is in space `target` from now on, and so is its worktree.
    fn session_enters(&mut self, key: SessionKey, place: &Place, target: &SpaceId) {
        let Some(to) = self.watch.spaces().find(target) else {
            return;
        };
        if place.repo.is_some() {
            (self.watch.spaces_mut()).hold_worktree(to, &place.path, now_ms());
        }
        self.session_goes(key, Belongs::In(target.clone()));
        let to = format!("to space {}", self.space_label(to));
        self.said_moved(key, &to);
    }

    /// Session `key` belongs where `to` says, with no link to an orchestrator of the space it
    /// leaves, whose turns would go on waking that one.
    pub(super) fn session_goes(&mut self, key: SessionKey, to: Belongs) {
        let from = (self.hosting.table().get(key)).and_then(|s| self.space_of_session(s));
        let old: Vec<_> = (from
            .and_then(|at| self.watch.spaces().stored(at))
            .into_iter())
        .flat_map(|s| s.orchestrator.iter().chain(&s.earlier).cloned())
        .collect();
        if let Some(session) = self.hosting.table.get_mut(key) {
            session.space = to;
            if (session.parent.as_ref()).is_some_and(|parent| old.contains(parent)) {
                session.parent = None;
            }
            self.hosting.unsaved = true;
        }
        self.sessions_touched();
        self.request_redraw();
    }

    fn said_moved(&mut self, key: SessionKey, to: &str) {
        let said = format!("Session {} moved {to}", self.session_called(key));
        self.editor.message(said);
    }

    /// Why session `key` may not leave its space now.
    fn leaving_refusal(&self, key: SessionKey) -> Option<String> {
        let session = self.hosting.table().get(key)?;
        let name = self.session_called(key);
        if self.watch.spaces().orchestrated_by(&session.id).is_some() {
            return Some(format!(
                "Session {name} is its space's orchestrator: it stays"
            ));
        }
        if self.space_at_directory(&session.directory).is_some() {
            return Some(format!(
                "Session {name} runs in a space's own directory: it stays"
            ));
        }
        let at = self.space_of_session(session)?;
        let space = self.watch.spaces().stored(at)?;
        if self.finish_open(&space.id) {
            let label = self.space_label(at);
            return Some(format!("Space {label}'s finish is open: q it first"));
        }
        let given = !session.reads.is_empty()
            || (session.parent.as_ref()).is_some_and(|parent| {
                space.orchestrator.as_ref() == Some(parent) || space.earlier.contains(parent)
            });
        (session.runs() && given)
            .then(|| format!("Session {name} runs with what its space gave it: stop it first"))
    }

    /// Why session `key`, at `place`, may not go into space `to`.
    fn entering_refusal(&self, key: SessionKey, place: &Place, to: usize) -> Option<String> {
        let space = self.watch.spaces().stored(to)?;
        let label = self.space_label(to);
        let session = self.hosting.table().get(key)?;
        if self.space_of_session(session) == Some(to) {
            let name = self.session_called(key);
            return Some(format!("Session {name} is in space {label} already"));
        }
        if self.finish_open(&space.id) {
            return Some(format!("Space {label}'s finish is open: q it first"));
        }
        let repo = place.repo.as_deref();
        match self.watch.spaces().move_in(to, &place.path, repo) {
            MoveIn::HeldBy(at) => {
                let holder = self.space_label(at);
                return Some(format!(
                    "Its worktree is in space {holder}: M on the worktree's row moves both"
                ));
            }
            MoveIn::Needs(_) if space.members.len() >= MAX_MEMBERS => return Some(too_many()),
            MoveIn::Needs(root) if !self.trusts(&self.known_member(&root)) => {
                let root = printable(&last_component(&root), 80);
                return Some(format!("{root} is not trusted: trust it first"));
            }
            MoveIn::Needs(_) | MoveIn::Ready => {}
        }
        let holds = space.holds_worktree(&place.path);
        (repo.is_some() && !holds && space.worktrees.len() >= MAX_WORKTREES)
            .then(|| format!("Space {label} holds {MAX_WORKTREES} worktrees, the most it may"))
    }

    /// The repository at `root` as a space has it, with its identity, else as a path alone.
    fn known_member(&self, root: &Path) -> Member {
        let mut spaces = self.watch.spaces().iter();
        spaces
            .find_map(|space| space.stored.member(root).cloned())
            .unwrap_or_else(|| Member::at(root))
    }

    /// Where session `key` runs, as the spaces' rule reads it.
    fn place_of_session(&self, key: SessionKey) -> Option<Place> {
        let session = self.hosting.table().get(key)?;
        let path = crate::app::sessions::watch::place(session).to_path_buf();
        let repo = self.listed_repository_of(&path);
        Some(Place { path, repo })
    }

    fn session_called(&self, key: SessionKey) -> String {
        let session = self.hosting.table().get(key);
        session.map_or_else(String::new, |session| printable(&session.name, 60))
    }

    /// Moves the worktree of `moving`, checked, out of its space, its sessions with it: no space
    /// holds it. Its pull requests stay with the space whose work they were.
    pub(super) fn worktree_leaves(&mut self, moving: &Moving) {
        let name = printable(&last_component(moving.worktree()), 80);
        let keys: Vec<SessionKey> = (self.hosted_in(moving.worktree()).into_iter())
            .map(|(key, _)| key)
            .collect();
        if keys.is_empty() {
            return self.editor.message(format!(
                "Worktree {name} has no session: only sessions can be in no space"
            ));
        }
        for &key in &keys {
            self.session_goes(key, Belongs::NoSpace);
        }
        (self.watch.spaces_mut()).forget_worktree(moving.worktree(), now_ms());
        let with = match keys.len() {
            1 => "1 session".to_owned(),
            n => format!("{n} sessions"),
        };
        (self.editor).message(format!("Worktree {name} moved to no space, with {with}"));
    }
}

fn too_many() -> String {
    format!("The space holds {MAX_MEMBERS} repositories, the most it may")
}
