//! How `oso mcp` reaches oso (ADR 0085): which instance it connects to, and the connection to
//! its agent channel or its sessions' socket (ADR 0165, step 2), spoken to only if it is oso.
//!
//! Must not depend on: the bridge's JSON-RPC; this only connects and carries calls.

use std::io::{self, BufReader, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use oso_platform::control::{ControlDir, ControlStream, Socket};
use serde_json::{Value, json};

use super::super::wire::{parse_response, read_bounded_line};
use super::{Failed, Link, PROBE_EVERY, follower, permission, say};

/// How long a call's read waits before it looks whether the call was cut, and reads again.
/// A cut shuts down only the bridge's writing: on macOS a shutdown of both halves may not wake
/// the read while oso writes, and clears its timeout (ADR 0312, "Reading a connection").
const LOOK_AGAIN: Duration = Duration::from_millis(500);

/// The channel of a running oso, over its socket.
pub(super) struct SocketLink {
    writer: ControlStream,
    reader: BufReader<Cuttable>,
    /// Set by the closer: the call waiting ends at its read's next look.
    cut: Arc<AtomicBool>,
    next_id: u64,
}

impl SocketLink {
    /// A link over `stream`, a connection to oso already checked.
    fn over(stream: ControlStream) -> io::Result<Self> {
        let reading = stream.try_clone()?;
        reading.set_read_timeout(Some(LOOK_AGAIN))?;
        let cut = Arc::new(AtomicBool::new(false));
        Ok(Self {
            writer: stream,
            reader: BufReader::new(Cuttable {
                stream: reading,
                cut: Arc::clone(&cut),
            }),
            cut,
            next_id: 1,
        })
    }
}

/// A link's reading half: it reads again after each [`LOOK_AGAIN`] until oso answers or
/// closes, or the call is cut.
struct Cuttable {
    stream: ControlStream,
    cut: Arc<AtomicBool>,
}

impl Read for Cuttable {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        use io::ErrorKind::{TimedOut, WouldBlock};
        loop {
            if self.cut.load(Ordering::Acquire) {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "the call was cut",
                ));
            }
            match self.stream.read(buf) {
                Err(e) if matches!(e.kind(), WouldBlock | TimedOut) => {}
                read => return read,
            }
        }
    }
}

impl Link for SocketLink {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, Failed> {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({ "id": id, "method": method, "params": params });
        // Not written, it never reached oso; written, it may have run (ADR 0281).
        writeln!(self.writer, "{request}")
            .map_err(|e| Failed::Unreached(format!("the connection to oso broke: {e}")))?;
        let lost = |e: io::Error| Failed::Unknown(format!("the connection to oso broke: {e}"));
        let mut line = Vec::new();
        // The person may take as long as they like to let this connection in.
        if read_bounded_line(&mut self.reader, &mut line).map_err(lost)? == 0 {
            return Err(Failed::Unknown("oso closed the connection".into()));
        }
        if line.last() != Some(&b'\n') {
            return Err(Failed::Broken(
                "oso sent a line longer than a response may be".into(),
            ));
        }
        match parse_response(&String::from_utf8_lossy(&line)) {
            Ok(Ok(result)) => Ok(result),
            Ok(Err(message)) => Err(Failed::Refused(message)),
            Err(why) => Err(Failed::Broken(format!(
                "oso sent what is no response: {why}"
            ))),
        }
    }

    fn closer(&self) -> Option<Box<dyn Fn() + Send>> {
        let stream = self.writer.try_clone().ok()?;
        let cut = Arc::clone(&self.cut);
        // oso reads the end of the bridge's lines at once, and the read here keeps its timeout.
        Some(Box::new(move || {
            cut.store(true, Ordering::Release);
            stream.shutdown_write();
        }))
    }
}

/// Which instance the bridge connects to, and when it last looked through them all.
pub(super) struct Target {
    /// The instance `--pid` named, or the one connected to last.
    pid: Option<u32>,
    /// Whether `pid` came from `--pid`: the bridge then never looks for another.
    given: bool,
    /// When the bridge last looked through every instance's socket and found none to use, and
    /// what it told the agent.
    probed: Option<(Instant, String)>,
}

