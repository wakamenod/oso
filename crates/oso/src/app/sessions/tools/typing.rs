//! A session tool's call as it comes, and those that wait for the person to stop typing (ADR 0085, as
//! amended). A tool that changes something
//! with no question of oso's runs only while the person does not type. Its agent may ask them first by a
//! card of its own, as opencode does of every tool of oso's: the key that allows it is typing, so each such
//! call came within its second and was refused, and each new try asked again.
//!
//! Must not depend on: what a call does; `App::session_tool_now` carries it out.
//!
//! - **The second after a key (`PERSON_TYPING`) holds in full:** a key typed meanwhile begins the
//!   second again. Past [`TYPING_WITHIN`] since it came, the call runs into the refusal it had before.
//! - **Only typing is waited out.** Anything else that holds the channel, as a prompt, a float or a macro,
//!   refuses the call at once, also when it comes while the call waits.
//! - **A call is dropped** with its connection, which its agent closes as it cancels the call, and as the
//!   person stops its session's turn or its session ends: nothing of it runs.
//! - No thread waits on the UI's: the loop is woken when the second is over, and looks after each event.

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use oso_core::command::Reach;

use crate::app::App;
use crate::channel::protocol::sessions::{Call, TYPING_WITHIN};
use crate::channel::{Connection, Reply};
use crate::sessions::tools::{self as rules, Asks, Tool};
use crate::sessions::worker::SessionKey;

/// What a call is answered whose turn the person stopped while it waited.
const STOPPED: &str = "the person stopped the turn: nothing was done";

/// A call that waits.
#[derive(Debug)]
struct Waiting<T> {
    key: SessionKey,
    connection: Connection,
    call: T,
    /// When it waits no more.
    until: Instant,
}

/// The calls that wait, in the order they came.
#[derive(Debug)]
pub(super) struct Holding<T> {
    calls: Vec<Waiting<T>>,
    /// When the loop is woken next for them.
    wake_at: Option<Instant>,
}

pub(super) type Held = Holding<(Call, Sender<Reply>)>;

impl<T> Default for Holding<T> {
    fn default() -> Self {
        Self {
            calls: Vec::new(),
            wake_at: None,
        }
    }
}

impl<T> Holding<T> {
    fn hold(&mut self, (key, connection): (SessionKey, Connection), call: T, now: Instant) {
        self.calls.push(Waiting {
            key,
            connection,
            call,
            until: now + TYPING_WITHIN,
        });
    }

    /// Those that wait no more at `now`, while the person's typing goes on for `left` or is over: all once
    /// it is, else those whose time is up.
    fn free(&mut self, left: Option<Duration>, now: Instant) -> Vec<Waiting<T>> {
        let over = |waiting: &mut Waiting<T>| left.is_none() || waiting.until <= now;
        self.calls.extract_if(.., over).collect()
    }

    /// How long until the loop is to be woken, if something waits and no wake before then is on its way:
    /// as the typing is over, in `left`, or a call's time is up.
    fn wake(&mut self, left: Duration, now: Instant) -> Option<Duration> {
        let first = self.calls.iter().map(|waiting| waiting.until).min()?;
        let at = first.min(now + left);
        if self.wake_at.is_some_and(|wake| now < wake && wake <= at) {
            return None;
        }
        self.wake_at = Some(at);
        Some(at.saturating_duration_since(now))
    }

    /// Drops the calls of each connection that is `gone`: they get no reply.
    pub(super) fn drop_of(&mut self, gone: impl Fn(Connection) -> bool) {
        self.calls.retain(|waiting| !gone(waiting.connection));
    }

    /// Takes out session `key`'s.
    fn take_of(&mut self, key: SessionKey) -> Vec<Waiting<T>> {
        self.calls
            .extract_if(.., |waiting| waiting.key == key)
            .collect()
    }
}

