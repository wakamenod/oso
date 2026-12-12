//! `space_new` (ADR 0265): any hosted session makes a space over a repository's main
//! checkout, as the person's `space-new` does, behind what the person does. The repository is
//! looked at as `space_add_repo`'s is, on a thread of its own, and asked about the same way:
//! without asking only as ADR 0135's rules let the caller, for a repository oso knew and trusts;
//! one oso does not trust always asks, and joins restricted. At the person's `y` it is looked
//! at again. The space is made, never entered, marked as the caller's, and its orchestrator
//! started behind, as a session the caller started; the call's reply waits for that start.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk.

use std::time::Instant;

use serde_json::{Value, json};

use super::super::super::App;
use super::super::hosting::{Begin, Then};
use super::add_repo::{AddLook, Stage, refusal_key};
use super::asks::{Plan, Words};
use super::question::details;
use super::{Caller, Pending, shown};
use crate::channel::Connection;
use crate::channel::protocol::sessions::Call;
use crate::sessions::identity::{Origin, SessionId};
use crate::sessions::spaces::duplicates;
use crate::sessions::spaces::edit::Naming;
use crate::sessions::spaces::issue::{self, Issue};
use crate::sessions::spaces::stored::slug as stored_slug;
use crate::sessions::spaces::stored::{
    MAX_MADE_BY, MadeBy, clean_description, clean_display, cut_bytes, fallback_names, is_plain,
    now_ms,
};
use crate::sessions::spaces::{Member, SpaceId};
use crate::sessions::tools::space_new::{self as made, DETAILS, Room};
use crate::sessions::tools::{self as rules, Refusal, Tool};
use crate::sessions::worker::SessionKey;

/// A `space_new` call, before its repository is looked at.
#[derive(Debug)]
pub(in crate::app) struct NewCall {
    caller: SessionKey,
    /// Cleaned, as the space keeps it.
    description: String,
    /// The display name asked for, cleaned.
    name: Option<String>,
    /// The issue, as the space keeps it; empty for none (ADR 0275, section 8).
    issue: String,
    /// Whether a duplicate is asked of the person, not refused.
    duplicate: bool,
}

impl NewCall {
    /// The session that calls.
    pub(super) fn caller(&self) -> SessionKey {
        self.caller
    }
}

/// What the person's `y`, or a space made without asking, makes.
#[derive(Debug)]
pub(in crate::app) struct Making {
    caller: SessionKey,
    caller_id: SessionId,
    caller_name: String,
    description: String,
    name: Option<String>,
    /// The issue, as the space keeps it; empty for none.
    issue: String,
    /// The repository as the first look found it.
    member: Member,
    /// How its orchestrator starts: on the person's `y`, or without asking.
    origin: Origin,
}

impl Making {
    /// The session that called.
    pub(super) fn caller(&self) -> SessionKey {
        self.caller
    }

    /// The repository as the first look found it.
    pub(super) fn member(&self) -> &Member {
        &self.member
    }

    /// Its orchestrator starts as `origin` says.
    pub(super) fn started_as(&mut self, origin: Origin) {
        self.origin = origin;
    }
}

/// A space an agent made whose orchestrator has not started yet: how it starts, and the call
/// whose reply waits for that start while its connection stays.
#[derive(Debug)]
pub(in crate::app) struct AgentMade {
    pending: Option<Pending>,
    origin: Origin,
    parent: SessionId,
}

impl AgentMade {
    /// Its call's connection went, as `gone` says: the space and its orchestrator's start go
    /// on, answering no one.
    pub(in crate::app) fn drop_call_if(&mut self, gone: impl Fn(Connection) -> bool) {
        if self.pending.as_ref().is_some_and(|p| gone(p.connection)) {
            self.pending = None;
        }
    }

    /// The orchestrator's start, as the caller's: its parent and origin, behind what the person
    /// does (ADR 0144); and what follows it, the call's reply if it waits.
    pub(in crate::app) fn begin(self, begin: &mut Begin, space: SpaceId) -> Then {
        begin.origin = self.origin;
        begin.parent = Some(self.parent);
        begin.behind = true;
        match self.pending {
            Some(pending) => Then::MadeOrchestrator { space, pending },
            None => Then::Orchestrator(space),
        }
    }

    /// The orchestrator did not start, for `why`: its call hears so.
    pub(in crate::app) fn fail(self, why: &str) {
        if let Some(pending) = self.pending {
            pending.answer(Err(format!(
                "the space was made; its orchestrator did not start: {why}; the person starts it \
                 with space-orchestrator-start"
            )));
        }
    }
}

