//! The instance going, in `oso-restart` (ADR 0133): on a thread of its own, it checks the
//! binary, starts it with one end of a socket pair, and plays `oso dev`'s supervisor between
//! its own UI thread and the new instance. Its own state it asks of its UI thread with the
//! same [`Op`]s the dev socket brings; the new instance it asks over the [`Pair`].
//!
//! Must not depend on: `app`, `dev`, processes or sockets; `start` starts the new instance
//! and reaches it over the pair, and gives what the UI thread answers through [`Here`].
//!
//! The order, in [`hand_over`], can be tested without processes:
//! 1. The new instance says [`HELLO`] within [`START_TIME`], naming the state versions it
//!    reads, which must hold this one's; otherwise it is stopped.
//!    If it said `host_looks`, it is then asked whether it could attach each host this one has
//!    (ADR 0312, "The hosts looked at before a restart, as amended"). With one it could not, it
//!    is stopped, and the UI thread ends that session and starts the restart again.
//! 2. The UI thread exports the state, the terminals stopping their reads; its pieces go over
//!    the pair, then the state, which the new instance answers once its files are judged.
//!    Any failure until then stops the new instance, and this one reads its terminals again.
//! 3. The UI thread hands over a second descriptor of each master, and they go over the pair,
//!    for the new instance to hold until this one has gone. Then the pipes of each native
//!    session the state carries running, as many lines as they take (ADR 0281); the state
//!    carries them only if the new instance said `native_pipes`. A session a host runs goes
//!    with no pipe: the exit lets its host go, for the new instance to attach, only if it said
//!    `session_hosts` (ADR 0312, step 5).
//! 4. The UI thread exits if nothing changed since the export, letting the terminals go,
//!    nothing hung up. Otherwise, and after any failure since the import, the new instance is
//!    told to [`STAY`] out of it: it gives the terminals up, and closes unless it was edited.
//!
//! So only one instance reads each PTY at a time: this one until the export, the new one only
//! once this one has gone. Before this order starts, the UI thread has ended its native
//! sessions; the state names them, and the new instance resumes them only once this one has
//! gone too, or this one does if it stays (ADR 0165, part 4c). `dev/restart.rs` is the same order for `oso dev`'s supervisor: a
//! change to one is a change to the other.

// The restart needs the pair and terminals, which only Unix has for now; its parts are
// tested everywhere.
#![cfg_attr(not(unix), allow(dead_code, reason = "oso-restart runs on Unix only"))]

use std::time::Duration;

use serde_json::{Value, json};

use super::fds::Fd;
use super::host_looks::{self, Look};
use super::pair::{LOOK_HOSTS, SESSIONS_A_LINE, STAGE_PIECE, TAKE_MASTERS, TAKE_PIPES, TAKE_STATE};
use super::{Op, STATE_VERSION};

/// How long the new instance may take to start and say [`HELLO`].
pub const START_TIME: Duration = Duration::from_secs(10);

/// How long the new instance may take to answer an ask.
pub const ANSWER_TIME: Duration = Duration::from_secs(10);

/// How long the new instance may take to say it holds the masters.
pub const HOLD_TIME: Duration = Duration::from_secs(5);

/// How long this instance's own UI thread may take to answer: an export waits up to 8 s for
/// its terminals.
const UI_TIME: Duration = Duration::from_secs(20);

/// The argument that tells a new instance to take over through the pair it inherits.
pub const TAKE_OVER: &str = "--take-over";

/// What the new instance said first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    /// The oldest and newest state versions it reads.
    pub versions: (u64, u64),
    /// The terminal library it reads terminals with.
    pub library: Option<String>,
    /// It takes running native sessions over with their pipes: it said `native_pipes: 1`
    /// (ADR 0281). Anything else, or nothing, is no.
    pub native_pipes: bool,
    /// It attaches the hosts of the native sessions a host runs, once this instance has let
    /// them go: it said `session_hosts: 1` (ADR 0312, step 5). Anything else, or nothing, is
    /// no.
    pub session_hosts: bool,
    /// It takes the drafts of native sessions' composers: it said `native_drafts: 1` (ADR 0165,
    /// "Drafts across `oso-restart`"). Anything else, or nothing, is no.
    pub native_drafts: bool,
    /// It takes the output of their shell commands: it said `native_outputs: 1` (ADR 0374).
    pub native_outputs: bool,
    /// It says whether it could attach the hosts it is asked about: it said `host_looks: 1` (ADR
    /// 0312, "The hosts looked at before a restart, as amended"). Anything else, or nothing, is
    /// no.
    pub host_looks: bool,
}

