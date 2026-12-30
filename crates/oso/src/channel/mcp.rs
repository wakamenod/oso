//! `oso mcp` (ADR 0031, ADR 0085): the stdio bridge an agent such as Claude Code starts, which
//! speaks the Model Context Protocol's JSON-RPC on its stdin and stdout and hands each tool
//! call to the agent channel of the oso instance whose channel is on.
//!
//! Must not depend on: `app`, `dispatch` or the editor; the bridge is a client of the channel,
//! like any other, and the person lets each of its connections in.
//!
//! - One request per line of stdin, at most [`MAX_LINE`] bytes, and one response per line of
//!   stdout, escaped as the channel's are. It says what goes wrong on stderr only.
//! - It connects on the first tool call, only to an oso that runs this program, and asks the
//!   channel's `version` first, with the session `OSO_SESSION` names, if it names one
//!   (ADR 0121). A hosted session's bridge connects as `initialize` comes instead, saying it
//!   is early, so that oso refuses at once a claim it does not believe rather than ask while
//!   the agent starts; a call then connects again. A connection that breaks, as when oso
//!   restarts, is made again on the next call, which asks the person again; a hosted session's
//!   bridge also makes it again by itself, as early, once another instance took over
//!   ([`again`]). It looks through every instance's socket
//!   only while it knows none to connect to, and at most once each [`PROBE_EVERY`]: each look
//!   counts toward each instance's connections a minute.
//! - stdin is read on a thread of its own ([`stdin`]): when it ends, or the agent cancels the
//!   call that waits, the connection closes, so that the person's question closes and nothing
//!   the agent gave up on runs later.
//! - JSON-RPC as MCP uses it: ids are strings or numbers, params are objects, there are no
//!   batches, and responses the agent sends are ignored.
//! - Tools: `state`, `text`, `diagnostics` (ADR 0138, step 11), `outline` (ADR 0350),
//!   `commands`, `look`, `change`, `open` and `cancel` (ADR 0093). A native session's MCP configuration gives `--claim`
//!   (ADR 0195): the bridge connects to the sessions' socket as `initialize` comes, where the
//!   person is never asked about the connection, to claim the session's slots, and lists no
//!   permission tool, as the session's requests come on its own stream. `--permission`, which
//!   adds `permission`, the session's `--permission-prompt-tool` before ADR 0195 (ADR 0165,
//!   step 2), goes with its code in ADR 0195's S3.
//!   Looking and changing are
//!   separate tools, so that the agent's own permission rules can allow one and ask for the
//!   other.
//! - Once the person agreed that this bridge's session moves into a space, the bridge stops
//!   its own parent after that session's turn has ended (`moving`, ADR 0151, step 2).

use std::io::{self, Write};
use std::sync::Arc;
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

mod follows;
pub(super) use follows::follower;
pub use follows::write_follows;
use serde_json::{Map, Value, json};

use super::protocol::PROTOCOL_VERSION;
use super::wire::{MAX_ID, MAX_LINE, escape_unsafe, short};

/// The protocol versions of MCP this bridge speaks, the newest first. 2025-03-26 is not one:
/// it requires taking batches, which this bridge does not.
const MCP_VERSIONS: [&str; 2] = ["2025-06-18", "2024-11-05"];

/// How long the bridge waits before it looks through every instance's socket again.
const PROBE_EVERY: Duration = Duration::from_secs(5);

/// What the bridge tells the agent about itself when it starts.
const INSTRUCTIONS: &str = "Drives the person's oso editor through its agent channel. The person turns the channel on with M-x agent-channel-start and lets each connection in; until then, tool calls fail and say so. A refusal that says the person is busy means: wait, and try again. A change that waits for the person can be taken back with cancel. A call answered 'outcome unknown' may have run: look at the state before calling it again; one answered 'not executed' did not run. Commands that need a person at the keyboard are never run. Inside a session oso hosts, start parallel work with start_worktree_session, never with EnterWorktree, git worktree add or claude in a shell: oso shows the person every session and worktree it hosts and checks each one, and work started around it escapes both. A tool the person refused, or that oso refused, is a decision, not an obstacle: do not reach the same effect another way, such as git worktree add or remove --force, claude in a shell, or git push; tell the person instead. A session makes at most 30 session tool calls that ask or change a minute; past that, a call says how long to wait: wait that long, then try again, and do not reach its effect another way meanwhile. A space's orchestrator is woken by oso when a worker's turn ends, with a short note of oso's own, never the worker's words; session_wake chooses which ends wake it.";

/// A connection to the channel.
trait Link {
    /// Sends `method` with `params`, and waits for the reply.
    fn call(&mut self, method: &str, params: Value) -> Result<Value, Failed>;

    /// What closes the connection from another thread, so that a call waiting on it ends.
    fn closer(&self) -> Option<Box<dyn Fn() + Send>> {
        None
    }

