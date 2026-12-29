//! How `oso mcp` reaches oso (ADR 0085): which instance it connects to, and the connection to
//! its agent channel or its sessions' socket (ADR 0165, step 2), spoken to only if it is oso.
//!
//! Must not depend on: the bridge's JSON-RPC; this only connects and carries calls.

use std::io::{self, BufReader, Write};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use oso_platform::control::{ControlDir, ControlStream, Cut, Rereading, Socket};
use serde_json::{Value, json};

use super::super::wire::{parse_response, read_bounded_line};
use super::{Failed, Link, PROBE_EVERY, follower, permission, say};

/// How long the reading thread waits before it reads again, for an end macOS did not wake it
/// for (ADR 0312, "Reading a connection"). A call that is cut does not wait for it.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// How long a request that could not be written waits for what oso said before it hung up.
const LAST_WORDS: Duration = Duration::from_secs(1);

/// What the reading thread hands a call, or the closer does to end it.
enum Came {
    /// A line oso sent, with its newline unless it was longer than one may be.
    Line(Vec<u8>),
    /// No line comes any more, and why.
    End(String),
}

/// How the connection ended, and what is told once oso ended it.
#[derive(Default)]
struct End {
    /// This side ended it, which nobody is told.
    cut: bool,
    over: bool,
    told: Option<Box<dyn FnOnce() + Send>>,
}

/// Ends the reading of `cut`, and oso reads the end of the bridge's lines at once.
fn close(cut: &Cut, end: &Mutex<End>) {
    end.lock().unwrap_or_else(PoisonError::into_inner).cut = true;
    cut.cut();
}

/// The channel of a running oso, over its socket. A thread of its own reads it, so that its end
/// is heard between calls too.
pub(super) struct SocketLink {
    writer: ControlStream,
    /// What the reading thread read. One line waits at most: oso sends one for each request.
    lines: mpsc::Receiver<Came>,
    /// The closer's way to end the call waiting on `lines` at once.
    ends: mpsc::SyncSender<Came>,
    /// What [`close`] ends the reading with.
    cut: Cut,
    end: Arc<Mutex<End>>,
    next_id: u64,
}

/// Settles who ended the reading, and returns what is told if it was oso.
fn settle(end: &Mutex<End>) -> Option<Box<dyn FnOnce() + Send>> {
    let mut end = end.lock().unwrap_or_else(PoisonError::into_inner);
    end.over = !end.cut;
    end.told.take().filter(|_| !end.cut)
}

/// Reads `reading` line by line into `lines`, until it ends or nobody takes them, and tells
/// `end` if it was oso that ended it.
fn read(reading: Rereading, lines: &mpsc::SyncSender<Came>, end: &Mutex<End>) {
    let mut reader = BufReader::new(reading);
    loop {
        let mut line = Vec::new();
        let came = match read_bounded_line(&mut reader, &mut line) {
            Ok(0) => Came::End("oso closed the connection".into()),
            Ok(_) => Came::Line(line),
            Err(e) => Came::End(format!("the connection to oso broke: {e}")),
        };
        // A line too long is the last one read: what follows it is no line of its own.
        let last = !matches!(&came, Came::Line(line) if line.last() == Some(&b'\n'));
        // Settled first: the call that takes the end drops the link, which is a cut. Told
        // after: the bridge hears it only once that call has ended.
        let told = if last { settle(end) } else { None };
        let gone = lines.send(came).is_err();
        if let Some(told) = told {
            told();
        }
        if gone || last {
            return;
        }
    }
}

impl SocketLink {
    /// Writes `request`. If oso turned the connection away meanwhile and hung up, what it said
    /// is returned: it answers no request, but says why this one did not run.
    fn write(&mut self, request: &Value) -> Result<Option<Vec<u8>>, Failed> {
        // Not written, it never reached oso; written, it may have run (ADR 0281).
        let Err(e) = writeln!(self.writer, "{request}") else {
            return Ok(None);
        };
        match self.lines.recv_timeout(LAST_WORDS) {
            Ok(Came::Line(line)) => Ok(Some(line)),
            _ => Err(Failed::Unreached(format!(
                "the connection to oso broke: {e}"
            ))),
        }
    }

    /// A link over `stream`, a connection to oso already checked.
    fn over(stream: ControlStream) -> io::Result<Self> {
        let (reading, cut) = stream.rereading(LOOK_AGAIN)?;
        let (ends, lines) = mpsc::sync_channel(1);
        let end = Arc::<Mutex<End>>::default();
        let (sends, ending) = (ends.clone(), Arc::clone(&end));
        std::thread::Builder::new()
            .name("oso-mcp-read".into())
            .spawn(move || read(reading, &sends, &ending))?;
        Ok(Self {
            writer: stream,
            lines,
            ends,
            cut,
            end,
            next_id: 1,
        })
    }
}

impl Link for SocketLink {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, Failed> {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({ "id": id, "method": method, "params": params });
        // Between calls oso says only that it turns the connection away, or its end: this
        // request then never reached it.
        let early = match self.lines.try_recv() {
            Ok(Came::End(why)) => return Err(Failed::Unreached(why)),
            Ok(Came::Line(line)) => Some(line),
            Err(_) => self.write(&request)?,
        };
        // The person may take as long as they like to let this connection in.
        let line = match early.map_or_else(|| self.lines.recv(), |line| Ok(Came::Line(line))) {
            Ok(Came::Line(line)) => line,
            Ok(Came::End(why)) => return Err(Failed::Unknown(why)),
            Err(_) => return Err(Failed::Unknown("oso closed the connection".into())),
        };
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
        let (cut, ends, end) = (self.cut.clone(), self.ends.clone(), Arc::clone(&self.end));
        Some(Box::new(move || {
            close(&cut, &end);
            // No room: a line waits, which ends the call as well.
            let _ = ends.try_send(Came::End("the call was cut".into()));
        }))
    }

    fn on_end(&mut self, told: Box<dyn FnOnce() + Send>) -> bool {
        let mut end = self.end.lock().unwrap_or_else(PoisonError::into_inner);
        if !end.over {
            end.told = Some(told);
        }
        end.over
    }
}

impl Drop for SocketLink {
    /// oso reads the end at once, though the reading thread still holds the connection.
    fn drop(&mut self) {
        close(&self.cut, &self.end);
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
