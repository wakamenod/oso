//! The agents' session tools in the app (ADR 0121, "The bridge and the channel"; step 6):
//! who calls, what each call may do, and carrying it out with what the sessions and worktree
//! code already has. The rules are `sessions::tools`'; this only applies them.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk or
//! starts a process: git runs on the worktree jobs, and a session starts on its start thread,
//! only after the person's `y`, or without asking as the person's configuration lets a session
//! they started (ADR 0135).
//!
//! - A connection proven to be a hosted session's bridge calls as that session. Any other
//!   connection may only read, within the selected window's project (the author's choice), or
//!   ask to move its own session into a space, which asks the person each time (ADR 0151).
//! - A tool that asks puts its question to the person once they are free, as the connection's
//!   own question waits, and its reply waits for the answer and for what the answer starts.
//! - A call that changes something is refused within a minute of the person's `n` to the same
//!   call, and past its session's 30 calls that ask or change in a minute (ADR 0178); no count
//!   waits for the person (ADR 0177).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::time::Instant;

use oso_core::buffer::BufferId;

use super::super::App;
use crate::channel::protocol::sessions::{Call, RunMode};
use crate::channel::{Connection, Reply};
use crate::config::AgentStarts;
use crate::git::TrustedRoot;
use crate::git::printable;
use crate::sessions::hosted::Hosted;
use crate::sessions::identity::Origin;
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::tools::{self as rules, Asks, Guard, Tool};
use crate::sessions::worker::SessionKey;
use crate::sessions::worktree::jobs::Report;

mod add_repo;
mod answer;
mod archive;
mod asks;
mod close;
mod drivers;
mod finish;
mod gone;
mod message;
mod moving;
mod pull_add;
mod question;
mod reads;
mod remove;
mod rename;
mod report;
mod restart;
mod resume;
mod space;
pub(in crate::app) mod space_new;
mod starting;
mod trust;
mod wake;
use wake::wake_of;

pub(in crate::app) use add_repo::AddLook;
pub(in crate::app) use question::Question;
use reads::Listing;
pub(in crate::app) use remove::held_still;
#[cfg(test)]
pub(in crate::app) use trust::tool_trust;

use crate::sessions::tools::QUESTION_WAITS;

/// What the app keeps of the agents' session tools.
#[derive(Debug, Default)]
pub(in crate::app) struct Tools {
    guard: Guard,
    /// Calls whose reply waits for a worktree job, by the job's token.
    jobs: HashMap<u64, Job>,
    /// Calls whose reply waits for a session to start, by its key.
    starts: HashMap<SessionKey, Pending>,
    /// The question of a tool that asks, before and while it is asked.
    question: Option<Question>,
    /// A `move_to_space` call whose asker is being looked for (ADR 0151).
    looking: Option<moving::Looking>,
    /// When each caller's recent worktree listings started, for their limit.
    listings: HashMap<Lister, Vec<Instant>>,
    /// `*Agent request*`, while it is shown for a question.
    details: Option<BufferId>,
    /// The one agent listing that runs, by its job's token, and what stops it.
    listing: Option<(u64, Arc<AtomicBool>)>,
    /// Whether sessions the person started may start sessions without asking, and how many
    /// each, as `config.toml` said at oso's start (ADR 0135).
    pub(in crate::app) agent_starts: AgentStarts,
    /// `agent-starts-ask` since: every start asks, until `agent-starts-allow` or oso restarts.
    pub(in crate::app) agent_starts_held: bool,
    /// The sessions an agent resumed without asking, by key, with the session that resumed
    /// them: each counts toward that caller's limit while it runs (ADR 0153). Memory only.
    resumed: HashMap<SessionKey, SessionId>,
    /// The registry looks of archives that stop a session, by token (ADR 0179).
    archive_looks: HashMap<u64, archive::Looking>,
    /// The last look's token.
    archive_token: u64,
    /// The agents' space closes: their registry looks, and those that wait for the caller's
    /// turn to end (ADR 0219). Memory only.
    closes: close::Closes,
    /// The look of an agent's restart that runs, and the last look's token (ADR 0230).
    restart_look: Option<restart::Looking>,
    restart_token: u64,
    /// The reports shown to the person (ADR 0352).
    reports: report::Pages,
}

