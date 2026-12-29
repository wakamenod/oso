//! The new instance, in `oso-restart` (ADR 0133): on a thread of its own, it reads the pair it
//! inherited from the instance going, which started it, and asks its own UI thread what the
//! dev socket's `import-text`, `import-state` and `import-terminals` ask under `oso dev`.
//!
//! Must not depend on: `app`; the caller gives the UI thread through `post`.
//!
//! - It speaks first, once its window is up: [`HELLO`], naming the state versions it reads, its
//!   terminal library, and on Unix that it takes running native sessions over (`native_pipes`)
//!   and attaches the hosts of those a host runs (`session_hosts`, ADR 0312, step 5), that it
//!   says which it could attach (`host_looks`), that it takes the drafts of native sessions'
//!   composers (`native_drafts`, ADR 0165), and the drivers whose native sessions it knows
//!   (`native_drivers`, ADR 0341, step 4).
//! - Asked [`LOOK_HOSTS`], before any state comes, it looks at each host named and answers
//!   within the looker's own time, whatever is still open (ADR 0312, "The hosts looked at before
//!   a restart, as amended"): the UI thread is not asked, and nothing changes here or there.
//! - Each ask of the instance going is answered. The masters that come with
//!   [`TAKE_MASTERS`], and the pipes of the native sessions carried running that come with
//!   [`TAKE_PIPES`] (ADR 0281), are held, not read: the terminals and the sessions take them
//!   only once the pair has ended and the instance going is no longer this one's parent, so
//!   that only one instance reads each PTY and each pipe. They wait for that with no time
//!   limit while it lives, and the UI thread is told it lingers, and past [`NOTICE_AFTER`]
//!   that the person is to be told (ADR 0296). If it stays ([`STAY`]), they are given up and
//!   the terminals end with their last screen; so are pipes that did not all come. The native
//!   sessions the state names resume once it has gone so too, terminals or none (ADR 0165,
//!   part 4c).
//! - What comes over the pair comes only from the parent: the pair is the one this process
//!   inherited, whose peer was its parent when it started.

// The restart needs the pair and terminals, which only Unix has for now; its parts are
// tested everywhere.
#![cfg_attr(not(unix), allow(dead_code, reason = "oso-restart runs on Unix only"))]

use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::exit_record::Record;
use super::fds::{Fd, Passing};
use super::host_looks::{self, Looker};
use super::pair::{
    HELLO, LOOK_HOSTS, Message, Pair, SESSIONS_A_LINE, STAGE_PIECE, STAY, TAKE_MASTERS, TAKE_PIPES,
    TAKE_STATE,
};
use super::pieces::CarriedPiece;
use super::{Asked, Op, Passed, Reply, STATE_VERSION, parse};

/// The oldest state version this build reads.
const OLDEST_STATE: u64 = 2;

/// How long the instance going may take between two asks.
const ASK_TIME: Duration = Duration::from_secs(60);

/// How long after the pair ends the instance going is looked for often; past that the look
/// slows, and the person is told it has not gone (ADR 0296).
pub const NOTICE_AFTER: Duration = Duration::from_secs(10);

/// How the instance going is waited for once the pair has ended.
#[derive(Clone, Copy, Debug)]
struct Waits {
    /// How often its going is looked for until `notice`.
    look: Duration,
    /// How often after.
    later: Duration,
    /// When the person is told it has not gone.
    notice: Duration,
}

/// The waits `oso-restart` uses.
const WAITS: Waits = Waits {
    look: Duration::from_millis(50),
    later: Duration::from_millis(250),
    notice: NOTICE_AFTER,
};

/// How long the UI thread may take to answer.
const UI_TIME: Duration = Duration::from_secs(30);

