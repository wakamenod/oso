//! The permission requests of native sessions, from their coming to their answer (ADR 0165,
//! step 2; ADR 0195): each comes on its session's own stream, waits until its call is found
//! there, is shown, a call in its session's conversation (ADR 0182), questions there too one at
//! a time, and a plan by a block too (ADR 0353), and is answered there.
//!
//! Must not depend on: threads, processes, the editor or the UI; the app finds the calls, shows
//! them and writes the answers.
//!
//! - At most [`MAX_PER_SESSION`] requests wait for each session, as a turn's calls are asked
//!   together; one more is refused, so the queue stays as long as the sessions are many.
//! - Claude Code asks about a call once: a request for a call that waits already, or that was
//!   answered lately, is refused ([`Ask::once`]). opencode asks as often as a call needs it, a
//!   script about each call it makes: there a request is known by its own id alone (ADR 0341).
//! - The CLI's id of a request is answered once, by the process that gave it: given twice, the
//!   request it named closes and the id is denied once; given again after, it is not answered
//!   (ADR 0195). The ids given are kept within [`MAX_GIVEN`]. A cancel of an id takes its
//!   request out unanswered.
//! - A request whose call has not shown within [`FIND_WITHIN`] is denied unasked, and so is one
//!   whose call stopped waiting, as it got its result, before it was asked. One shown whose call
//!   got its result leaves too, as the CLI stopped waiting for the person's answer.
//! - Each request taken gets an id of oso's own, [`RequestId`], by which a space's orchestrator
//!   names the one it answers (ADR 0186): never the call's own id, which the session chose.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::plan::Approving;
use super::render::Rendered;
use super::request::questions::{self, Asking, Unasked};
use super::request::reading::{Reading, View};
use super::request::{Block, COMPARE_WITHIN, Request, Subagent};
use crate::channel::protocol::permission::Call;
use crate::sessions::driver::event::ask::{About, Acts, Row};
use crate::sessions::driver::event::call::Kind;
use crate::sessions::worker::SessionKey;

/// How long a request waits for its call to show in its session's stream: the CLI writes the
/// call's message before it asks, as measured (ADR 0165, step 2).
pub const FIND_WITHIN: Duration = Duration::from_secs(2);

/// How many answered calls are kept, so that a request for one again is refused.
const MAX_ANSWERED: usize = 64;

/// The most requests that wait for one session.
pub const MAX_PER_SESSION: usize = 16;

/// The most ids given that are kept, so that one given again is not answered twice.
pub const MAX_GIVEN: usize = 1024;

/// The process of a native session that asked: its id, while its stream holds it unreaped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Process(pub u32);

/// The requests not answered yet, and the calls answered lately.
#[derive(Debug, Default)]
pub struct Asks {
    waiting: VecDeque<Ask>,
    answered: VecDeque<Answered>,
    /// The CLI's ids given lately, with the process that gave each.
    given: VecDeque<(Process, String)>,
    /// The last [`RequestId`] given.
    last_id: u64,
}

/// Who answered a request (ADR 0186).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answerer {
    Person,
    /// The space's orchestrator, standing in for the person.
    StandIn,
}

/// A request answered lately: its session, its call, its id and who answered it.
#[derive(Debug)]
struct Answered {
    key: SessionKey,
    call: String,
    id: RequestId,
    by: Answerer,
}

/// oso's id of a request, counted up for each taken from where the app starts them, `r1` the
/// first by default (ADR 0186). The default,
/// `r0`, is a request's until it is taken, and names none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RequestId(u64);

impl RequestId {
    /// The id `text` writes, as [`RequestId`]'s `Display` writes it: `r` and a number with no
    /// sign or leading zero.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('r')?;
        let plain = !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && (digits == "0" || !digits.starts_with('0'));
        plain.then(|| digits.parse().ok().map(Self)).flatten()
    }
}

impl std::fmt::Display for RequestId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "r{}", self.0)
    }
}

/// What is made of a request off the UI thread as it came: a call's block, or its questions' block,
/// a plan's block, or why its questions are not asked; nothing of a plan that could not be read.
#[derive(Debug, Default)]
pub enum Made {
    #[default]
    Nothing,
    Call(Box<Block>),
    Questions(Box<Asking>),
    Plan(Box<Approving>),
    /// Its questions are denied unasked, for this.
    Unasked(Unasked),
}