/// A call whose reply waits.
#[derive(Debug)]
pub(in crate::app) struct Pending {
    connection: Connection,
    reply: Sender<Reply>,
    tool: &'static str,
    /// It starts without asking (ADR 0135), which its reply says.
    unasked: bool,
    /// The mode it asked for, which its reply says when it was not given (ADR 0121, "A start's
    /// mode, as amended").
    mode: Option<RunMode>,
    /// The wake rule it asked for, set on its session as it starts (ADR 0302).
    wake: Option<crate::sessions::wake::Rule>,
    /// Its resume brought an archived session back, which is archived again if it does not start.
    brought_back: bool,
}

impl Tools {
    /// How many worktrees are being made for sessions `parent` starts without asking.
    fn unasked_worktrees_being_made(&self, parent: &SessionId) -> usize {
        self.jobs
            .values()
            .filter(|job| {
                matches!(job, Job::Creating(creating)
                    if creating.origin == Origin::Unasked && &creating.parent == parent)
            })
            .count()
    }
}

impl Pending {
    /// The connection the call came on.
    pub(in crate::app) fn connection(&self) -> Connection {
        self.connection
    }

    pub(in crate::app) fn answer(self, reply: Reply) {
        let _ = self.reply.send(reply);
    }
}

/// What a worktree job's report is for.
#[derive(Debug)]
enum Job {
    /// Looking before the person is asked.
    Prepared(Box<asks::Preparing>),
    /// Making a worktree after the person's `y`; its session starts next.
    Creating(asks::Creating),
    Listing(Listing),
    Removing(remove::Removing),
    /// What git says of a worker's files, for its report (ADR 0352).
    Report(Box<report::Asked>),
}

impl Job {
    /// Whose call it is; `None` for the person's.
    fn connection(&self) -> Option<Connection> {
        Some(match self {
            Self::Prepared(preparing) => preparing.pending.connection,
            Self::Creating(creating) => creating.pending.connection,
            Self::Listing(listing) => listing.pending.connection,
            Self::Removing(removing) => removing.connection,
            Self::Report(asked) => return asked.connection(),
        })
    }
}

/// Who a worktree listing is for, for its limit.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Lister {
    Session(SessionId),
    Outside(Connection),
}

/// The hosted session a call comes from, as far as the call needs it.
#[derive(Clone, Debug)]
pub(in crate::app) struct Caller {
    key: SessionKey,
    id: SessionId,
    name: String,
    /// Where its calls act: where it runs, or for an orchestrator the repository it names.
    directory: PathBuf,
    /// Where it runs.
    runs_in: PathBuf,
    root: Option<PathBuf>,
    runs: bool,
    /// How it started, for whether it may start sessions without asking (ADR 0135).
    origin: Origin,
    /// Its issue space and its part there, where it is in one (ADR 0136, step 4).
    space: Option<space::InSpace>,
    /// The trust of the space's repository an orchestrator's call names: it acts there, as
    /// from that repository's main checkout.
    acting_at: Option<TrustedRoot>,
}

impl Caller {
    fn of(session: &Hosted) -> Self {
        Self {
            key: session.key,
            id: session.id.clone(),
            name: session.name.clone(),
            directory: session.directory.clone(),
            runs_in: session.directory.clone(),
            root: session.root.clone(),
            runs: session.runs(),
            origin: session.origin,
            space: None,
            acting_at: None,
        }
    }

    /// Whether it is its space's orchestrator, which reaches the space's repositories.
    fn orchestrator(&self) -> bool {
        (self.space.as_ref()).is_some_and(|space| space.role == space::Role::Orchestrator)
    }

    /// Whether it sees its space's sessions only: an orchestrator, current or not.
    fn scoped(&self) -> bool {
        (self.space.as_ref()).is_some_and(|space| space.role != space::Role::Worker)
    }

    /// Its space, whatever its part there.
    fn own_space(&self) -> Option<&SpaceId> {
        self.space.as_ref().map(|space| &space.id)
    }
}