/// Whether `tool` may change something with no question of oso's, which the person's typing holds: it waits
/// that out. An archive of a stopped session asks nothing either (ADR 0179).
fn waits_for_typing(tool: &Tool) -> bool {
    // What tells the person something takes nothing from them (ADR 0393).
    (matches!((tool.reach, tool.asks), (Reach::Change, Asks::No)) && tool.name != "tell_person")
        || tool.name == "session_archive"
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
        if let Some(caller) = &caller
            && waits_for_typing(&tool)
            && self.agent_waits_for_typing().is_some()
        {
            return self.hold_for_typing(caller.key, connection, call, reply);
        }
        self.session_tool_now((connection, call, reply), tool, caller);
    }

    /// Keeps session `key`'s `call` until the person stops typing.
    pub(super) fn hold_for_typing(
        &mut self,
        key: SessionKey,
        connection: Connection,
        call: Call,
        reply: Sender<Reply>,
    ) {
        let now = Instant::now();
        let held = &mut self.hosting.tools.typing;
        held.hold((key, connection), (call, reply), now);
        self.wake_after_typing(now);
    }

    /// After each event: carries out the calls that waited for the person's typing, once it is over, or
    /// once they waited long enough, which refuses them.
    pub(in crate::app) fn release_calls_after_typing(&mut self) {
        if self.hosting.tools.typing.calls.is_empty() {
            return;
        }
        // One at a time: what a call does may hold the next, as a question does.
        loop {
            let now = Instant::now();
            let left = self.agent_waits_for_typing();
            let mut free = self.hosting.tools.typing.free(left, now).into_iter();
            let Some(waiting) = free.next() else {
                break;
            };
            self.hosting.tools.typing.calls.splice(..0, free);
            self.run_after_typing(waiting);
        }
        self.wake_after_typing(Instant::now());
    }

    fn run_after_typing(&mut self, waiting: Waiting<(Call, Sender<Reply>)>) {
        let (call, reply) = waiting.call;
        if self.leaving.is_under_way() {
            let _ = reply.send(Err("the editor is shutting down".into()));
            return;
        }
        // As it is now: its session may have ended, or another one have its connection.
        let caller = (self.hosting.table.by_connection(waiting.connection))
            .filter(|session| session.key == waiting.key && session.runs())
            .map(|session| self.caller_of(session));
        let (Some(caller), Some(&tool)) = (caller, rules::tool(call.name())) else {
            let _ = reply.send(Err("your session ended: nothing was done".into()));
            return;
        };
        self.gits.by_agent = true;
        self.session_tool_now((waiting.connection, call, reply), tool, Some(caller));
    }

    /// Wakes the loop when the typing is over, once: a key typed since sets the next wake as that one comes.
    fn wake_after_typing(&mut self, now: Instant) {
        let Some(left) = self.agent_waits_for_typing() else {
            return;
        };
        if let Some(after) = self.hosting.tools.typing.wake(left, now) {
            self.wake_after(after);
        }
    }

    /// The person stopped session `key`'s turn: what it called and still waits is not done.
    pub(in crate::app) fn drop_calls_of_a_stopped_turn(&mut self, key: SessionKey) {
        for waiting in self.hosting.tools.typing.take_of(key) {
            let _ = waiting.call.1.send(Err(STOPPED.into()));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Holding, TYPING_WITHIN, rules, waits_for_typing};
    use crate::channel::Connection;

    const LEFT: Duration = Duration::from_millis(400);

    fn of(number: u64) -> (u64, Connection) {
        (number, Connection { run: 1, number })
    }

    fn calls(free: Vec<super::Waiting<&'static str>>) -> Vec<&'static str> {
        free.into_iter().map(|waiting| waiting.call).collect()
    }

    #[test]
    fn a_call_waits_while_the_person_types_and_up_to_its_bound() {
        let now = Instant::now();
        let mut held = Holding::default();
        held.hold(of(1), "report", now);
        held.hold(of(2), "rename", now + LEFT);
        assert!(held.free(Some(LEFT), now).is_empty());
        // Keys go on: each begins the second again, up to the bound.
        let up = now + TYPING_WITHIN;
        assert!(
            held.free(Some(LEFT), up - Duration::from_millis(1))
                .is_empty()
        );
        assert_eq!(calls(held.free(Some(LEFT), up)), ["report"]);
        assert_eq!(calls(held.free(None, up)), ["rename"], "the typing is over");
        assert!(held.free(None, up).is_empty(), "once");
    }

    #[test]
    fn the_loop_is_woken_once_for_each_end_of_the_typing() {
        let now = Instant::now();
        let mut held = Holding::default();
        assert_eq!(held.wake(LEFT, now), None, "nothing waits");
        held.hold(of(1), "report", now);
        assert_eq!(held.wake(LEFT, now), Some(LEFT));
        // A key since: the wake on its way sets the next.
        assert_eq!(held.wake(LEFT * 2, now), None);
        assert_eq!(held.wake(LEFT, now + LEFT), Some(LEFT));
        // Never past the bound.
        let late = now + TYPING_WITHIN - LEFT / 2;
        assert_eq!(held.wake(LEFT, late), Some(LEFT / 2));
    }

    #[test]
    fn a_call_goes_with_its_connection_and_with_its_sessions_turn() {
        let now = Instant::now();
        let mut held = Holding::default();
        held.hold(of(1), "report", now);
        held.hold(of(2), "rename", now);
        held.hold(of(3), "wake", now);
        held.drop_of(|connection| connection.number == 1);
        assert_eq!(calls(held.take_of(2)), ["rename"]);
        assert_eq!(calls(held.free(None, now)), ["wake"]);
    }

    /// As ADR 0085 names them.
    #[test]
    fn the_tools_that_wait_are_those_that_change_something_unasked() {
        let mut names: Vec<_> = (rules::TOOLS.iter())
            .filter(|tool| waits_for_typing(tool))
            .map(|tool| tool.name)
            .collect();
        names.sort_unstable();
        let named = [
            "draft_set",
            "session_answer",
            "session_archive",
            "session_message",
            "session_rename",
            "session_report",
            "session_wake",
            "space_close",
            "space_pull_add",
            "worktree_remove",
        ];
        assert_eq!(names, named);
    }
}