/// This instance's own UI thread, as the restart asks it.
pub trait Here {
    /// Asks `op` as the parent does, and returns the answer and the descriptors it put.
    fn ask(&mut self, op: Op) -> Result<(Value, Vec<Fd>), String>;
    /// Asks it to exit if its generation is still `generation`, letting the terminals go.
    /// `Ok` once it has agreed: it then exits.
    fn exit(&mut self, generation: u64) -> Result<(), String>;
    /// The restart is over and this instance stays: its terminals read again, the agent
    /// channel comes back if it was on, and `why` is said.
    fn stays(&mut self, why: String);
    /// The new instance was stopped, with nothing exported, as it could not attach `hosts`:
    /// their sessions end, and the restart starts again.
    fn cannot_attach(&mut self, hosts: Vec<u32>);
}

/// The new instance, over the pair.
pub trait There {
    /// What it said first.
    fn hello(&mut self) -> Result<Hello, String>;
    /// Asks it `say` with `fields` and `fds`, and returns its answer.
    fn ask(
        &mut self,
        say: &str,
        fields: Value,
        fds: Vec<Fd>,
        patience: Duration,
    ) -> Result<Value, String>;
    /// Tells it this instance stays, keeping its terminals.
    fn stay(&mut self);
    /// Stops it, as it holds nothing yet.
    fn stop(&mut self);
}

/// How a restart ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// This instance agreed to exit: the new one has everything.
    Replaced,
    /// The new instance was stopped before it took anything, and this one stays.
    Stopped(String),
    /// The new instance was stopped before the export, as it could not attach these hosts. The
    /// caller tells [`Here::cannot_attach`], once nothing of this start is left.
    CannotAttach(Vec<u32>),
    /// The new instance took the state but this one stays, so it was told to [`STAY`].
    Stayed(String),
}

/// Hands this instance's state, texts and terminals to the new instance, in the order the
/// module says, and tells `here` if it stays, but for [`Ended::CannotAttach`].
pub fn hand_over(here: &mut impl Here, there: &mut impl There) -> Ended {
    let ended = order(here, there);
    match &ended {
        Ended::Replaced => {}
        Ended::Stopped(why) => {
            there.stop();
            here.stays(why.clone());
        }
        Ended::CannotAttach(_) => there.stop(),
        Ended::Stayed(why) => {
            there.stay();
            here.stays(why.clone());
        }
    }
    ended
}

/// The new instance was stopped, nothing taken, as `why` says.
fn stopped(why: String) -> Ended {
    Ended::Stopped(format!("the new oso did not take over: {why}"))
}

fn order(here: &mut impl Here, there: &mut impl There) -> Ended {
    let hello = match greeted(here, there) {
        Ok(hello) => hello,
        Err(ended) => return ended,
    };
    let (state, _) = match here.ask(Op::ExportState {
        library: Some(hello.library.unwrap_or_default()),
        native_pipes: hello.native_pipes,
        session_hosts: hello.session_hosts,
        native_drafts: hello.native_drafts,
        native_outputs: hello.native_outputs,
    }) {
        Ok(exported) => exported,
        Err(why) => return Ended::Stopped(format!("cannot restart: {why}")),
    };
    let carried = state["native_carried"].as_array().map_or(0, Vec::len);
    if carried > 0 && !hello.native_pipes {
        return stopped("the state carries running sessions it cannot take".into());
    }
    let Some(generation) = state["generation"].as_u64() else {
        return stopped("the export reported no generation".into());
    };
    let pieces = super::pieces::relay(
        &state,
        |export, item, offset| {
            here.ask(Op::ExportText {
                export,
                item,
                offset,
            })
            .map(|(piece, _)| piece)
        },
        |fields| {
            there
                .ask(STAGE_PIECE, fields, Vec::new(), ANSWER_TIME)
                .map(drop)
        },
    );
    if let Err(why) = pieces {
        return stopped(why);
    }
    if let Err(why) = there.ask(
        TAKE_STATE,
        json!({ "state": state }),
        Vec::new(),
        ANSWER_TIME,
    ) {
        return stopped(format!("it refused the state: {why}"));
    }
    let terminals = state["terminals"].as_array().map_or(0, Vec::len);
    if terminals > 0 {
        let masters = match here.ask(Op::HandOverTerminals { generation }) {
            Ok((_, masters)) if masters.len() == terminals => masters,
            Ok((_, masters)) => {
                return Ended::Stayed(format!(
                    "{} masters were handed over for {terminals} terminals",
                    masters.len()
                ));
            }
            Err(why) => return Ended::Stayed(why),
        };
        let fields = json!({ "count": terminals });
        if let Err(why) = there.ask(TAKE_MASTERS, fields, masters, HOLD_TIME) {
            return Ended::Stayed(format!("the new oso did not take the terminals: {why}"));
        }
    }
    if let Err(why) = hand_over_pipes(here, there, generation, carried) {
        return Ended::Stayed(why);
    }
    match here.exit(generation) {
        Ok(()) => Ended::Replaced,
        Err(why) => Ended::Stayed(why),
    }
}