impl App {
    /// A session tool's call from `connection`, whose reply goes to `reply` now or once what
    /// it waits for has happened.
    pub(in crate::app) fn session_tool(
        &mut self,
        connection: Connection,
        call: Call,
        reply: Sender<Reply>,
    ) {
        let Some(&tool) = rules::tool(call.name()) else {
            let _ = reply.send(Err("no such session tool".into()));
            return;
        };
        // A call that changes something waits for the configuration's first look, so that
        // `[sessions]` and `agent_starts` are the person's (ADR 0173); a read is answered now.
        if !tool.read_only() && self.starts_wait() {
            let run = move |app: &mut App| app.session_tool(connection, call, reply);
            return self.hold_call(connection, run);
        }
        let caller = (self.hosting.table.by_connection(connection)).map(|s| self.caller_of(s));
        let pending = Pending {
            connection,
            reply,
            tool: tool.name,
            unasked: false,
            mode: None,
            wake: None,
            brought_back: false,
        };
        if caller.is_none() && !tool.outside {
            return pending.answer(Err(format!(
                "{} is only for a session oso started; this agent may read sessions and worktrees",
                tool.name
            )));
        }
        if tool.read_only() {
            // Reads may come many times a second, as `state` does.
            self.agent_log_often(tool.name);
        } else {
            let who = caller
                .as_ref()
                .map_or_else(|| "an agent".to_owned(), |c| printable(&c.name, 40));
            self.agent_log(&format!("{}: from {who}", tool.name));
        }
        match (call, caller) {
            // Only a session started outside oso moves (ADR 0151).
            (Call::MoveToSpace { space }, None) => self.tool_move_to_space(pending, space),
            (Call::MoveToSpace { .. }, Some(_)) => pending.answer(Err(
                "your session is oso's already; move_to_space is for a session started outside oso"
                    .into(),
            )),
            (call, caller) => self.carry_tool(pending, tool, call, caller),
        }
    }

    /// Carries out `call` of `tool` from `caller`, admitted to the channel.
    fn carry_tool(&mut self, pending: Pending, tool: Tool, call: Call, caller: Option<Caller>) {
        match (call, caller) {
            (Call::List { offset }, caller) => {
                pending.answer(self.session_list(caller.as_ref(), offset))
            }
            (Call::State { session }, caller) => {
                pending.answer(self.session_state(caller.as_ref(), &session))
            }
            (Call::WorktreeList { repo }, caller) => {
                match self.scoped_listing(caller, repo.as_deref()) {
                    Ok(caller) => self.tool_worktree_list(pending, caller),
                    Err(why) => pending.answer(Err(why)),
                }
            }
            (Call::WorktreeRemove { path }, Some(caller)) => {
                match self.scoped_to_path(caller, &path) {
                    Ok(caller) => self.tool_worktree_remove(pending, &tool, &caller, path),
                    Err(why) => pending.answer(Err(why)),
                }
            }
            (Call::SpaceStatus, caller) => pending.answer(self.space_status(caller.as_ref())),
            (
                call @ (Call::Resume { .. } | Call::Rename { .. } | Call::Archive { .. }),
                Some(caller),
            ) => self.carry_on_session(pending, &tool, call, &caller),
            (call @ (Call::Wake { .. } | Call::Message { .. }), Some(caller)) => {
                self.carry_on_session(pending, &tool, call, &caller);
            }
            (call @ (Call::Report { .. } | Call::ReportRead { .. }), Some(caller)) => {
                self.carry_report(pending, &tool, call, &caller);
            }
            (Call::SpaceAddRepo { path }, Some(caller)) => {
                self.tool_space_add_repo(pending, &tool, &caller, path);
            }
            (Call::SpaceClose { space }, Some(caller)) => {
                self.tool_space_close(pending, &tool, &caller, &space);
            }
            (Call::Restart, Some(caller)) => self.tool_restart(pending, &tool, &caller),
            (call @ Call::SpaceNew { .. }, Some(c)) => {
                self.tool_space_new(pending, &tool, &c, call)
            }
            (Call::SpaceFinish { space }, Some(c)) => {
                self.tool_space_finish(pending, &tool, &c, &space);
            }
            (Call::SpacePullAdd { repo, number }, Some(c)) => {
                self.tool_space_pull_add(pending, &tool, &c, (&repo, number));
            }
            (
                Call::Answer {
                    session,
                    request,
                    tool: of,
                    answer,
                    reason,
                },
                caller,
            ) => {
                let reply = self.session_answer(
                    caller.as_ref(),
                    &session,
                    &request,
                    &of,
                    &answer,
                    reason.as_deref(),
                );
                pending.answer(reply);
            }
            (Call::DraftSet { id, text }, Some(caller)) => {
                pending.answer(self.tool_draft_set(&tool, &caller, &id, &text));
            }
            (call @ (Call::StartWorktree { .. } | Call::Start { .. }), Some(caller)) => {
                self.carry_start(pending, &tool, call, caller);
            }
            // `session_tool` carried it out already.
            (Call::MoveToSpace { .. }, _) | (_, None) => {
                pending.answer(Err("this tool is only for a session oso started".into()));
            }
        }
    }

