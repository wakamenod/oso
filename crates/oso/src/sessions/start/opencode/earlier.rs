//! A second, short-lived opencode that reads a conversation's earlier turns (ADR 0341, step 7.4): the one at work is
//! never asked, as a load there ends its subagents.
//!
//! Must not depend on: `app` or the UI thread; it blocks its thread for up to [`WITHIN`] and [`ENDS`].
//!
//! - **It spawns two processes,** one after the other, each only while the project's trust stands: `--version`, run
//!   directly, then `acp` through the person's login shell, as each start is, since a login profile may say where
//!   opencode keeps its data. The path is an argument of the shell's, never in its text.
//! - **The program is the one that the opencode at work runs,** as the system names it. Another version is not
//!   started: it could change the database that the one at work has open. The version is compared again once it
//!   greets, before anything is asked of it.
//! - **It is given nothing of the person's** (`config::reading`): no plugin, no server and no model. What it asks is
//!   refused. It is sent `initialize` and `session/load`, never a message.
//! - **It ends with this call,** however that returns: its input closes, its group gets `SIGTERM`, and after
//!   [`ENDS`] `SIGKILL`.

use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use oso_platform::privacy::PrivateDir;
use oso_platform::process::{self, Carried, Child, Executable, Signal, Sink, Source, Spawn};

use crate::sessions::driver::acp::connection::Sent;
use crate::sessions::driver::acp::handshake;
use crate::sessions::driver::event::MAX_LINE;
use crate::sessions::driver::opencode::begin;
use crate::sessions::driver::opencode::config::{self, ARGUMENTS, FILE_VARIABLE};
use crate::sessions::driver::opencode::reader::loading::Loaded;
use crate::sessions::driver::opencode::reader::{Own, Reader, Start, Told};
use crate::sessions::launch;

/// How long the reading may take, and how long the version.
const WITHIN: Duration = Duration::from_secs(30);
const VERSION_WITHIN: Duration = Duration::from_secs(5);
/// How long a process that was told to end has before `SIGKILL`.
const ENDS: Duration = Duration::from_secs(2);
/// How often one that ends is looked at.
const POLL: Duration = Duration::from_millis(20);
/// The most read of what `--version` prints.
const MAX_VERSION: u64 = 4 << 10;
/// The lines read ahead of the reader.
const AHEAD: usize = 16;
/// The directory in oso's state that opencode takes for the person's configuration: nothing is in it.
const EMPTY: &str = "opencode-no-config";

/// What is read, and of which process.
#[derive(Debug)]
pub struct Ask {
    /// The opencode at work, as its host proved it, and the version it said.
    pub process: Carried,
    pub version: String,
    pub conversation: String,
    pub directory: PathBuf,
    pub project: Option<PathBuf>,
    /// The person's login shell, and the names of the variables a start passes on.
    pub shell: Executable,
    pub env: (Vec<String>, Vec<String>),
    /// oso's state directory.
    pub state: PathBuf,
}

/// Why nothing was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// The project's trust ended.
    NotTrusted,
    /// The program of the opencode at work cannot be told, is gone, or is another's, as of a script.
    NoProgram,
    /// The program is of another version now.
    Updated,
    /// opencode refused the load.
    Refused,
    /// It did not start, did not answer in time, or said what does not read.
    Failed,
}

/// The turns read, or why none.
pub type Answer = Result<Loaded, Missing>;

/// Reads what `ask` says, while `trusted`.
///
/// # Errors
///
/// Why nothing was read.
pub fn read(ask: &Ask, trusted: impl Fn() -> bool) -> Answer {
    let program = ask.process.program().map_err(|e| {
        log::info!("earlier turns: the program of the opencode at work is not known: {e}");
        Missing::NoProgram
    })?;
    read_with(&program, ask, trusted, WITHIN)
}