    /// Calls `told`, on another thread, once oso ends the connection: not when this side does.
    /// Returns whether oso has ended it already, which is not told.
    fn on_end(&mut self, _told: Box<dyn FnOnce() + Send>) -> bool {
        false
    }
}

/// Why a call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Failed {
    /// The channel answered with an error.
    Refused(String),
    /// The connection broke, or there is none: the next call connects again.
    Broken(String),
    /// The call never reached oso: connecting or writing failed. It did not run (ADR 0281).
    Unreached(String),
    /// The call was sent and the connection broke before its response: it may have run.
    Unknown(String),
    /// The agent cancelled the call: it gets no response, and the next call connects again.
    Cancelled,
}

impl Failed {
    fn message(self) -> String {
        match self {
            Self::Refused(why) | Self::Broken(why) | Self::Unreached(why) | Self::Unknown(why) => {
                why
            }
            Self::Cancelled => "the agent cancelled the call".into(),
        }
    }
}

/// How the bridge connects.
type Connect = Box<dyn FnMut() -> Result<Box<dyn Link>, String>>;

/// Which of the bridge's connections a call goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    /// The agent channel's.
    Channel,
    /// The sessions' socket's, for `permission` only (ADR 0165, step 2).
    SessionSocket,
}

/// How to connect to one socket, and the connection once made.
struct Line {
    connect: Connect,
    link: Option<Box<dyn Link>>,
    /// When its connection last broke under a call, which may hold the next (ADR 0281).
    broke: gap::Broke,
}

impl Line {
    fn new(connect: Connect) -> Self {
        Self {
            connect,
            link: None,
            broke: gap::Broke::default(),
        }
    }
}

/// The bridge: what it has connected to, and how to connect.
struct Bridge {
    /// The agent channel's line.
    channel: Line,
    /// The sessions' socket's, once `--claim` or `--permission` gave it (ADR 0165, step 2; ADR
    /// 0195). A call for it never goes on the channel's.
    permission: Option<Line>,
    /// `--permission` gave the bridge its `permission` tool, asked on that line.
    asks: bool,
    interrupt: Arc<Interrupt>,
    /// The hosted session this bridge says it serves, from `OSO_SESSION`, which oso believes
    /// only if it started this bridge's parent as that session (ADR 0121).
    session: Option<String>,
    /// The request whose move into a space the person agreed to, once its response is out
    /// (ADR 0151, step 2).
    moved: Option<Value>,
    /// Whether a restart is likely to have taken oso away, so that a call is held (ADR 0281).
    likely: gap::Likely,
    /// When a hosted session's bridge connects to the channel again by itself.
    again: Again,
    /// Which connection to the channel this is, counted up, and the process id of the oso it
    /// was made to, once one was.
    connection: u64,
    connected_to: Option<u32>,
    /// Where the end of a connection is told, once the bridge serves.
    inputs: Option<SyncSender<Input>>,
}

/// The variable that names a hosted session to its bridge (ADR 0121, "The bridge and the
/// channel"): oso sets it in the session's environment and in the MCP server's own.
pub(crate) const SESSION_VARIABLE: &str = "OSO_SESSION";

impl Bridge {
    /// A bridge that connects with `connect` on its first tool call.
    fn new(connect: Connect) -> Self {
        Self {
            channel: Line::new(connect),
            permission: None,
            asks: false,
            interrupt: Arc::default(),
            session: None,
            moved: None,
            likely: gap::never(),
            again: Again::default(),
            connection: 0,
            connected_to: None,
            inputs: None,
        }
    }

    /// The bridge has the `permission` tool, which asks on a connection `connect` makes.
    fn with_permission(mut self, connect: Connect) -> Self {
        self.permission = Some(Line::new(connect));
        self.asks = true;
        self
    }

    /// The bridge claims its session's slots on a connection `connect` makes as `initialize`
    /// comes, and has no `permission` tool (ADR 0195).
    fn with_claim(mut self, connect: Connect) -> Self {
        self.permission = Some(Line::new(connect));
        self.asks = false;
        self
    }

    /// The bridge names `session` when it connects.
    fn for_session(mut self, session: Option<String>) -> Self {
        self.session = session;
        self
    }