impl Made {
    /// What a request about a call of `tool` shows, which asks what `about` says: a call's block,
    /// questions' block or why they are not asked, or a plan's block. Made off the UI thread, by
    /// whichever route the request came, as a change is compared for a call until a deadline, and a
    /// question's input and a plan may each be 64 KiB.
    pub fn of(tool: &str, about: &About) -> Self {
        match about {
            About::Questions(asked) => match asked.clone().and_then(questions::made) {
                Ok((picks, block)) => Self::Questions(Box::new(Asking::new(picks, block))),
                Err(why) => Self::Unasked(why),
            },
            About::Call { kind, parts } => {
                let deadline = Instant::now() + COMPARE_WITHIN;
                let block = Block::of_call(tool, *kind, parts.as_deref(), deadline);
                Self::Call(Box::new(block))
            }
            About::Ungiven(kind) => Self::Call(Box::new(Block::ungiven(tool, *kind))),
            About::Plan(None) => Self::Nothing,
            About::Plan(Some(plan)) => {
                Self::Plan(Box::new(Approving::new(plan, super::rows::UNSHOWN_WIDTH)))
            }
        }
    }
}

/// One request.
#[derive(Debug)]
pub struct Ask {
    /// oso's id of it, given as it is taken.
    pub id: RequestId,
    /// The CLI's id of it, which its answer names (ADR 0195).
    pub request_id: String,
    pub from: Process,
    pub key: SessionKey,
    pub call: Call,
    /// What its tool does, in oso's words: whether it asks questions, to approve a plan or to run a
    /// call.
    pub kind: Kind,
    /// What the call acts on, as its driver read it; none where `call` has no input.
    pub acts: Option<Box<Acts>>,
    /// How it is told that the call's row shows what the request asks.
    pub row: Row,
    /// The task of the subagent that made the call, where the request itself says it.
    pub task: Option<String>,
    /// The call's input whole, which an allow gives back.
    pub input: Value,
    /// The CLI marks it as needing the person (`requires_user_interaction`): no stand-in
    /// answers it (ADR 0195, Q5 (a)).
    pub person_only: bool,
    /// Its agent asks about a call once, so that another request for the same call is refused.
    pub once: bool,
    pub came: Instant,
    /// Its block or blocks, until it is asked.
    pub made: Made,
    /// What the person is asked, once the call was found.
    pub asked: Option<Form>,
    /// When it was shown, once it was.
    pub shown: Option<Instant>,
}

/// What the person is asked: one form for one request. What answers one never answers another, so each
/// place that tells them apart names all three.
#[derive(Debug)]
pub enum Form {
    /// A call, by its block in the conversation and its line.
    Request(Box<Request>),
    /// A call's questions, by the block of all of them, its line, and the float they are answered
    /// in (ADR 0310).
    Questions(Box<Asking>),
    /// A plan, by its block in the conversation and its line (ADR 0353).
    Plan(Box<Approving>),
}

/// What a request shows in the conversation, whatever it asks: to draw it and to say what of it was
/// read, and never to answer by.
#[derive(Debug, Clone, Copy)]
pub struct InBlock<'a> {
    pub block: &'a Block,
    /// Its text under its title.
    pub body: &'a Rendered,
    pub reading: &'a Reading,
}

impl Request {
    fn in_block(&self) -> InBlock<'_> {
        InBlock {
            block: &self.block,
            body: self.block.body(),
            reading: &self.reading,
        }
    }
}

impl Form {
    fn in_block(&self) -> InBlock<'_> {
        match self {
            Self::Request(request) => request.in_block(),
            Self::Questions(asking) => asking.request().in_block(),
            Self::Plan(plan) => InBlock {
                block: plan.block(),
                body: plan.plan().text(),
                reading: plan.plan().reading(),
            },
        }
    }
}

