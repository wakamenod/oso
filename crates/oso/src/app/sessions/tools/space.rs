//! The session tools in an issue space (ADR 0136, step 4): a space's orchestrator acts only on
//! its space's sessions and on its repositories, named by `repo`, each by its trust as oso has
//! it now, by path and identity; any other caller keeps its repository's scope. A worktree's
//! removal, and a listing naming a path, reach any repository oso trusts, from any caller
//! (ADR 0222).
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk.
//!
//! - The orchestrator is the session its space records, while it runs in the directory oso
//!   made for the space under `[spaces] root`, whatever the space is called since
//!   (`Stored::orchestrated_from`): the record is one agents can write, so it makes no session
//!   elsewhere one. A closed space's orchestrator, an earlier one, and one elsewhere still see
//!   only the space's sessions, start nothing, and reach no repository of the space by name;
//!   by a worktree's path, as any caller does (ADR 0222).

use std::path::{Path, PathBuf};

use super::super::super::App;
use super::Caller;
use crate::git::TrustedRoot;
use crate::sessions::hosted::Hosted;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::stored::same;
use crate::sessions::tools::repo::{self, Named};
use crate::sessions::worktree::jobs::Trust;

/// Why an earlier orchestrator is a former one.
const REPLACED: &str = "the person replaced it with a new orchestrator";
/// Why a session in a space's directory that its record does not name is a former orchestrator.
const NOT_RECORDED: &str = "its space's record names another session, or none, its orchestrator; only the person changes that";

/// A caller's space, and its part there.
#[derive(Clone, Debug)]
pub(in crate::app) struct InSpace {
    pub(super) id: SpaceId,
    pub(super) role: Role,
    /// Why a [`Role::Former`] is one, for the agent (ADR 0223).
    pub(super) former: Option<&'static str>,
}

/// What a caller reaches of a session, as a rename and an archive judge it (ADR 0155,
/// ADR 0179). Whether it is an orchestrator is the record's word or its directory's, failing
/// closed: also one of a closed space, or one whose directory no longer passes the checks that
/// give it its part.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reach {
    /// The record names it a space's current orchestrator.
    pub(super) recorded: bool,
    /// Its own part in its space, if it is in one.
    pub(super) role: Option<Role>,
    /// The caller is the current orchestrator of the space the session is in.
    pub(super) of_callers_space: bool,
    /// The caller started it, as the record's parent says.
    pub(super) callers_child: bool,
}

/// A session's part in its space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Role {
    /// The space's orchestrator, in the space's directory, the space open.
    Orchestrator,
    /// An orchestrator no more, or not here: one of a closed space, an earlier one, or one not
    /// in the space's directory. It sees the space's sessions only, and reaches no repository.
    Former,
    /// Any other session of the space, which keeps its repository's scope (Q6).
    Worker,
}

impl Role {
    /// What `space_status` calls it (ADR 0223).
    pub(super) const fn word(self) -> &'static str {
        match self {
            Self::Orchestrator => "orchestrator",
            Self::Former => "former orchestrator",
            Self::Worker => "worker",
        }
    }
}

impl App {
    /// The caller hosted session `session` is, with its space and its part there.
    pub(super) fn caller_of(&self, session: &Hosted) -> Caller {
        let mut caller = Caller::of(session);
        let spaces = self.watch.spaces();
        let root = self.spaces_root_now();
        let current = spaces.orchestrated_by(&session.id).map(|at| {
            let not_here = (spaces.stored(at)).map_or(Some("its space is gone"), |stored| {
                stored.not_orchestrated_from(root.as_deref(), &session.directory)
            });
            match not_here {
                None => (at, Role::Orchestrator, None),
                why => (at, Role::Former, why),
            }
        });
        let earlier = || {
            (0..spaces.iter().count())
                .find(|&at| (spaces.stored(at)).is_some_and(|s| s.earlier.contains(&session.id)))
                .map(|at| (at, Role::Former, Some(REPLACED)))
        };
        // A session in a space's own directory is no worker: one its record no longer names
        // as an earlier orchestrator is a former one still.
        let worker = || {
            let at = self.space_of_session(session)?;
            let here = (spaces.stored(at)?.directory.as_deref())
                .is_some_and(|dir| same(dir, &session.directory));
            Some(match here {
                true => (at, Role::Former, Some(NOT_RECORDED)),
                false => (at, Role::Worker, None),
            })
        };
        caller.space = current
            .or_else(earlier)
            .or_else(worker)
            .and_then(|(at, role, former)| {
                let id = spaces.stored(at)?.id.clone();
                Some(InSpace { id, role, former })
            });
        caller
    }