fn read_with(
    program: &Path,
    ask: &Ask,
    trusted: impl Fn() -> bool,
    within: Duration,
) -> Result<Loaded, Missing> {
    let program = Executable::absolute(program).map_err(|_| Missing::NoProgram)?;
    let empty = empty(&ask.state).map_err(failed("its empty configuration is not in place"))?;
    if !trusted() {
        return Err(Missing::NotTrusted);
    }
    let version = version(&program, &empty)?;
    if version != ask.version {
        return Err(Missing::Updated);
    }
    if !trusted() {
        return Err(Missing::NotTrusted);
    }
    load(&program, ask, &empty, within)
}

/// The directory of `state` with nothing in it, this user's alone, made if it is not there.
fn empty(state: &Path) -> std::io::Result<PathBuf> {
    let empty = PrivateDir::open(state.join(EMPTY))?.path().to_owned();
    // What somebody put there would be the person's configuration for it.
    if std::fs::read_dir(&empty)?.next().is_some() {
        return Err(std::io::Error::other("it is not empty"));
    }
    Ok(empty)
}

/// The version `program` says it is.
fn version(program: &Executable, empty: &Path) -> Result<String, Missing> {
    let mut child = Ending(
        process::spawn(&Spawn {
            executable: program,
            args: &["--version".into()],
            cwd: Some(empty),
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: true,
            set: &[(config::NO_UPDATE_VARIABLE, OsStr::new("1"))],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .map_err(failed("its version was not asked"))?,
    );
    let out = child.0.stdout.take().ok_or(Missing::Failed)?;
    let (sender, receiver) = sync_channel(1);
    on_a_thread(move || {
        let mut said = Vec::new();
        let _ = out.take(MAX_VERSION).read_to_end(&mut said);
        let _ = sender.send(said);
    })?;
    let said = receiver.recv_timeout(VERSION_WITHIN).map_err(|_| {
        log::info!("earlier turns: opencode did not say its version in time");
        Missing::Failed
    })?;
    let said = String::from_utf8_lossy(&said);
    // Another program's, such as the interpreter of a script, says another name or none.
    let mut words = said.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some("opencode"), Some(version), None) => {
            Ok(version.strip_prefix('v').unwrap_or(version).to_owned())
        }
        _ => Err(Missing::NoProgram),
    }
}

/// The turns that `program`, started for this, sends of the conversation.
fn load(
    program: &Executable,
    ask: &Ask,
    empty: &Path,
    within: Duration,
) -> Result<Loaded, Missing> {
    let until = Instant::now() + within;
    let directory = ask.directory.to_str().ok_or(Missing::Failed)?;
    let set = config::reading(empty).map_err(|_| Missing::Failed)?;
    let set: Vec<(&str, &OsStr)> = (set.iter())
        .map(|(name, value)| (name.as_str(), value.as_os_str()))
        .collect();
    let mut own: Vec<&str> = set.iter().map(|(name, _)| *name).collect();
    own.push(FILE_VARIABLE);
    let names = launch::opencode_inherit(&ask.env.0, &ask.env.1, &own);
    let inherit: Vec<&str> = names.iter().map(String::as_str).collect();
    let args = ARGUMENTS.map(OsString::from).to_vec();
    let project = ask.project.as_deref();
    let launch = launch::launch_opencode(&ask.shell, Some(program), args, project)
        .map_err(|_| Missing::Failed)?;
    let mut child = Ending(
        process::spawn(&Spawn {
            executable: &launch.program,
            args: &launch.args,
            cwd: Some(&ask.directory),
            project,
            inherit: &inherit,
            stdin: Source::Piped,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: true,
            set: &set,
            terminal: None,
            pass_fd: None,
            // The project's path is among them.
            args_logged: false,
        })
        .map_err(failed("the opencode that reads them did not start"))?,
    );
    let out = child.0.stdout.take().ok_or(Missing::Failed)?;
    let mut to = child.0.stdin.take().ok_or(Missing::Failed)?;
    let lines = lines(out)?;
    let mut reader = Reader::new(directory.to_owned(), Some(ask.conversation.clone()))
        .with_earlier(true)
        .starting(None);
    let greeting = |id| handshake::initialize(id, env!("CARGO_PKG_VERSION"), None);
    let (_, line) = reader
        .send(Sent::Initialize, greeting)
        .ok_or(Missing::Failed)?;
    // Short, so that a pipe that nothing reads holds them. Each ends its line itself.
    let mut write = |line: String| {
        let written = to.write_all(line.as_bytes()).and_then(|()| to.flush());
        written.map_err(failed("the opencode that reads them takes nothing"))
    };
    write(line)?;
    loop {
        let line = next(&lines, until)?;
        let gave = reader.take(crate::sessions::driver::acp::parse(&line));
        if !reader.version().is_empty() && reader.version() != ask.version {
            return Err(Missing::Updated);
        }
        for line in gave.reply {
            write(line)?;
        }
        for told in gave.told {
            match told {
                Told::Own(Own::Loaded(loaded)) => return Ok(*loaded),
                Told::Own(Own::Start(Start::Waits)) => {
                    std::thread::sleep(
                        begin::AGAIN.min(until.saturating_duration_since(Instant::now())),
                    );
                    write(reader.again().ok_or(Missing::Failed)?)?;
                }
                Told::Own(Own::Start(Start::Failed(_))) => {
                    log::info!("earlier turns: opencode refused the load");
                    return Err(Missing::Refused);
                }
                _ => {}
            }
        }
    }
}