impl Ask {
    /// What it shows in the conversation, once its call was found.
    pub fn in_block(&self) -> Option<InBlock<'_>> {
        self.asked.as_ref().map(Form::in_block)
    }

    /// As [`Reading::look`], at what it shows.
    pub fn look(&mut self, view: &View, presented: bool) -> bool {
        match &mut self.asked {
            Some(Form::Request(request)) => request.reading.look(view, presented),
            Some(Form::Questions(asking)) => asking.request_mut().reading.look(view, presented),
            Some(Form::Plan(plan)) => plan.plan_mut().look(view, presented),
            None => false,
        }
    }

    /// The call it asks to allow, if it asks that: never questions or a plan.
    pub fn to_allow(&self) -> Option<&Request> {
        match self.asked.as_ref()? {
            Form::Request(request) => Some(request),
            Form::Questions(_) | Form::Plan(_) => None,
        }
    }

    /// The plan it asks to approve, if it asks that.
    pub fn plan(&self) -> Option<&Approving> {
        match self.asked.as_ref()? {
            Form::Plan(plan) => Some(plan),
            Form::Request(_) | Form::Questions(_) => None,
        }
    }

    pub fn plan_mut(&mut self) -> Option<&mut Approving> {
        match self.asked.as_mut()? {
            Form::Plan(plan) => Some(plan),
            Form::Request(_) | Form::Questions(_) => None,
        }
    }

    /// Its questions, if it asks some in the conversation.
    pub fn asking(&self) -> Option<&Asking> {
        match self.asked.as_ref()? {
            Form::Questions(asking) => Some(asking),
            Form::Request(_) | Form::Plan(_) => None,
        }
    }

    pub fn asking_mut(&mut self) -> Option<&mut Asking> {
        match self.asked.as_mut()? {
            Form::Questions(asking) => Some(asking),
            Form::Request(_) | Form::Plan(_) => None,
        }
    }
}

/// What the app finds of a request's call.
#[derive(Debug)]
pub enum Look {
    /// It waits in the stream, and says what the request says: what was made of it shows it, as this
    /// subagent's, if one made the call.
    Made(Option<Subagent>),
    /// It still waits, and was found before.
    Waits,
    /// No call of that id and tool waits in the stream.
    NotWaiting,
    /// It waits, but the request's input says something else.
    Differs,
    /// It waits, but what the request asks cannot be read, as a plan that is no text.
    Unreadable,
    /// The session is gone.
    Gone,
}

/// Why a request is refused as it comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// [`MAX_PER_SESSION`] of its session's wait already.
    Many,
    /// Its call waits already, or was answered lately.
    Again,
}

/// What became of a request the CLI gave, as [`Asks::take`] took it.
#[derive(Debug)]
pub enum Given {
    /// It waits.
    Taken,
    /// It is refused, for this; it is given back, to be denied.
    Refused(Refused, Box<Ask>),
    /// Its id was given before by its process, to the request given back, which leaves: it is
    /// denied once.
    Twice(Box<Ask>),
    /// Its id was given before and answered: nothing more is written.
    Seen,
}

/// Why a request is denied unasked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denied {
    NotFound,
    NoLonger,
    Differs,
    Unreadable,
    /// Its questions cannot be asked, for this.
    Unasked(Unasked),
    Gone,
}

/// What [`Asks::look`] came to for a request.
#[derive(Debug)]
pub enum Outcome {
    /// The call of a request of this session was found: it waits for the person now.
    Found(SessionKey),
    /// The request is denied unasked; whether it had been found.
    Denied(Box<Ask>, Denied, bool),
}

impl Asks {
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Why `ask` is refused, if it is: its call was asked about, where that is done once, or
    /// [`MAX_PER_SESSION`] of its session's wait.
    pub fn refuses(&self, ask: &Ask) -> Option<Refused> {
        let (key, id) = (ask.key, &ask.call.tool_use_id);
        if ask.once
            && (self.of(key).any(|a| a.call.tool_use_id == *id) || self.answered_lately(key, id))
        {
            return Some(Refused::Again);
        }
        (self.count_waiting(key) >= MAX_PER_SESSION).then_some(Refused::Many)
    }

    /// Whether the person is or will be asked about session `key`'s call `id`: a request for it was
    /// found, and waits.
    pub fn asks_about(&self, key: SessionKey, id: &str) -> bool {
        (self.of(key)).any(|ask| ask.asked.is_some() && ask.call.tool_use_id == id)
    }

    /// How many of session `key`'s requests wait, found or not.
    pub fn count_waiting(&self, key: SessionKey) -> usize {
        self.waiting.iter().filter(|ask| ask.key == key).count()
    }

    /// Notes that process `from` gave the id `request_id`: whether it is the first time, as far
    /// as the last [`MAX_GIVEN`] go.
    pub fn given(&mut self, from: Process, request_id: &str) -> bool {
        if (self.given.iter()).any(|(by, id)| *by == from && id == request_id) {
            return false;
        }
        if self.given.len() == MAX_GIVEN {
            self.given.pop_front();
        }
        self.given.push_back((from, request_id.to_owned()));
        true
    }