/// What this instance says first: its process id, the state versions it reads, its terminal
/// library, whether it takes running native sessions over (ADR 0281), whether it attaches the
/// hosts of those a host runs, and says which it could, as `hosts` says (ADR 0312, step 5), and
/// the drivers it knows (ADR 0341, step 4).
pub(in crate::carry) fn hello(hosts: bool) -> Value {
    json!({
        "pid": std::process::id(),
        "state_versions": [OLDEST_STATE, STATE_VERSION],
        "terminal_library": oso_term::Terminal::library(),
        "native_pipes": super::native_carried::native_pipes(),
        "session_hosts": hosts.then_some(1),
        "native_drafts": super::native_drafts::native_drafts(),
        "native_outputs": super::native_outputs::native_outputs(),
        "host_looks": hosts.then_some(1),
        "native_drivers": super::natives::NATIVE_DRIVERS,
    })
}

/// Reads the pair from the instance going, `parent`, and asks the UI thread through `post`.
/// Returns once the restart is over.
fn serve(mut pair: Pair, (parent, hosts): (u32, Option<Looker>), post: impl Fn(Asked) -> bool) {
    if let Err(e) = pair.send(HELLO, hello(hosts.is_some()), &[], ASK_TIME) {
        log::warn!("oso-restart: cannot reach the instance before: {e}");
        return;
    }
    let mut coming = Coming {
        post,
        generation: None,
        terminals: 0,
        natives: false,
        hosts,
        masters: Vec::new(),
        pipes: Held::default(),
    };
    loop {
        let message = match pair.receive(ASK_TIME) {
            Ok(Some(message)) => message,
            Ok(None) => break,
            Err(e) => {
                log::warn!("oso-restart: the pair from the instance before failed: {e}");
                break;
            }
        };
        if message.say == STAY {
            coming.left();
            return;
        }
        let reply = coming.answer(message);
        if let Err(e) = pair.answer(&reply, ASK_TIME) {
            log::warn!("oso-restart: cannot answer the instance before: {e}");
            break;
        }
    }
    coming.ended(parent, parent_id);
}

/// What the new instance holds of the restart.
struct Coming<P> {
    post: P,
    /// The generation its import reported, once it took the state.
    generation: Option<u64>,
    /// How many terminals the state carried.
    terminals: usize,
    /// It named native sessions, which resume once the instance going has gone, or this
    /// instance attaches the hosts that instance may have let go, once it has (ADR 0312, step
    /// 5).
    natives: bool,
    /// This instance attaches the hosts of native sessions (ADR 0312, step 5), and looks at them
    /// with this.
    hosts: Option<Looker>,
    /// Their masters, held until the instance going has gone.
    masters: Vec<Fd>,
    /// The pipes of the native sessions the state carries running (ADR 0281).
    pipes: Held,
}

/// The pipes of the native sessions a state carries running, held until the instance going has
/// gone: three for each, in the state's order.
#[derive(Default)]
struct Held {
    /// How many sessions the state carries running.
    carried: usize,
    /// Those whose pipes came so far, and their pipes.
    came: usize,
    fds: Vec<Fd>,
}

impl<P: Fn(Asked) -> bool> Coming<P> {
    fn answer(&mut self, message: Message) -> Reply {
        let Message { say, fields, fds } = message;
        match say.as_str() {
            LOOK_HOSTS => {
                let looker = (self.hosts.as_ref())
                    .filter(|_| self.generation.is_none())
                    .ok_or("it looks at no hosts now")?;
                Ok(host_looks::answer(&looker(host_looks::asked(&fields)?)))
            }
            STAGE_PIECE => self.ask(Op::ImportText(piece(&fields)?), Vec::new()),
            TAKE_STATE => {
                if self.generation.is_some() {
                    return Err("a state was taken already".into());
                }
                let state = parse(fields.get("state").ok_or("no state came")?)?;
                let terminals = state.terminals.len();
                let carried = state.native_carried.len();
                // A session left to its host is not in the state: this instance looks for
                // the hosts once the instance going has gone, which only it can tell.
                let natives =
                    !state.native_resumes.is_empty() || carried > 0 || self.hosts.is_some();
                let reply = self.ask(Op::ImportState(Box::new(state)), Vec::new())?;
                self.generation = reply["generation"].as_u64();
                self.terminals = terminals;
                self.natives = natives;
                self.pipes.carried = carried;
                Ok(reply)
            }
            TAKE_PIPES => {
                let (first, count) = super::native_carried::batch(&fields)?;
                let pipes = &mut self.pipes;
                if self.generation.is_none()
                    || first != pipes.came
                    || first + count > pipes.carried
                    || fds.len() != 3 * count
                {
                    return Err("the pipes do not match the sessions carried".into());
                }
                pipes.fds.extend(fds);
                pipes.came += count;
                Ok(json!({ "holding": pipes.came }))
            }
            TAKE_MASTERS => {
                let count = fields.get("count").and_then(Value::as_u64);
                if self.generation.is_none()
                    || !self.masters.is_empty()
                    || count != u64::try_from(self.terminals).ok()
                    || fds.len() != self.terminals
                {
                    return Err("the masters do not match the terminals taken".into());
                }
                self.masters = fds;
                Ok(json!({ "holding": self.terminals }))
            }
            _ => Err("not an ask of a restart".into()),
        }
    }