impl Target {
    pub(super) fn new(pid: Option<u32>) -> Self {
        Self {
            pid,
            given: pid.is_some(),
            probed: None,
        }
    }

    /// Connects with `connect` to the instance it knows, or else to the only one whose channel
    /// is on. It looks for that one at most once each [`PROBE_EVERY`], and in between tells
    /// the agent what it found last. What goes wrong is said in full on stderr, and to the
    /// agent in fixed words.
    ///
    /// An instance `--pid` named that has gone may have been replaced by a restart (`oso dev`, `oso-restart`):
    /// `follows` names the one that took over from it, if one did (ADR 0120, step 11), and
    /// the bridge goes on with that one.
    pub(super) fn connect<S>(
        &mut self,
        now: Instant,
        mut connect: impl FnMut(Option<u32>) -> io::Result<(u32, S)>,
        follows: impl FnOnce(u32) -> Option<u32>,
    ) -> Result<(u32, S), String> {
        if let Some(pid) = self.pid {
            match connect(Some(pid)) {
                Ok(found) => return Ok(found),
                Err(e) => {
                    say(&format!("connecting to pid {pid}: {e}"));
                    if self.given {
                        if let Some(next) = follows(pid)
                            && let Ok(found) = connect(Some(next))
                        {
                            say(&format!("pid {pid} has gone; pid {next} took over from it"));
                            self.pid = Some(next);
                            return Ok(found);
                        }
                        return Err(told(&e, true));
                    }
                    // It has gone, as when oso restarts.
                    self.pid = None;
                }
            }
        }
        if let Some((at, told)) = &self.probed
            && now.saturating_duration_since(*at) < PROBE_EVERY
        {
            return Err(told.clone());
        }
        match connect(None) {
            Ok((pid, stream)) => {
                self.pid = Some(pid);
                self.probed = None;
                Ok((pid, stream))
            }
            Err(e) => {
                say(&format!("connecting: {e}"));
                let told = told(&e, false);
                self.probed = Some((now, told.clone()));
                Err(told)
            }
        }
    }
}

/// Whether a restart is likely to have taken away the instance `pid`, which `--pid` named: it
/// still runs, its channel off while it hands over, or a follows record names one that took
/// over from it (ADR 0281). It writes nothing.
pub(super) fn restart_likely(pid: u32) -> bool {
    matches!(oso_platform::process::start_time(pid), Ok(Some(_))) || follower(pid).is_some()
}

/// What the agent is told when connecting fails with `e`; `given` if `--pid` named the
/// instance. No process IDs or paths.
fn told(e: &io::Error, given: bool) -> String {
    if e.kind() == io::ErrorKind::InvalidInput && !given {
        "several oso instances have the agent channel on; the person starts oso mcp with --pid to choose one".into()
    } else if given {
        "the oso instance chosen with --pid does not have the agent channel on; the person turns it on with M-x agent-channel-start".into()
    } else {
        "no oso instance has the agent channel on; the person turns it on with M-x agent-channel-start".into()
    }
}

/// Connects to `socket`, the agent channel's or the sessions', of the instance `target` says. Only an oso that runs this
/// program, and is the process that owns the socket, is spoken to: another process of the
/// same user could listen in its place.
pub(super) fn connect(target: &mut Target, socket: Socket) -> Result<Box<dyn Link>, String> {
    let (found, stream) = target
        .connect(
            Instant::now(),
            |pid| ControlDir::open_existing()?.connect(socket, pid),
            follower,
        )
        .map_err(|told| match socket {
            Socket::Session => permission::NOT_HOSTED.to_owned(),
            _ => told,
        })?;
    let peer = stream.peer();
    let is_oso = peer.runs_this_program
        && peer
            .process
            .as_ref()
            .is_some_and(|process| process.pid() == found);
    if !is_oso {
        say(&format!(
            "the {socket:?} socket of pid {found} is served by a process that is not this oso"
        ));
        if !target.given {
            target.pid = None;
        }
        return Err(match socket {
            Socket::Session => "the sessions' socket is served by something other than oso",
            _ => "the agent channel's socket is served by something other than oso; ask the person",
        }
        .into());
    }
    let link = SocketLink::over(stream).map_err(|e| e.to_string())?;
    Ok(Box::new(link))
}

#[cfg(all(test, unix))]
mod tests;