/// The next line, before `until`.
fn next(lines: &Receiver<Vec<u8>>, until: Instant) -> Result<Vec<u8>, Missing> {
    let left = until.saturating_duration_since(Instant::now());
    lines.recv_timeout(left).map_err(|e| {
        let why = match e {
            RecvTimeoutError::Timeout => "did not answer in time",
            RecvTimeoutError::Disconnected => "ended, or wrote a line that is too long",
        };
        log::info!("earlier turns: the opencode that reads them {why}");
        Missing::Failed
    })
}

/// The lines of `out`, read on a thread that ends with it or with what takes them, or at one longer than
/// [`MAX_LINE`].
fn lines(out: impl Read + Send + 'static) -> Result<Receiver<Vec<u8>>, Missing> {
    let (sender, receiver) = sync_channel(AHEAD);
    let limit = u64::try_from(MAX_LINE).unwrap_or(u64::MAX);
    on_a_thread(move || {
        let mut out = BufReader::new(out);
        loop {
            let mut line = Vec::new();
            match (&mut out).take(limit + 1).read_until(b'\n', &mut line) {
                Ok(read) if read > 0 && line.last() == Some(&b'\n') => {}
                _ => return,
            }
            line.pop();
            if sender.send(line).is_err() {
                return;
            }
        }
    })?;
    Ok(receiver)
}

fn on_a_thread(run: impl FnOnce() + Send + 'static) -> Result<(), Missing> {
    let named = std::thread::Builder::new().name("oso-opencode-earlier".into());
    named
        .spawn(run)
        .map(drop)
        .map_err(failed("no thread reads it"))
}

/// Logs `what` failed and why.
fn failed(what: &'static str) -> impl Fn(std::io::Error) -> Missing {
    move |e| {
        log::info!("earlier turns: {what}: {e}");
        Missing::Failed
    }
}

/// A process that ends as this is dropped, with what it started.
struct Ending(Child);

impl Drop for Ending {
    fn drop(&mut self) {
        let child = &mut self.0;
        drop(child.stdin.take());
        // Its group's id stays its own until it is reaped.
        let _ = child.signal_group(Signal::Terminate);
        let until = Instant::now() + ENDS;
        while !child.exited().unwrap_or(true) && Instant::now() < until {
            std::thread::sleep(POLL);
        }
        let _ = child.signal_group(Signal::Kill);
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(all(test, unix))]
mod tests;