    /// Asks the UI thread `op`, as the parent does, with `brought`.
    fn ask(&self, op: Op, brought: Vec<Fd>) -> Reply {
        let (reply, answer) = std::sync::mpsc::channel();
        let passed = Passed {
            brought,
            passing: Passing::default(),
            parent: true,
        };
        if !(self.post)(Asked::Op { op, passed, reply }) {
            return Err("the window has gone".into());
        }
        answer
            .recv_timeout(UI_TIME)
            .map_err(|_| "the window did not answer".to_owned())?
    }

    /// The instance going stays: what was taken of its terminals is given up, and this one
    /// closes unless it was changed since the import.
    fn left(&mut self) {
        drop(std::mem::take(&mut self.masters));
        drop(std::mem::take(&mut self.pipes));
        let _ = (self.post)(Asked::PreviousStays {
            generation: self.generation,
        });
    }

    /// The pair has ended: once the instance going is no longer `parent`'s, as `parent_now`
    /// tells, the terminals take their masters and the native sessions named resume. They wait
    /// for that with no time limit (ADR 0296). If no masters came for the terminals, they are
    /// given up, and the sessions stay stopped.
    fn ended(self, parent: u32, parent_now: impl Fn() -> u32) {
        self.ended_with(parent, parent_now, WAITS, before_exit_record);
    }

    /// [`Coming::ended`], waiting as `waits` says, and reading the instance going's exit
    /// record with `record` once it has gone after a wait the person was told of.
    fn ended_with(
        mut self,
        parent: u32,
        parent_now: impl Fn() -> u32,
        waits: Waits,
        record: impl FnOnce(u32) -> Option<Record>,
    ) {
        if self.terminals == 0 && !self.natives {
            return;
        }
        let masters = std::mem::take(&mut self.masters);
        let count = masters.len();
        let came = if self.terminals > 0 {
            count > 0
        } else {
            self.natives
        };
        let gone = came && self.wait_gone(parent, &parent_now, waits, record);
        if gone {
            self.import_pipes();
        }
        let op = Op::ImportTerminals {
            count: gone.then_some(count),
        };
        let brought = if gone { masters } else { Vec::new() };
        if let Err(why) = self.ask(op, brought) {
            log::warn!(
                "oso-restart: the terminals or native sessions carried here did not take over: \
                 {why}"
            );
        }
    }
}

impl<P: Fn(Asked) -> bool> Coming<P> {
    /// Waits until the instance going, `parent`, is no longer this process's parent, as
    /// `parent_now` tells, with no time limit: the UI thread hears that it lingers, and past
    /// `waits.notice` that the person is to be told, then how long it took and its exit's
    /// record, read with `record`. False only if the UI thread has gone meanwhile.
    fn wait_gone(
        &self,
        parent: u32,
        parent_now: &impl Fn() -> u32,
        waits: Waits,
        record: impl FnOnce(u32) -> Option<Record>,
    ) -> bool {
        if parent_now() != parent {
            return true;
        }
        let lingers = |long| (self.post)(Asked::BeforeLingers { pid: parent, long });
        if !lingers(false) {
            return false;
        }
        let since = Instant::now();
        let mut told = false;
        loop {
            std::thread::sleep(if told { waits.later } else { waits.look });
            if parent_now() != parent {
                break;
            }
            if !told && since.elapsed() >= waits.notice {
                told = true;
                if !lingers(true) {
                    return false;
                }
            }
        }
        if told {
            let took = since.elapsed();
            let record = record(parent);
            let _ = (self.post)(Asked::BeforeGone { took, record });
        }
        true
    }