    /// Carries out `call` of `tool`, a start of a session, from `caller`.
    fn carry_start(&mut self, mut pending: Pending, tool: &Tool, mut call: Call, caller: Caller) {
        if let Call::StartWorktree { runs, .. } | Call::Start { runs, .. } = &mut call {
            pending.mode = runs.mode;
            if let Err(why) = self.settle_driver(&caller, runs) {
                return pending.answer(Err(why));
            }
        }
        match call {
            Call::StartWorktree {
                branch,
                base,
                brief,
                name,
                repo,
                with_dirs,
                runs,
                wake,
            } => {
                if let Err(why) = wake_of(&mut pending, &caller, wake) {
                    return pending.answer(Err(why.into()));
                }
                let (caller, with) = match self.scoped_with(caller, repo.as_deref(), &with_dirs) {
                    Ok(scoped) => scoped,
                    Err(why) => return pending.answer(Err(why)),
                };
                let call = asks::WorktreeCall {
                    branch,
                    base,
                    brief,
                    name,
                    with,
                    runs,
                };
                self.tool_start_worktree(pending, tool, &caller, call);
            }
            Call::Start {
                directory,
                name,
                brief,
                repo,
                with_dirs,
                runs,
                wake,
            } => {
                if let Err(why) = wake_of(&mut pending, &caller, wake) {
                    return pending.answer(Err(why.into()));
                }
                let (caller, with) = match self.scoped_with(caller, repo.as_deref(), &with_dirs) {
                    Ok(scoped) => scoped,
                    Err(why) => return pending.answer(Err(why)),
                };
                let call = asks::StartCall {
                    directory,
                    name,
                    brief,
                    with,
                    runs,
                };
                self.tool_session_start(pending, tool, &caller, call);
            }
            _ => pending.answer(Err("not a start".into())),
        }
    }

    /// Carries out `call` of `tool`, which acts on one session, from `caller`.
    fn carry_on_session(&mut self, pending: Pending, tool: &Tool, call: Call, caller: &Caller) {
        match call {
            Call::Resume { session } => self.tool_session_resume(pending, tool, caller, &session),
            Call::Rename { session, name } => {
                self.tool_session_rename(pending, tool, caller, (&session, &name));
            }
            Call::Archive { session } => {
                self.tool_session_archive(pending, tool, caller, &session);
            }
            Call::Wake { session, wake } => {
                self.tool_session_wake(pending, tool, caller, (&session, wake));
            }
            Call::Message {
                session,
                text,
                replace,
            } => {
                let reply = self.tool_session_message(tool, caller, &session, (text, replace));
                pending.answer(reply);
            }
            _ => pending.answer(Err("that call names no session".into())),
        }
    }

    /// `draft_set` of `text` for request `id` from `caller`, once admitted.
    fn tool_draft_set(&mut self, tool: &Tool, caller: &Caller, id: &str, text: &str) -> Reply {
        self.admit_tool(tool, caller, id)?;
        self.draft_set(caller.key, &caller.runs_in, &caller.name, id, text)
    }

    /// Lets a call of `tool` on `target` from `caller` through, or says why it is refused:
    /// within a minute of the person's `n` to the same call, past the caller's rate of calls
    /// that ask or change (ADR 0178), or, for a tool that asks, while another agent's question
    /// waits, which does not count toward the rate. A start that may go ahead
    /// without asking is not held back by another's question here; it is if it asks after all.
    fn admit_tool(&mut self, tool: &Tool, caller: &Caller, target: &str) -> Result<(), String> {
        self.admit_asking(tool, tool.asks, caller, target)
    }