impl App {
    /// `space_new` from `caller`: its repository is looked at before the person is asked.
    pub(super) fn tool_space_new(
        &mut self,
        pending: Pending,
        tool: &Tool,
        caller: &Caller,
        call: Call,
    ) {
        let Call::SpaceNew {
            description,
            repo,
            name,
            issue,
            duplicate,
        } = call
        else {
            return pending.answer(Err("not a space_new call".into()));
        };
        if let Err(why) = made::description_ok(&description) {
            return pending.answer(Err(why.into()));
        }
        let name = match name.as_deref().map(clean_display) {
            Some(name) if name.is_empty() => {
                return pending.answer(Err("the name needs a character oso shows".into()));
            }
            name => name,
        };
        // An orchestrator runs in no repository: it names one.
        let own = (!caller.scoped()).then(|| caller.root.clone()).flatten();
        let Some(path) = repo.or(own) else {
            return pending.answer(Err(
                "name the repository's main checkout with repo: your session runs in none".into(),
            ));
        };
        if !path.to_str().is_some_and(|text| text.chars().all(is_plain)) {
            return pending.answer(Err(
                "the path holds a character oso does not take in a repository's path".into(),
            ));
        }
        if let Err(why) = self.may_make(&caller.id) {
            return pending.answer(Err(why));
        }
        if let Err(why) = self.admit_tool(tool, caller, &shown(&path)) {
            return pending.answer(Err(why));
        }
        if self.agent_looks_at(caller.key) {
            return pending.answer(Err(
                "oso is still looking at a repository you named; try again".into(),
            ));
        }
        let call = NewCall {
            caller: caller.key,
            description: clean_description(&description),
            name,
            issue: Issue::parse(issue.as_deref().unwrap_or_default()).stored(),
            duplicate,
        };
        let stage = Stage::NewFirst(Box::new(call));
        self.check_repository_for_agent(AddLook::new(pending, path, stage));
    }

    /// Whether `caller` may make one more space now, by the limits (Q4).
    fn may_make(&self, caller: &SessionId) -> Result<(), String> {
        let spaces = self.watch.spaces();
        made::makeable(Room {
            open_made: spaces.open_made_by_agents(),
            wait: (self.hosting.tools.guard.spaces).wait(caller, Instant::now()),
            full: spaces.full(),
        })
    }

    /// The first look found repository `member` for `call`, `known` when oso knew it when the
    /// call came: the person is asked, or the space is made without asking as ADR 0135's rules
    /// let it, only for a known repository oso trusts (Q2, Q5).
    pub(super) fn ask_to_make(
        &mut self,
        pending: Pending,
        call: NewCall,
        member: Member,
        known: bool,
    ) {
        let Some(caller) = (self.hosting.table.get(call.caller)).map(|s| self.caller_of(s)) else {
            return pending.answer(Err("your session is gone".into()));
        };
        if let Err(why) = self.may_make(&caller.id) {
            return pending.answer(Err(why));
        }
        let refusal = refusal_key(&member);
        let now = Instant::now();
        if (self.hosting.tools.guard).was_refused(&caller.id, pending.tool, &refusal, now) {
            return pending.answer(Err(Refusal::Person.why()));
        }
        let target = shown(&member.root);
        let trusted = self.trusts(&member);
        let (slug, display) = fallback_names(
            call.name.as_deref().unwrap_or(&call.description),
            &member.name(),
        );
        let called = call.name.clone().unwrap_or(display);
        let number = Issue::parse(&call.issue).number();
        let called = issue::display_with(&called, number);
        // A duplicate is refused, or with `duplicate` always asked (ADR 0275, Q7-6).
        let base = issue::slug_with(&stored_slug(&slug), number);
        let twin = self.watch.spaces().duplicate_of(&call.issue, &base, None);
        if let Some(twin) = &twin
            && !call.duplicate
        {
            return pending.answer(Err(duplicates::refusal(twin)));
        }
        let mut label = made::new_space_question(&caller.name, &called, &target, trusted);
        if let Some(twin) = &twin {
            label.push_str(&duplicates::in_question(twin));
        }
        let said = made::new_space_said(&caller.name, &called, &target, true);
        // `?` shows the whole description and path, which the question names or cuts.
        let whole = rules::quoted_within(&target, usize::MAX);
        let linked = match call.issue.as_str() {
            "" => String::new(),
            issue => format!(
                "The issue, this session's: {}\n\n",
                rules::quoted_within(issue, usize::MAX)
            ),
        };
        let more = format!(
            "The description, this session's words:\n\n{}\n\nThe repository: {whole}\n\n{linked}{DETAILS}",
            call.description
        );
        let words = Words(label.clone(), details(&caller.name, &label, &more), said);
        let making = Making {
            caller: caller.key,
            caller_id: caller.id.clone(),
            caller_name: caller.name.clone(),
            description: call.description,
            name: call.name,
            issue: call.issue,
            member,
            origin: Origin::Answered,
        };
        let plan = Plan::NewSpace(Box::new(making));
        let unasked = trusted && known && twin.is_none();
        self.ask_or_start(pending, &caller, (refusal, unasked), words, plan);
    }