    /// Gives the UI thread the pipes held, the instance going having gone, as many sessions' at
    /// once as one line brought; none unless every session's came, as the restart then did
    /// not get that far, and they close.
    fn import_pipes(&mut self) {
        let Held { carried, came, fds } = std::mem::take(&mut self.pipes);
        if carried == 0 || came != carried {
            return;
        }
        let mut fds = fds.into_iter();
        for first in (0..carried).step_by(SESSIONS_A_LINE) {
            let count = (carried - first).min(SESSIONS_A_LINE);
            let brought = fds.by_ref().take(3 * count).collect();
            if let Err(why) = self.ask(Op::ImportPipes { first, count }, brought) {
                log::warn!(
                    "oso-restart: the sessions carried here did not take their pipes: {why}"
                );
            }
        }
    }
}

/// The piece a [`STAGE_PIECE`] line brings.
fn piece(fields: &Map<String, Value>) -> Result<CarriedPiece, String> {
    let number = |name: &str| {
        fields
            .get(name)
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("a piece has no {name}"))
    };
    let size = |name: &str| {
        number(name).and_then(|n| usize::try_from(n).map_err(|_| format!("{name} is too large")))
    };
    let Some(Value::String(text)) = fields.get("text") else {
        return Err("a piece has no text".into());
    };
    Ok(CarriedPiece {
        export: number("export")?,
        item: size("item")?,
        offset: size("offset")?,
        text: text.clone(),
    })
}

/// The pair this process inherited from the instance that started it with `oso-restart`, and
/// that instance's id, its parent's.
pub struct Inherited {
    pair: oso_platform::control::ControlStream,
    parent: u32,
}

impl Inherited {
    /// The instance before's process id.
    pub fn parent(&self) -> u32 {
        self.parent
    }
}

/// The pair this process inherited as its descriptor 3, whose other end must be its parent:
/// the instance that started it with `oso-restart`. Call it while this process has one thread.
pub fn inherited_pair() -> Result<Inherited, String> {
    let pair = oso_platform::control::ControlStream::inherited().map_err(|e| e.to_string())?;
    let parent = parent_id();
    let peer = pair.peer().process.map(|process| process.pid());
    if peer != Some(parent) {
        return Err("its other end is not this process's parent".into());
    }
    Ok(Inherited { pair, parent })
}

/// Starts the thread that reads `inherited` and asks the UI thread through `post`, which
/// returns false once the UI thread is gone. It asks [`Asked::Over`] last. With `hosts`, this
/// instance says it attaches the hosts of native sessions (ADR 0312, step 5), and looks with it
/// at those the instance going names.
pub fn spawn(
    inherited: Inherited,
    hosts: Option<Looker>,
    post: impl Fn(Asked) -> bool + Send + 'static,
) -> std::io::Result<()> {
    let pair = Pair::new(inherited.pair)?;
    let parent = inherited.parent;
    std::thread::Builder::new()
        .name("oso-carried".into())
        .spawn(move || {
            serve(pair, (parent, hosts), &post);
            let _ = post(Asked::Over);
        })
        .map(drop)
}

/// The exit record the instance going, `pid`, wrote in the state directory, if one reads
/// (ADR 0296).
fn before_exit_record(pid: u32) -> Option<Record> {
    let state = oso_platform::privacy::state_dir()?;
    super::exit_record::read(&state, pid)
}

/// This process's parent now.
#[cfg(unix)]
fn parent_id() -> u32 {
    std::os::unix::process::parent_id()
}

/// No restart reaches a system without one.
#[cfg(not(unix))]
fn parent_id() -> u32 {
    0
}

#[cfg(all(test, unix))]
mod tests;