/// What the new instance said first, once it reads this one's state and can attach every host it
/// is asked about; or how the restart ended, nothing exported.
fn greeted(here: &mut impl Here, there: &mut impl There) -> Result<Hello, Ended> {
    let hello = there.hello().map_err(stopped)?;
    if !(hello.versions.0..=hello.versions.1).contains(&STATE_VERSION) {
        return Err(stopped(format!(
            "it reads states {} to {}, and this one writes {STATE_VERSION}",
            hello.versions.0, hello.versions.1
        )));
    }
    // One that attaches no host is given none: the export says what becomes of their sessions.
    if hello.host_looks && hello.session_hosts {
        let cannot = look_at_hosts(here, there).map_err(stopped)?;
        if !cannot.is_empty() {
            return Err(Ended::CannotAttach(cannot));
        }
    }
    Ok(hello)
}

/// Asks the new instance whether it could attach each host this one has, and tells this one's UI
/// thread what it said: the hosts it could not.
fn look_at_hosts(here: &mut impl Here, there: &mut impl There) -> Result<Vec<u32>, String> {
    let (asked, _) = here.ask(Op::NativeHosts)?;
    let hosts = match &asked {
        Value::Object(fields) => host_looks::asked(fields)?,
        _ => return Err("this oso did not name its hosts".into()),
    };
    if hosts.is_empty() {
        return Ok(Vec::new());
    }
    let looks = there
        .ask(LOOK_HOSTS, asked, Vec::new(), ANSWER_TIME)
        .and_then(|answer| host_looks::answered(&answer, &hosts))
        .map_err(|why| format!("it did not look at the sessions' hosts: {why}"))?;
    let cannot = (looks.iter())
        .filter(|(_, look)| *look == Look::Cannot)
        .map(|(pid, _)| *pid)
        .collect();
    here.ask(Op::HostsLooked(looks))?;
    Ok(cannot)
}

/// Hands the pipes of the `carried` native sessions the export carries running to the new
/// instance, at most [`SESSIONS_A_LINE`] sessions' a line, three each (ADR 0281).
fn hand_over_pipes(
    here: &mut impl Here,
    there: &mut impl There,
    generation: u64,
    carried: usize,
) -> Result<(), String> {
    let mut first = 0;
    while first < carried {
        let count = (carried - first).min(SESSIONS_A_LINE);
        let (_, pipes) = here.ask(Op::HandOverPipes {
            generation,
            first,
            count,
        })?;
        if pipes.len() != 3 * count {
            return Err(format!(
                "{} pipes were handed over for {count} sessions",
                pipes.len()
            ));
        }
        let fields = json!({ "first": first, "count": count });
        there
            .ask(TAKE_PIPES, fields, pipes, HOLD_TIME)
            .map_err(|why| format!("the new oso did not take the sessions' pipes: {why}"))?;
        first += count;
    }
    Ok(())
}

mod start;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub use start::{Before, Undo};
pub use start::{Start, spawn};
#[cfg(test)]
use start::{app_marker, inherited_names};

#[cfg(test)]
mod tests;