    /// How many ids given are kept.
    #[cfg(test)]
    pub fn given_count(&self) -> usize {
        self.given.len()
    }

    /// Takes `ask`, as the CLI gave it: it waits, or is refused, or its id was given before.
    pub fn take(&mut self, ask: Ask) -> Given {
        if !self.given(ask.from, &ask.request_id) {
            let (from, id) = (ask.from, ask.request_id);
            return match self.cancelled(from, &id) {
                Some(waiting) => Given::Twice(Box::new(waiting)),
                None => Given::Seen,
            };
        }
        if let Some(why) = self.refuses(&ask) {
            return Given::Refused(why, Box::new(ask));
        }
        self.push(ask);
        Given::Taken
    }

    /// The request of process `from` whose id is `request_id`, out of the queue, as the CLI
    /// cancelled it; `None` if none waits.
    pub fn cancelled(&mut self, from: Process, request_id: &str) -> Option<Ask> {
        let at = (self.waiting.iter())
            .position(|ask| ask.from == from && ask.request_id == request_id)?;
        self.waiting.remove(at)
    }

    /// Takes `ask`, which [`Asks::refuses`] does not refuse, with an id of its own.
    pub fn push(&mut self, mut ask: Ask) {
        debug_assert!(self.refuses(&ask).is_none());
        self.last_id += 1;
        ask.id = RequestId(self.last_id);
        self.waiting.push_back(ask);
    }

    /// Counts the ids on from `base`, the next being `base` + 1, unless any was counted
    /// already: ids never go back.
    pub fn ids_after(&mut self, base: u64) {
        if self.last_id == 0 {
            self.last_id = base;
        }
    }

    /// Whether session `key`'s call `tool_use_id` was answered lately, by whomever.
    pub fn answered_lately(&self, key: SessionKey, tool_use_id: &str) -> bool {
        (self.answered.iter()).any(|answered| answered.key == key && answered.call == tool_use_id)
    }

    /// Who answered session `key`'s request `id` lately, if anyone did.
    pub fn answered_by(&self, key: SessionKey, id: RequestId) -> Option<Answerer> {
        (self.answered.iter())
            .find(|answered| answered.key == key && answered.id == id)
            .map(|answered| answered.by)
    }

    /// When the first request whose call has not shown is denied, if one waits.
    pub fn deadline(&self) -> Option<Instant> {
        (self.waiting.iter())
            .filter(|ask| ask.asked.is_none())
            .map(|ask| ask.came + FIND_WITHIN)
            .min()
    }

