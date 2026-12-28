//! `session_resume` (ADR 0153): a space's orchestrator resumes a stopped session of its space,
//! as the person's `session-resume` does, in the session's own buffer, under its name and in
//! its directory. It asks the person, or goes without asking by ADR 0135's rules, the session
//! then counting toward the caller's limit while it runs. A conversation that runs in another
//! process is refused, never forked. An archived session is brought back first, as the person's
//! `A` does, and is archived again if it does not start. One on opencode resumes by the same rules, where the
//! person lets the caller use opencode, and always asks where opencode's own rules hold in it (ADR 0341, step 9.3).
//!
//! Must not depend on: key presses or how a frame is drawn. The resume itself is the hosting
//! code's, on the session's start thread.

use std::path::{Path, PathBuf};

use super::super::super::App;
use super::asks::{Plan, Then, Words};
use super::question::details;
use super::space::in_place;
use super::{Caller, Pending, shown};
use crate::sessions::driver::Driver;
use crate::sessions::driver::opencode::config::Permissions;
use crate::sessions::hosted::Hosted;
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::tools::{self as rules, Resumable, Tool};
use crate::sessions::worker::SessionKey;
use crate::sessions::worktree::prepare::Prepare;

/// What `?` shows of a resume, after the question.
const RESUME_DETAILS: &str =
    "The session takes up its own conversation in its own buffer; oso sends it no prompt.";

/// What the person's `y`, or a resume without asking, runs.
#[derive(Debug)]
pub(in crate::app) struct Resuming {
    /// The session to resume.
    pub(super) key: SessionKey,
    /// The orchestrator that asked.
    caller: SessionKey,
    caller_id: SessionId,
    /// Its space, where the session must still be at the person's `y`.
    space: SpaceId,
}

impl App {
    /// `session_resume` of `session` from `caller`.
    pub(super) fn tool_session_resume(
        &mut self,
        pending: Pending,
        tool: &Tool,
        caller: &Caller,
        session: &str,
    ) {
        let Some(space) = (caller.space.as_ref()).filter(|_| caller.orchestrator()) else {
            return pending.answer(Err(
                "only a space's orchestrator resumes sessions; the person resumes this one".into(),
            ));
        };
        let space = space.id.clone();
        let (key, id, trusted, look) = match self.find_session(Some(caller), session) {
            Ok(found) => {
                let trusted = self.trusted_where_it_runs(found);
                let look = self.looked_at_in(caller, found, &space);
                (found.key, found.id.clone(), trusted, look)
            }
            Err(why) => return pending.answer(Err(why)),
        };
        if let Err(why) = self.resumable(caller.key, key) {
            return pending.answer(Err(why));
        }
        let resuming = Resuming {
            key,
            caller: caller.key,
            caller_id: caller.id.clone(),
            space,
        };
        let target = id.as_str().to_owned();
        if let Some((acting, directory)) = look {
            let looked = (
                Then::Resume(resuming),
                Prepare::Directory(directory),
                Vec::new(),
            );
            return self.tool_prepare(pending, tool, &acting, target, looked);
        }
        if let Err(why) = self.admit_tool(tool, caller, &target) {
            return pending.answer(Err(why));
        }
        self.queue_resume(pending, caller, trusted, resuming);
    }

    /// Puts the question of `resuming`, or carries it out by ADR 0135's rules, its directory
    /// in a project `trusted` now or not.
    pub(super) fn queue_resume(
        &mut self,
        pending: Pending,
        caller: &Caller,
        trusted: bool,
        resuming: Resuming,
    ) {
        // It may have changed while a job looked at its directory.
        if let Err(why) = self.still_resumable(&resuming) {
            return pending.answer(Err(why));
        }
        let Some(session) = self.hosting.table.get(resuming.key) else {
            return pending.answer(Err("that session is gone".into()));
        };
        let (name, place) = (&session.name, shown(&session.directory));
        let label = match session.archived {
            true => rules::bring_back_question(&caller.name, name, &place),
            false => rules::resume_question(&caller.name, name, &place),
        };
        let own = self.under_opencodes_rules(session);
        let label = match session.driver {
            Driver::Claude => label,
            Driver::Opencode => rules::on_opencode(label, own),
        };
        let said = rules::resume_started(&caller.name, name, &place);
        let words = Words(
            label.clone(),
            details(&caller.name, &label, RESUME_DETAILS),
            said,
        );
        let target = session.id.as_str().to_owned();
        self.ask_or_start(
            pending,
            caller,
            // The person's own setting there, so they are always asked.
            (target, trusted && !own),
            words,
            Plan::Resume(resuming),
        );
    }