    /// What `caller`, an agent's session or the person, reaches of `session`.
    pub(super) fn reach_over(&self, caller: Option<&Caller>, session: &Hosted) -> Reach {
        Reach {
            recorded: self.watch.spaces().orchestrated_by(&session.id).is_some(),
            role: self.caller_of(session).space.map(|space| space.role),
            of_callers_space: caller.is_some_and(|caller| {
                caller.orchestrator()
                    && (caller.space.as_ref())
                        .is_some_and(|at| self.session_in_space(session, &at.id))
            }),
            callers_child: caller.is_some_and(|caller| session.parent.as_ref() == Some(&caller.id)),
        }
    }

    /// The caller `key` as it is now, if it is still `space`'s orchestrator: what an answer
    /// the person gave later checks again (ADR 0153, ADR 0161).
    ///
    /// # Errors
    ///
    /// That it is not, for the agent.
    pub(super) fn still_orchestrates(
        &self,
        key: crate::sessions::worker::SessionKey,
        space: &SpaceId,
    ) -> Result<Caller, &'static str> {
        let caller = (self.hosting.table.get(key)).map(|session| self.caller_of(session));
        caller
            .filter(|caller| {
                caller.orchestrator() && (caller.space.as_ref()).is_some_and(|at| at.id == *space)
            })
            .ok_or("your session is no longer its space's orchestrator")
    }

    /// `caller` as a call naming `repo` reaches: an orchestrator at the space's repository it
    /// names; another caller as it is, `repo` naming its own repository if given. A connection
    /// that is no hosted session names none.
    ///
    /// # Errors
    ///
    /// Why the call is refused, for the agent.
    pub(super) fn scoped(
        &self,
        caller: Option<Caller>,
        repo: Option<&str>,
    ) -> Result<Option<Caller>, String> {
        match (caller, repo) {
            (Some(caller), repo) => self.scoped_caller(caller, repo).map(Some),
            (None, None) => Ok(None),
            (None, Some(_)) => Err("\"repo\" is only for a session oso started".to_owned()),
        }
    }

    /// As [`App::scoped`], for `worktree_list`, whose `repo` may also be an absolute path in
    /// any repository oso trusts, from any hosted caller, which then lists that repository's
    /// worktrees (ADR 0222).
    ///
    /// # Errors
    ///
    /// Why the call is refused, for the agent.
    pub(super) fn scoped_listing(
        &self,
        caller: Option<Caller>,
        repo: Option<&str>,
    ) -> Result<Option<Caller>, String> {
        let path = repo.map(Path::new).filter(|path| path.is_absolute());
        match (caller, path) {
            (Some(caller), Some(path)) => {
                if self.trusted_repository_of(path).is_none() {
                    return Err(format!(
                        "{} is in no repository oso trusts",
                        quoted_path(path)
                    ));
                }
                self.scoped_to_path(caller, path).map(Some)
            }
            (caller, _) => self.scoped(caller, repo),
        }
    }

    /// As [`App::scoped`], for a hosted session's call.
    ///
    /// # Errors
    ///
    /// Why the call is refused, for the agent.
    pub(super) fn scoped_caller(
        &self,
        caller: Caller,
        repo: Option<&str>,
    ) -> Result<Caller, String> {
        if repo.is_some() && !caller.orchestrator() && caller.root.is_none() {
            return Err(self.no_project(&caller));
        }
        let members = self.caller_members(&caller);
        let named = if caller.orchestrator() {
            repo::for_orchestrator(repo, &members)?
        } else {
            repo::for_other(repo, &members, caller.root.as_deref())?
        };
        match named {
            Named::Own => Ok(caller),
            Named::Member(root) => self.at_member(caller, root),
        }
    }

    /// As [`App::scoped_caller`], with the directories `with_dirs` names, each with the trust
    /// of the space's repository it is of, for the job to check (ADR 0136, step 4b): only an
    /// orchestrator names any, and each must be a trusted repository's root or a worktree the
    /// space holds (`Stored::read_root`).
    ///
    /// # Errors
    ///
    /// Why the call is refused, for the agent.
    pub(super) fn scoped_with(
        &self,
        caller: Caller,
        repo: Option<&str>,
        with_dirs: &[PathBuf],
    ) -> Result<(Caller, Vec<(Trust, PathBuf)>), String> {
        if !with_dirs.is_empty() && !caller.orchestrator() {
            return Err("only a space's orchestrator names \"with_dirs\"".to_owned());
        }
        let spaces = self.watch.spaces();
        let stored =
            (caller.space.as_ref()).and_then(|space| spaces.stored(spaces.find(&space.id)?));
        let mut with = Vec::with_capacity(with_dirs.len());
        for dir in with_dirs {
            // A repository's root, or a worktree the space holds: never one git alone lists.
            let root = (stored.and_then(|stored| stored.read_root(dir)))
                .map(Path::to_path_buf)
                .ok_or_else(|| {
                    format!(
                        "{} is neither a repository of your space nor a worktree it holds",
                        quoted_path(dir)
                    )
                })?;
            let acting = self.at_member(caller.clone(), &root)?;
            let root = acting.acting_at.ok_or("that repository is not trusted")?;
            let trusted = self.trusted_list();
            with.push((Trust { root, trusted }, dir.clone()));
        }
        Ok((self.scoped_caller(caller, repo)?, with))
    }

    /// A call on the worktree at `path`, `worktree_remove`'s or a `worktree_list` naming a
    /// path, acts in the repository it is in (ADR 0222): for an orchestrator, the space's
    /// repository git listed it under, else the one whose root holds it, as before; else, from
    /// any caller, any repository oso trusts now by path and identity
    /// ([`App::trusted_repository_of`]). A path in none refuses an orchestrator, and leaves
    /// another caller in its own repository's scope, whose job then refuses it.
    ///
    /// # Errors
    ///
    /// Why the call is refused, for the agent.
    pub(super) fn scoped_to_path(&self, caller: Caller, path: &Path) -> Result<Caller, String> {
        if caller.orchestrator() {
            let members = self.caller_members(&caller);
            let listed = (self.listed_repository_of(path))
                .filter(|root| members.iter().any(|(_, member)| same(member, root)));
            let member = listed.or_else(|| repo::holding(&members, path).map(Path::to_path_buf));
            if let Some(root) = member {
                return self.at_member(caller, &root);
            }
        }
        match self.trusted_repository_of(path) {
            Some(trusted) => Ok(acting(caller, trusted)),
            None if caller.orchestrator() => {
                Err("that path is in no repository of your space nor any other oso trusts".into())
            }
            None => Ok(caller),
        }
    }

    /// The repository oso trusts now that the worktree at `path` is of, by the trust list's
    /// path and identity, which the job checks again on the disk: the one git listed it under
    /// for the worktree pane, else the deepest whose root holds it, where oso makes its
    /// worktrees. Nothing here touches the disk, so a worktree outside its repository's root
    /// that no listing holds is not found.
    fn trusted_repository_of(&self, path: &Path) -> Option<TrustedRoot> {
        let list = self.editor.trust_list()?;
        let listed = self.listed_repository_of(path);
        let root = repo::trusted_holding(list.roots(), listed.as_deref(), path)?;
        TrustedRoot::of_member(list, &root.path, root.identity)
    }

    /// `caller`, an orchestrator, acting at its space's repository `root`, which oso must
    /// trust now by path and identity.
    pub(super) fn at_member(&self, caller: Caller, root: &Path) -> Result<Caller, String> {
        let spaces = self.watch.spaces();
        let member = (caller.space.as_ref())
            .and_then(|space| spaces.stored(spaces.find(&space.id)?))
            .and_then(|stored| stored.member(root));
        let trusted = member
            .and_then(|member| self.member_trust(member))
            .ok_or_else(|| {
                self.not_trusted_for(format!(
                    "{} is not trusted in oso; the person trusts it with trust-project",
                    quoted_path(root)
                ))
            })?;
        Ok(acting(caller, trusted))
    }

    /// Why `caller`, whose session runs in no project, has no repository of its own to act in
    /// (ADR 0223): as a former orchestrator, and why it is one, or as a session whose directory
    /// is no project's root; with what it may still name.
    pub(super) fn no_project(&self, caller: &Caller) -> String {
        let hint = "; worktree_list takes a path in any repository oso trusts as \"repo\", and \
             worktree_remove a worktree's path in one";
        match (caller.space.as_ref()).filter(|space| space.role == Role::Former) {
            Some(space) => format!(
                "your session is no longer its space's orchestrator: {}. So it reaches no \
                 repository of the space by name, and it runs in no project{hint}",
                space.former.unwrap_or("oso does not know why")
            ),
            None => format!(
                "your session runs in no project: oso found none whose root is {}{hint}",
                quoted_path(&caller.runs_in)
            ),
        }
    }

    /// The name of the space `caller` orchestrates, for its workers' briefs.
    pub(super) fn space_orchestrated_by(&self, caller: &Caller) -> Option<String> {
        caller
            .orchestrator()
            .then(|| self.orchestrated_space(&caller.id))
            .flatten()
    }

    /// The repositories of `caller`'s space by name and root; none outside a space.
    fn caller_members(&self, caller: &Caller) -> Vec<(String, PathBuf)> {
        let spaces = self.watch.spaces();
        let at = (caller.space.as_ref()).and_then(|space| spaces.find(&space.id));
        at.map(|at| spaces.member_names(at)).unwrap_or_default()
    }

    /// Whether `caller` may see `session`: an orchestrator, current or not, only its space's
    /// sessions (Q7); any other caller every one.
    pub(super) fn caller_sees(&self, caller: Option<&Caller>, session: &Hosted) -> bool {
        match caller.and_then(|caller| caller.scoped().then_some(caller.space.as_ref()?)) {
            Some(space) => self.session_in_space(session, &space.id),
            None => true,
        }
    }

    /// The sessions in the worktree at `path`, as `worktree_list` names them, of space `id`
    /// only: any other is counted, not named (Q7).
    pub(super) fn space_sessions_in(&self, path: &Path, id: &SpaceId) -> Vec<String> {
        let mut named = self.sessions_in_where(path, |s| self.session_in_space(s, id));
        let others = self.others_in(Some(id), path).len();
        if others > 0 {
            named.push(format!("{others} outside your space"));
        }
        named
    }

    /// The sessions in `path` outside space `id`, archived ones too: for `None`, a caller in no
    /// space, every one, as none is of its space.
    pub(super) fn others_in(&self, id: Option<&SpaceId>, path: &Path) -> Vec<&Hosted> {
        let spaces = self.watch.spaces();
        let space_of = |session: &Hosted| {
            let at = self.space_of_session(session)?;
            Some(&spaces.stored(at)?.id)
        };
        (self.hosting.table.all().iter())
            .filter(|s| in_place(&s.directory, path) && is_other(id, space_of(s)))
            .collect()
    }

    /// Whether `session` is one of space `id`'s.
    pub(super) fn session_in_space(&self, session: &Hosted, id: &SpaceId) -> bool {
        let spaces = self.watch.spaces();
        self.space_of_session(session)
            .and_then(|at| spaces.stored(at))
            .is_some_and(|stored| &stored.id == id)
    }
}