    /// The person's `y`, or a space made without asking: without asking it is made now, as
    /// the first look found its repository; after a `y` the repository is looked at again
    /// first, and must be the same.
    pub(super) fn carry_out_new_space(&mut self, pending: Pending, making: Making) {
        if pending.unasked {
            return self.make_space_for_agent(pending, making);
        }
        let path = making.member.root.clone();
        let stage = Stage::NewAgain(Box::new(making));
        self.check_repository_for_agent(AddLook::new(pending, path, stage));
    }

    /// Makes `making`'s space, behind what the person does, marked as the caller's, and starts
    /// its orchestrator once its directory is made; the call's reply waits for that start.
    pub(super) fn make_space_for_agent(&mut self, pending: Pending, making: Making) {
        // The limits again, as another call may have made a space since this one was asked.
        if let Err(why) = self.may_make(&making.caller_id) {
            return pending.answer(Err(why));
        }
        let Making {
            caller_id,
            caller_name,
            description,
            name,
            issue,
            member,
            origin,
            ..
        } = making;
        // ADR 0159's fallback names, never a naming run: an agent's text starts no other claude.
        let (slug, display) =
            fallback_names(name.as_deref().unwrap_or(&description), &member.name());
        let naming = Naming {
            description,
            display: name.unwrap_or(display),
            slug,
            issue,
        };
        let path = shown(&member.root);
        let taken = self.session_name_taken();
        let spaces = self.watch.spaces_mut();
        let Some(at) = spaces.new_space(&naming, member, now_ms(), &taken) else {
            return pending.answer(Err("oso has no id for a new space yet; try again".into()));
        };
        let kept: String = caller_name.chars().filter(|&c| is_plain(c)).collect();
        let made_by = MadeBy {
            name: cut_bytes(&kept, MAX_MADE_BY).to_owned(),
            id: caller_id.clone(),
        };
        spaces.set_made_by(at, made_by);
        let Some(id) = spaces.stored(at).map(|stored| stored.id.clone()) else {
            return pending.answer(Err("the space went as it was made".into()));
        };
        (self.hosting.tools.guard.spaces).made(&caller_id, Instant::now());
        let unasked = pending.unasked;
        let tool = pending.tool;
        let waits = AgentMade {
            pending: Some(pending),
            origin,
            parent: caller_id,
        };
        self.hosting.spaces.agent_made.insert(id.clone(), waits);
        self.read_issue_remote(&id);
        let said = made::new_space_said(&caller_name, &self.space_label(at), &path, unasked);
        self.editor.message(format!("Agent: {said}"));
        self.agent_log(&format!("{tool}: made"));
        self.make_space_directory(at, false, true);
        self.sessions_touched();
        self.request_redraw();
    }

    /// What `space_new`'s reply adds once the orchestrator `key` started: the space, the name
    /// it answers to, and its repository's trust.
    pub(super) fn made_space_reply(&self, key: SessionKey, reply: &mut Value) {
        let Some(session) = self.hosting.table.get(key) else {
            return;
        };
        let spaces = self.watch.spaces();
        let at = (session.space.as_ref()).and_then(|space| spaces.find(space));
        let Some(stored) = at.and_then(|at| spaces.stored(at)) else {
            return;
        };
        let orchestrator = self.messaging_name(session);
        let repository = stored.members.first();
        let trusted = repository.is_some_and(|member| self.trusts(member));
        reply["space"] = json!(stored.name);
        reply["display_name"] = json!(crate::sessions::spaces::orchestrator::plain(stored.label()));
        reply["orchestrator"] = json!(orchestrator);
        reply["repository"] = json!({
            "path": repository.map(|member| shown(&member.root)),
            "trusted": trusted,
        });
        let note = made::made_note(&orchestrator, trusted);
        reply["note"] = match reply.get("note").and_then(Value::as_str) {
            Some(before) => json!(format!("{note} The orchestrator {before}.")),
            None => json!(note),
        };
    }
}