    /// The response line to one request line, or `None` for a notification, a response the
    /// agent sent, or a request the agent cancelled.
    fn respond(&mut self, line: &str) -> Option<String> {
        let request: Value = match serde_json::from_str(line) {
            Ok(request) => request,
            Err(e) => return Some(error(&Value::Null, -32700, &format!("parse error: {e}"))),
        };
        if request.is_array() {
            return Some(error(&Value::Null, -32600, "batches are not supported"));
        }
        let Some(request) = request.as_object() else {
            return Some(error(&Value::Null, -32600, "a request is a JSON object"));
        };
        let Some(method) = request.get("method") else {
            // A response to a request of ours: the bridge sends none, so it answers nothing.
            if request.contains_key("result") || request.contains_key("error") {
                return None;
            }
            let id = request
                .get("id")
                .filter(|id| is_id(id))
                .unwrap_or(&Value::Null);
            return Some(error(id, -32600, "a request needs a method"));
        };
        let id = request.get("id");
        if let Some(id) = id
            && !is_id(id)
        {
            let message = format!("an id is a number, or a string of at most {MAX_ID} bytes");
            return Some(error(&Value::Null, -32600, &message));
        }
        let Some(method) = method.as_str() else {
            return Some(error(
                id.unwrap_or(&Value::Null),
                -32600,
                "a method is a string",
            ));
        };
        // A notification gets no response, and runs nothing.
        let id = id?.clone();
        if Interrupt::take_cancelled(&mut self.interrupt.lock(), &id) {
            return None;
        }
        let empty = Map::new();
        let params = match request.get("params") {
            None => &empty,
            Some(Value::Object(params)) => params,
            Some(_) => return Some(error(&id, -32602, "params are an object")),
        };
        let result = match method {
            "initialize" => {
                // Before the session's first turn, so that the session's slots are its
                // bridge's before any command the session runs could claim them (ADR 0165,
                // step 2; ADR 0121): the sessions' socket's first, which a native session's
                // channel slot is tied to.
                self.connect_early(Which::SessionSocket);
                if self.session.is_some() {
                    self.connect_early(Which::Channel);
                }
                Ok(initialize(params))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools(self.asks) })),
            "tools/call" => match self.call_tool(&id, params) {
                Ok(None) => return None,
                Ok(Some(result)) => Ok(result),
                Err(failed) => Err(failed),
            },
            _ => Err((-32601, format!("no method {:?}", short(method)))),
        };
        Some(match result {
            Ok(result) => {
                escape_unsafe(json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string())
            }
            Err((code, message)) => error(&id, code, &message),
        })
    }

    /// Runs one tool, as the channel's method its arguments say. `None` if the agent cancelled
    /// it.
    fn call_tool(
        &mut self,
        id: &Value,
        params: &Map<String, Value>,
    ) -> Result<Option<Value>, (i64, String)> {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return Err((-32602, "tools/call needs a tool's \"name\"".into()));
        };
        let empty = Map::new();
        let arguments = match params.get("arguments") {
            None => &empty,
            Some(Value::Object(arguments)) => arguments,
            Some(_) => return Err((-32602, "a tool's arguments are an object".into())),
        };
        if name == permission::TOOL && self.asks {
            return Ok(self.ask_permission(id, arguments));
        }
        let (method, params) = channel_request(name, arguments).map_err(|why| (-32602, why))?;
        Ok(match self.call(id, Which::Channel, method, params) {
            Ok(result) => {
                if moving::agreed(name, &result) {
                    self.moved = Some(id.clone());
                }
                Some(tools::result(name, result))
            }
            Err(Failed::Cancelled) => None,
            Err(failed) => Some(tool_result(&failed.message(), true)),
        })
    }

    /// Calls the channel for the request `id`, connecting first if there is no connection,
    /// while the stdin thread may close it.
    fn call(
        &mut self,
        id: &Value,
        which: Which,
        method: &str,
        params: Value,
    ) -> Result<Value, Failed> {
        {
            let mut calls = self.interrupt.lock();
            if calls.gone {
                return Err(Failed::Broken("the agent has gone".into()));
            }
            // Checked with the call set in flight, so a cancel lands on one or the other.
            if Interrupt::take_cancelled(&mut calls, id) {
                return Err(Failed::Cancelled);
            }
            calls.in_flight = Some(id.clone());
            calls.cut = false;
        }
        let result = self.call_through_gap(which, method, &params);
        let cut = {
            let mut calls = self.interrupt.lock();
            calls.in_flight = None;
            std::mem::take(&mut calls.cut)
        };
        // A cancel that lands as the call ends may have closed the connection all the same.
        let lost = matches!(
            result,
            Err(Failed::Broken(_) | Failed::Unreached(_) | Failed::Unknown(_))
        );
        if (cut || lost)
            && let Some(line) = self.line(which)
        {
            line.link = None;
        }
        self.interrupt.lock().close = None;
        if cut {
            if which == Which::Channel {
                self.again.lost(Why::Cancelled, Instant::now());
            }
            return Err(Failed::Cancelled);
        }
        result
    }

    /// Calls `method` on `which`'s line, connecting first if it has no connection. What closes
    /// it is the call's, so that a cancel closes the connection the call waits on.
    fn call_waiting(&mut self, which: Which, method: &str, params: Value) -> Result<Value, Failed> {
        let interrupt = Arc::clone(&self.interrupt);
        self.link_up(which, true)?;
        let link = (self.line(which).and_then(|line| line.link.as_mut()))
            .ok_or_else(|| Failed::Broken("no connection".into()))?;
        {
            let mut calls = interrupt.lock();
            // The agent may have gone, or cancelled the call, while it connected: nothing
            // would close a call that started waiting now.
            if calls.gone || calls.cut {
                return Err(Failed::Broken("the call ended while it connected".into()));
            }
            calls.close = link.closer();
        }
        link.call(method, params)
    }

    /// Connects `which`'s line now, if it has none, as `initialize` does: what fails is said on
    /// stderr, and the first call tries again.
    fn connect_early(&mut self, which: Which) {
        if self.line(which).is_none() {
            return;
        }
        if let Err(failed) = self.link_up(which, false) {
            say(&format!("connecting early: {}", failed.message()));
        }
    }

    /// Gives `which`'s line a connection, if it has none: a new one asks `version` first, naming
    /// the bridge's session, and is dropped if it is not this bridge's. `in_call` if a call
    /// waits on it, which the agent may cancel meanwhile.
    fn link_up(&mut self, which: Which, in_call: bool) -> Result<(), Failed> {
        let session = self.session.clone();
        let interrupt = Arc::clone(&self.interrupt);
        let line = self
            .line(which)
            .ok_or_else(|| Failed::Broken("this bridge asks no permission".into()))?;
        if line.link.is_some() {
            return Ok(());
        }
        let mut link = (line.connect)().map_err(Failed::Unreached)?;
        if in_call {
            let mut calls = interrupt.lock();
            if calls.gone || calls.cut {
                return Err(Failed::Broken("the call ended while it connected".into()));
            }
            calls.close = link.closer();
        }
        // Early, a claim oso does not believe is refused at once, and never asks the person
        // while the agent waits for its start: a call connects again, and asks.
        let params = match &session {
            Some(session) if !in_call && which == Which::Channel => {
                json!({ "session": session, "early": true })
            }
            Some(session) => json!({ "session": session }),
            None => json!({}),
        };
        // Nothing ran if the connection broke before `version` answered.
        let version = link
            .call("version", params)
            .map_err(|failed| match failed {
                Failed::Unknown(why) => Failed::Unreached(why),
                failed => failed,
            })?;
        if version["protocol"] != PROTOCOL_VERSION {
            return Err(Failed::Broken(format!(
                "this oso speaks the channel's protocol {}, and this oso mcp {PROTOCOL_VERSION}",
                version["protocol"]
            )));
        }
        let mut over = false;
        if which == Which::Channel {
            self.connection += 1;
            self.connected_to = version["pid"].as_u64().and_then(|pid| pid.try_into().ok());
            if let Some(inputs) = self.inputs.clone() {
                let number = self.connection;
                over = link.on_end(Box::new(move || {
                    let _ = inputs.send(Input::Ended(number));
                }));
            }
        }
        if let Some(line) = self.line(which) {
            line.link = Some(link);
        }
        if over {
            // Not sent to `inputs`, which only this thread empties.
            self.connection_ended(self.connection, Instant::now());
            return Err(Failed::Unreached("oso closed the connection".into()));
        }
        Ok(())
    }

    /// `which`'s line: the sessions' socket's only for a bridge with `permission`.
    fn line(&mut self, which: Which) -> Option<&mut Line> {
        match which {
            Which::Channel => Some(&mut self.channel),
            Which::SessionSocket => self.permission.as_mut(),
        }
    }
}

/// A JSON-RPC error response line.
fn error(id: &Value, code: i64, message: &str) -> String {
    escape_unsafe(
        json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
            .to_string(),
    )
}

/// Says `what` on stderr: stdout is the protocol's.
fn say(what: &str) {
    let _ = writeln!(io::stderr(), "oso mcp: {what}");
}

mod again;
mod browser_tools;
mod connecting;
mod device_tools;
mod gap;
mod moving;
mod permission;
mod serving;
mod session_tools;
mod stdin;
mod tools;

/// The tools `tools/list` gives, for the sessions module's test of their hints (ADR 0121).
#[cfg(test)]
pub(crate) fn listed_tools() -> Value {
    tools::tools(true)
}

/// What the bridge tells the agent when it starts, for the sessions module's test that it
/// names the tools' rate (ADR 0178).
#[cfg(test)]
pub(crate) fn instructions() -> String {
    tools::instructions(tools::BROWSER).into_owned()
}

use again::{Again, Why};
pub use serving::main_if_requested;
#[cfg(test)]
use serving::serve;
use stdin::{Input, Interrupt, is_id};
use tools::{channel_request, initialize, tool_result, tools};

#[cfg(test)]
mod tests;