/// Whether a session of `space` is another's to a caller of space `own`: any is to a caller in no
/// space, one in no space too.
fn is_other(own: Option<&SpaceId>, space: Option<&SpaceId>) -> bool {
    own.is_none() || space != own
}

/// Whether `place` is `path` or inside it, by ADR 0114's comparison of each part.
pub(super) fn in_place(place: &Path, path: &Path) -> bool {
    place.ancestors().any(|above| same(above, path))
}

/// `caller` acting at the repository `trusted`, as from its main checkout.
fn acting(mut caller: Caller, trusted: TrustedRoot) -> Caller {
    caller.directory = trusted.path().to_path_buf();
    caller.root = Some(trusted.path().to_path_buf());
    caller.acting_at = Some(trusted);
    caller
}

/// A path as the agent is told it.
fn quoted_path(path: &Path) -> String {
    crate::sessions::tools::quoted(&path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::is_other;
    use crate::sessions::spaces::SpaceId;

    #[test]
    fn a_caller_in_no_space_has_no_session_of_its_own_space() {
        let (ours, theirs) = (SpaceId::from_random([1; 16]), SpaceId::from_random([2; 16]));
        assert!(!is_other(Some(&ours), Some(&ours)));
        assert!(is_other(Some(&ours), Some(&theirs)));
        assert!(is_other(Some(&ours), None));
        assert!(is_other(None, Some(&theirs)));
        assert!(is_other(None, None), "asked about too");
    }
}