    /// The caller and the directory for a job to look at before archived `session` of `space` is
    /// resumed, as `session_start` in a repository of the space has it looked at: `caller`
    /// acting at the repository whose root, or whose worktree the space holds, the session's
    /// directory is, if oso trusts that repository by path and identity. `None` when a buffer
    /// has the session's project open, which then says whether it is trusted, and when nothing
    /// is found: the call asks.
    fn looked_at_in(
        &self,
        caller: &Caller,
        session: &Hosted,
        space: &SpaceId,
    ) -> Option<(Caller, PathBuf)> {
        let open = (session.root.as_deref()).and_then(|root| self.open_trust_at(root));
        if !session.archived || open.is_some() {
            return None;
        }
        let spaces = self.watch.spaces();
        let stored = spaces.stored(spaces.find(space)?)?;
        let root = stored.read_root(&session.directory)?;
        let acting = self.at_member(caller.clone(), root).ok()?;
        Some((acting, session.directory.clone()))
    }

    /// Whether a buffer has session `key`'s project open, not trusted.
    pub(super) fn open_untrusted(&self, key: SessionKey) -> bool {
        let root = (self.hosting.table().get(key)).and_then(|session| session.root.as_deref());
        root.and_then(|root| self.open_trust_at(root))
            .is_some_and(|trusted| trusted.is_none())
    }

    /// Whether `session`'s project is trusted now, by an open buffer of it, its own among them,
    /// as for a start in the caller's own directory (ADR 0135, Q4), and it runs in that project:
    /// a record whose root and directory part ways never resumes without asking.
    fn trusted_where_it_runs(&self, session: &Hosted) -> bool {
        let under_root =
            (session.root.as_deref()).is_some_and(|root| in_place(&session.directory, root));
        under_root && self.caller_trusted_now(&Caller::of(session))
    }

    /// Whether opencode's own rules decide what `session` asks once it resumes, by who started it and the
    /// person's setting.
    fn under_opencodes_rules(&self, session: &Hosted) -> bool {
        let own = self.configuration.opencode_own_permissions();
        session.driver == Driver::Opencode
            && Permissions::of(session.origin, own) == Permissions::Own
    }

    /// Whether session `key` may be resumed by the session `caller`, by
    /// [`rules::resumable`] and, on opencode, by what the person lets agents use and what it can go on with.
    fn resumable(&self, caller: SessionKey, key: SessionKey) -> Result<(), String> {
        let session = self
            .hosting
            .table()
            .get(key)
            .ok_or("that session is gone")?;
        let name_taken = (self.hosting.table().iter()).any(|other| {
            other.key != key && !other.archived && other.name.eq_ignore_ascii_case(&session.name)
        });
        rules::resumable(Resumable {
            caller: key == caller,
            runs: session.runs(),
            archived: session.archived,
            name_taken,
            // An orchestrator of the space, current or earlier, sees its space only.
            orchestrator: self.caller_of(session).scoped(),
            buffer: (session.buffer).is_some_and(|id| self.editor.buffer(id).is_some()),
        })?;
        if session.driver == Driver::Opencode {
            self.agent_may_use(caller, Driver::Opencode)?;
            self.agent_resumable_on_opencode(session)?;
        }
        Ok(())
    }

    /// Whether `resuming`'s rules still hold, as they are at the person's `y`: its caller is
    /// still its space's orchestrator, the session still of that space and still resumable.
    fn still_resumable(&self, resuming: &Resuming) -> Result<(), String> {
        self.still_orchestrates(resuming.caller, &resuming.space)?;
        let table = self.hosting.table();
        let in_space = (table.get(resuming.key))
            .is_some_and(|session| self.session_in_space(session, &resuming.space));
        if !in_space {
            return Err("that session is no longer of your space".into());
        }
        self.resumable(resuming.caller, resuming.key)
    }