    /// Looks for each request's call with `find`, as of `now`: a found call's request waits for
    /// the person, and one denied leaves the queue, a shown one among them whose call no longer
    /// waits.
    pub fn look(&mut self, now: Instant, mut find: impl FnMut(&Ask) -> Look) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        let mut kept = VecDeque::with_capacity(self.waiting.len());
        for mut ask in self.waiting.drain(..) {
            // A shown one waits for the person only, while its call waits: one that got its
            // result, as the CLI stopped waiting for the bridge, or whose session went, leaves.
            if ask.shown.is_some() {
                match find(&ask) {
                    Look::NotWaiting => {
                        outcomes.push(Outcome::Denied(Box::new(ask), Denied::NoLonger, true));
                    }
                    Look::Gone => outcomes.push(Outcome::Denied(Box::new(ask), Denied::Gone, true)),
                    _ => kept.push_back(ask),
                }
                continue;
            }
            let found = ask.asked.is_some();
            let denied = match find(&ask) {
                Look::Made(subagent) if !found => match std::mem::take(&mut ask.made) {
                    Made::Call(block) => {
                        let block = match subagent {
                            Some(subagent) => Box::new(block.of_subagent(&subagent)),
                            None => block,
                        };
                        ask.asked = Some(Form::Request(Box::new(Request::new(*block))));
                        outcomes.push(Outcome::Found(ask.key));
                        None
                    }
                    Made::Questions(asking) => {
                        ask.asked = Some(Form::Questions(asking));
                        outcomes.push(Outcome::Found(ask.key));
                        None
                    }
                    Made::Plan(plan) => {
                        ask.asked = Some(Form::Plan(plan));
                        outcomes.push(Outcome::Found(ask.key));
                        None
                    }
                    Made::Unasked(why) => Some(Denied::Unasked(why)),
                    Made::Nothing => Some(Denied::Unreadable),
                },
                Look::Made(_) | Look::Waits => None,
                Look::NotWaiting if found => Some(Denied::NoLonger),
                Look::NotWaiting if now.saturating_duration_since(ask.came) >= FIND_WITHIN => {
                    Some(Denied::NotFound)
                }
                Look::NotWaiting => None,
                Look::Differs => Some(Denied::Differs),
                Look::Unreadable => Some(Denied::Unreadable),
                Look::Gone => Some(Denied::Gone),
            };
            match denied {
                Some(why) => outcomes.push(Outcome::Denied(Box::new(ask), why, found)),
                None => kept.push_back(ask),
            }
        }
        self.waiting = kept;
        outcomes
    }

    /// The requests found that are not shown yet: a session's first waiting request
    /// alone, once found, as they are shown one at a time and in turn, though the session may
    /// ask several at once (a turn's calls asked together). A later one waits
    /// until the one before it is answered.
    pub fn unshown(&mut self) -> impl Iterator<Item = &mut Ask> {
        let mut first: Vec<SessionKey> = Vec::new();
        (self.waiting.iter_mut()).filter(move |ask| {
            if first.contains(&ask.key) {
                return false;
            }
            first.push(ask.key);
            ask.asked.is_some() && ask.shown.is_none()
        })
    }

    /// How many of session `key`'s requests wait for the person, the shown one the first.
    pub fn count(&self, key: SessionKey) -> usize {
        self.asked().filter(|(asked, _)| *asked == key).count()
    }

    /// The sessions and calls of the requests found, which wait for the person.
    pub fn asked(&self) -> impl Iterator<Item = (SessionKey, &str)> {
        (self.waiting.iter())
            .filter(|ask| ask.asked.is_some())
            .map(|ask| (ask.key, ask.call.tool_use_id.as_str()))
    }

    /// The plans found, which wait for the person: the session, the call, and how many lines each has.
    pub fn plans(&self) -> impl Iterator<Item = (SessionKey, String, usize)> {
        (self.waiting.iter()).filter_map(|ask| {
            let lines = ask.plan()?.lines();
            Some((ask.key, ask.call.tool_use_id.clone(), lines))
        })
    }

    /// Session `key`'s requests that wait, the oldest first.
    pub fn of(&self, key: SessionKey) -> impl Iterator<Item = &Ask> {
        (self.waiting.iter()).filter(move |ask| ask.key == key)
    }

    /// Session `key`'s request that is shown, if one is.
    pub fn shown(&self, key: SessionKey) -> Option<&Ask> {
        (self.waiting.iter()).find(|ask| ask.key == key && ask.shown.is_some())
    }

    /// Whether any session's request is shown.
    pub fn any_shown(&self) -> bool {
        self.waiting.iter().any(|ask| ask.shown.is_some())
    }

    /// As [`Asks::shown`], to change it.
    pub fn shown_mut(&mut self, key: SessionKey) -> Option<&mut Ask> {
        (self.waiting.iter_mut()).find(|ask| ask.key == key && ask.shown.is_some())
    }

    /// Session `key`'s request that is shown, answered `by`: out of the queue, and its call
    /// kept as answered.
    pub fn take_shown(&mut self, key: SessionKey, by: Answerer) -> Option<Ask> {
        let index = (self.waiting.iter()).position(|ask| ask.key == key && ask.shown.is_some())?;
        let ask = self.waiting.remove(index)?;
        if self.answered.len() == MAX_ANSWERED {
            self.answered.pop_front();
        }
        (self.answered).push_back(Answered {
            key: ask.key,
            call: ask.call.tool_use_id.clone(),
            id: ask.id,
            by,
        });
        Some(ask)
    }

    /// Takes the requests `gone` says are gone out of the queue.
    pub fn remove_where(&mut self, gone: impl Fn(&Ask) -> bool) -> Vec<Ask> {
        if !self.waiting.iter().any(&gone) {
            return Vec::new();
        }
        let (removed, kept): (VecDeque<_>, VecDeque<_>) =
            self.waiting.drain(..).partition(|ask| gone(ask));
        self.waiting = kept;
        removed.into()
    }
}

#[cfg(test)]
pub(crate) mod tests;