    /// As [`App::admit_tool`], for a call that asks as `asks` says rather than as the table
    /// says of its tool: an archive of a stopped session asks nothing (ADR 0179).
    fn admit_asking(
        &mut self,
        tool: &Tool,
        asks: Asks,
        caller: &Caller,
        target: &str,
    ) -> Result<(), String> {
        let may_go_unasked = asks == Asks::UnlessAllowed && self.standing(caller).goes_unasked();
        if asks != Asks::No && !may_go_unasked && self.agent_question_waits() {
            return Err(QUESTION_WAITS.into());
        }
        if asks == Asks::No
            && let Some(why) = self.agent_waits()
        {
            return Err(why.into());
        }
        self.hosting
            .tools
            .guard
            .admit(&caller.id, tool.name, target, Instant::now())
            .map_err(|refusal| refusal.why())
    }

    /// A report of a worktree job, taken if a tool's call waits for it, else given back.
    pub(in crate::app) fn session_tool_report(&mut self, report: Report) -> Option<Report> {
        // An agent's removal is cleared as the person's is, and its job waits for the end.
        let report = match report {
            Report::Clear { token, path, go }
                if matches!(self.hosting.tools.jobs.get(&token), Some(Job::Removing(_))) =>
            {
                self.tool_clear(token, &path, go);
                return None;
            }
            report => report,
        };
        let token = match &report {
            // An agent's removal whose branch is not merged ends with `Checked` (ADR 0220); the
            // person's checks are given back below.
            Report::Prepared { token, .. }
            | Report::Step { token, .. }
            | Report::Created { token, .. }
            | Report::Listed { token, .. }
            | Report::Row { token, .. }
            | Report::Merged { token, .. }
            | Report::Forecast { token, .. }
            | Report::ListEnded { token }
            | Report::Removed { token, .. }
            | Report::Checked { token, .. }
            | Report::Files { token, .. } => *token,
            Report::Branches { .. }
            | Report::Clear { .. }
            | Report::Tree { .. }
            | Report::TreePulls { .. }
            | Report::TreeChecks { .. }
            | Report::TreeFollowed { .. }
            | Report::PullViewed { .. }
            | Report::RemotesNamed { .. }
            | Report::GithubOf { .. }
            | Report::MergedPull { .. }
            | Report::Pulls { .. }
            | Report::WorkMerged { .. } => {
                return Some(report);
            }
        };
        // The agent listing that runs ends with its last report, whether or not a call still
        // waits for it: one cut or given up on is still the agents' to swallow.
        let listing = self
            .hosting
            .tools
            .listing
            .as_ref()
            .is_some_and(|(running, _)| *running == token);
        if listing
            && matches!(
                report,
                Report::ListEnded { .. } | Report::Listed { result: Err(_), .. }
            )
        {
            self.hosting.tools.listing = None;
        }
        let Some(job) = self.hosting.tools.jobs.remove(&token) else {
            return (!listing).then_some(report);
        };
        match job {
            Job::Prepared(preparing) => self.tool_prepared(*preparing, report),
            Job::Creating(creating) => self.tool_creating(token, creating, report),
            Job::Listing(listing) => self.tool_listing(token, listing, report),
            Job::Removing(removing) => self.tool_removed(removing, report),
            Job::Report(asked) => self.tool_report_seen(*asked, report),
        }
        None
    }

    /// Whether another agent's question waits for the person, or one of this tool's.
    fn agent_question_waits(&self) -> bool {
        self.hosting.tools.question.is_some() || self.agent_asks() || self.finish_waits_on_agent()
    }

    /// After each event: asks a tool's question once the person is free, takes the answer, and
    /// replies to jobs that ran too long.
    pub(in crate::app) fn sync_session_tools(&mut self) {
        self.ask_about_a_tool();
        self.end_slow_jobs();
        self.end_slow_archive_looks();
        self.end_slow_restart_look();
        self.sync_space_closes();
        self.sync_moves();
    }
}

/// A path as a tool's reply gives it.
fn shown(path: &Path) -> String {
    path.display().to_string()
}