    /// The person's `y`, or a resume without asking: the session resumes behind what the
    /// person is doing, if it still may, and the call's reply waits for it to run. `said`, for
    /// a resume without asking, is said once it is under way.
    pub(super) fn carry_out_resume(
        &mut self,
        mut pending: Pending,
        resuming: Resuming,
        said: Option<String>,
    ) {
        if let Err(why) = self.still_resumable(&resuming) {
            return pending.answer(Err(why));
        }
        let key = resuming.key;
        let said = match self.bring_back_for(key, resuming.caller, pending.unasked) {
            Some(back) => {
                pending.brought_back = true;
                Some(back)
            }
            None => said,
        };
        let asked = !pending.unasked;
        match self.resume_hosted(key, false) {
            Ok(()) => {
                let tools = &mut self.hosting.tools;
                if pending.unasked {
                    // Only running sessions count, so only theirs are kept.
                    let table = self.hosting.table.all();
                    tools
                        .resumed
                        .retain(|kept, _| table.iter().any(|s| s.key == *kept && s.runs()));
                    tools.resumed.insert(key, resuming.caller_id);
                } else {
                    tools.resumed.remove(&key);
                }
                tools.starts.insert(key, pending);
                if let Some(said) = said {
                    self.say_of_agent(&said, asked);
                }
            }
            Err(why) => {
                if pending.brought_back {
                    self.archive_again(key, &why);
                }
                pending.answer(Err(why));
            }
        }
    }

    /// Brings session `key` back for the agent `caller`, as the person's `A` does, if it is
    /// archived: what the echo area says of it once its resume is under way, `unasked` or not.
    fn bring_back_for(
        &mut self,
        key: SessionKey,
        caller: SessionKey,
        unasked: bool,
    ) -> Option<String> {
        let by = self.hosting.table.get(caller)?.name.clone();
        let session = (self.hosting.table.get_mut(key)).filter(|session| session.archived)?;
        session.archived = false;
        let place = shown(&session.directory);
        let said = rules::brought_back(&by, &session.name, &place, unasked);
        self.bring_back_closed(key);
        Some(said)
    }

    /// Session `key`, which an agent's resume brought back, did not start, and `why`: archived
    /// again, as it was, its buffers to close, which the echo area says.
    pub(super) fn archive_again(&mut self, key: SessionKey, why: &str) {
        let Some(session) = self.hosting.table.get_mut(key) else {
            return;
        };
        session.archived = true;
        let name = rules::quoted(&session.name);
        self.archived_buffers_close(key);
        self.remember_sessions();
        (self.editor).message(format!(
            "Agent: session {name} is archived again, as it did not start: {why}"
        ));
    }

    /// The start thread found the conversation of session `key` live in another process while
    /// a tool's call resumed it: the call is refused, as no agent forks a conversation (ADR
    /// 0153). Returns whether a call waited for it; if not, the person's resume offers a fork.
    pub(in crate::app) fn session_tool_live(
        &mut self,
        key: SessionKey,
        pid: Option<u32>,
        directory: Option<&Path>,
    ) -> bool {
        let Some(pending) = self.hosting.tools.starts.remove(&key) else {
            return false;
        };
        self.forget_agent_resume(key);
        let by = pid.map_or_else(
            || "another process".to_owned(),
            |pid| format!("process {pid}"),
        );
        let place = directory.map_or_else(
            || "a directory oso cannot tell".to_owned(),
            |directory| rules::quoted(&shown(directory)),
        );
        let why = format!(
            "its conversation runs in {by} in {place}: stop it there first; oso forks a \
             conversation only for the person"
        );
        self.agent_log(&format!("{}: not started", pending.tool));
        if pending.brought_back {
            self.archive_again(key, &why);
        } else {
            let name = (self.hosting.table.get(key))
                .map_or_else(|| "a session".to_owned(), |s| rules::quoted(&s.name));
            self.editor
                .message(format!("Agent: session {name} not resumed: {why}"));
        }
        pending.answer(Err(why));
        true
    }

    /// Session `key` is no agent's resume any more: the person resumed it, or it did not start.
    pub(in crate::app) fn forget_agent_resume(&mut self, key: SessionKey) {
        self.hosting.tools.resumed.remove(&key);
    }
}
