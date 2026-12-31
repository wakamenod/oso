//! Calls to an emulator's interface, as runs of curl (ADR 0380, step 3), the look at who listens there
//! before each, and the end of each run.
//!
//! Must not depend on: which emulators there are, or what the answers mean.
//!
//! - curl gets `-q --config /dev/fd/3` and nothing else. The address and the token are in the
//!   configuration, which goes through a pipe: arguments can be read by others. `-q` keeps it from
//!   reading the person's own configuration.
//! - The address is `127.0.0.1`, fixed here. No proxy, no other protocol, no redirect. curl gets the
//!   base variables of `oso_platform::process` alone, and no proxy's among them.
//! - **Before each curl, `lsof` says whether the emulator's own process listens there.** The configuration is
//!   made of a [`Reached`] alone, so the token goes to no other program that has the port.
//! - What is asked goes to its standard input, so no file is written.
//! - [`Curls`] holds every run, three of curl at most. A run ends with its [`Running`], and all of them with
//!   [`AtTheEnd`], after which none starts: whatever else hangs or fell, the helper leaves none.
//! - Of what curl says only its exit code and the interface's status come out, never its words.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::process::{ChildStderr, ChildStdin, ChildStdout};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

use oso_platform::process::{Child, Executable, PassedFd, Sink, Source, Spawn, spawn};

use super::found::{Found, Reached, Unreached};
use super::wire::{self, MAX_ANSWER, framed};

/// Where the calls are.
const SERVICE: &str = "/android.emulation.control.EmulatorController/";

/// How long a short call may take, and how much longer a curl that does not keep to it.
const LIMIT: Duration = Duration::from_secs(5);
const BACKSTOP: Duration = Duration::from_secs(1);

/// How long `lsof` may take. It takes under a tenth of a second.
const LOOKS: Duration = Duration::from_secs(5);

/// The most runs of curl at a time: the picture's, the one that takes its place, and the input's.
const MOST: usize = 3;

/// The most bytes of curl's configuration. A pipe holds as much on every system, so writing it
/// waits for nobody.
const MAX_CONFIG: usize = 4096;

/// How long a curl that closed its output has to end.
const GRACE: Duration = Duration::from_millis(200);

/// The most bytes read of what curl adds, which is the interface's status, and of what `lsof` says.
const MAX_SAID: u64 = 4096;

/// How long a call may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lasts {
    /// [`LIMIT`], and at most so many bytes.
    Short(usize),
    /// As long as somebody listens.
    On,
    /// As long as somebody speaks: it sends what comes to its standard input as that comes.
    Sends,
}

/// How a call ended that did not go well.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    /// Nothing answers at the port.
    Nobody,
    /// The emulator listens on another address than the one that is called.
    Elsewhere,
    /// Who listens there is not known.
    Unsure,
    /// It took too long.
    Late,
    /// The interface wants another token.
    Refused,
    /// It does not know the call.
    Unknown,
    /// What came is no answer.
    Wrong,
    /// Another end, with no reason given.
    Ended,
    /// curl did not start.
    NoCurl,
}

impl Failure {
    /// Of curl's exit `code` and what it `said`, the interface's status.
    pub(super) fn of(code: Option<i32>, said: &str) -> Self {
        // An older curl does not know how to tell the status, and gives other text.
        match (code, said.trim()) {
            (Some(7), _) => Self::Nobody,
            (Some(28), _) => Self::Late,
            (_, "16") => Self::Refused,
            (_, "12") => Self::Unknown,
            _ => Self::Ended,
        }
    }

    /// Whether the emulator cannot be reached, whatever it is asked.
    pub(super) fn shuts(self) -> bool {
        matches!(self, Self::Nobody | Self::Elsewhere | Self::Unsure)
    }

    /// In words, for the pane's header.
    pub(super) fn words(self) -> &'static str {
        match self {
            Self::Nobody => "nothing answers at the emulator's port",
            Self::Elsewhere => "another program may have the emulator's port",
            Self::Unsure => "it is not known who listens at the emulator's port",
            Self::Late => "the emulator did not answer in time",
            Self::Refused => "the emulator refused its own token",
            Self::Unknown => "this emulator does not know the call",
            Self::Wrong => "the emulator sent what cannot be read",
            Self::Ended => "the emulator ended the call and gave no reason",
            Self::NoCurl => "curl could not be started",
        }
    }
}

impl From<Unreached> for Failure {
    fn from(why: Unreached) -> Self {
        match why {
            Unreached::Nowhere => Self::Nobody,
            Unreached::Elsewhere => Self::Elsewhere,
            Unreached::Unsure => Self::Unsure,
        }
    }
}

/// The runs of curl, which speak to emulators, and of `lsof`, which looks who would be spoken to.
#[derive(Clone)]
pub struct Curls {
    program: Executable,
    lsof: Executable,
    /// How long that may take: [`LOOKS`].
    looks: Duration,
    held: Arc<Mutex<Held>>,
}

#[derive(Default)]
struct Held {
    runs: Vec<(u64, Child)>,
    /// Which of them are curl's.
    curls: Vec<u64>,
    next: u64,
    /// None starts any more.
    over: bool,
}

impl Curls {
    /// Of the curl at `program` and of `lsof`.
    pub fn new(program: Executable, lsof: Executable) -> Self {
        Self {
            program,
            lsof,
            looks: LOOKS,
            held: Arc::default(),
        }
    }

    /// Ends every run once what this gives goes, also when the thread that has it falls. That reaches
    /// the runs of a thread that hangs too.
    pub fn at_the_end(&self) -> AtTheEnd {
        AtTheEnd(self.clone())
    }

    /// Ends every run, and lets none start.
    fn end(&self) {
        let mut held = self.held();
        held.over = true;
        for (_, mut child) in held.runs.drain(..) {
            kill(&mut child);
        }
    }

    /// Makes the call `method` with `message` to `found`, and gives its answer.
    pub(super) fn call(
        &self,
        found: &Found,
        method: &str,
        message: &[u8],
    ) -> Result<Vec<u8>, Failure> {
        self.call_for(found, method, message, MAX_ANSWER)
    }

    /// The same of an answer of at most `most` bytes.
    pub(super) fn call_for(
        &self,
        found: &Found,
        method: &str,
        message: &[u8],
        most: usize,
    ) -> Result<Vec<u8>, Failure> {
        let (running, asks, out) = self.start(found, method, Lasts::Short(most))?;
        says(asks, message);
        let (give, given) = mpsc::channel();
        let reads = move || {
            let mut answer = Vec::new();
            let read = wire::next(&mut { out.answer }, &mut answer, most);
            let _ = give.send((read.map(|there| there.then_some(answer)), said(out.status)));
        };
        std::thread::Builder::new()
            .spawn(reads)
            .map_err(|_| Failure::NoCurl)?;
        // `running` goes at the end of this, and its curl with it.
        match given.recv_timeout(LIMIT + BACKSTOP) {
            Err(_) => Err(Failure::Late),
            Ok((Err(_), _)) => Err(Failure::Wrong),
            Ok((Ok(answer), said)) => match (running.ended(), answer) {
                // An older curl gives other text than a number here.
                (Some(0), Some(answer)) if said.parse().unwrap_or(0) == 0 => Ok(answer),
                (code, _) => Err(Failure::of(code, &said)),
            },
        }
    }

    /// Starts a call of `method` with `message` whose answers come until somebody ends it.
    pub(super) fn stream(
        &self,
        found: &Found,
        method: &str,
        message: &[u8],
    ) -> Result<(Running, Out), Failure> {
        let (running, asks, out) = self.start(found, method, Lasts::On)?;
        says(asks, message);
        Ok((running, out))
    }

    /// Starts a call of `method` that takes messages until its input is closed. Each goes there
    /// [`framed`].
    pub(super) fn input(
        &self,
        found: &Found,
        method: &str,
    ) -> Result<(Running, ChildStdin, Out), Failure> {
        self.start(found, method, Lasts::Sends)
    }

    fn start(
        &self,
        found: &Found,
        method: &str,
        lasts: Lasts,
    ) -> Result<(Running, ChildStdin, Out), Failure> {
        let config = config(&self.reaches(found)?, method, lasts);
        let mut held = self.held();
        let runs = |of: &&u64| held.runs.iter().any(|(number, _)| number == *of);
        if held.over || held.curls.iter().filter(runs).count() >= MOST {
            return Err(Failure::NoCurl);
        }
        let mut child = begin(&self.program, &config).map_err(|_| Failure::NoCurl)?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let running = self.hold(&mut held, child);
        held.curls.push(running.number);
        drop(held);
        let (Some(asks), Some(answer), Some(status)) = pipes else {
            return Err(Failure::NoCurl);
        };
        Ok((running, asks, Out { answer, status }))
    }

    /// Looks whether `found`'s own process listens where curl would call it.
    fn reaches<'a>(&self, found: &'a Found) -> Result<Reached<'a>, Failure> {
        let mut held = self.held();
        if held.over {
            return Err(Failure::NoCurl);
        }
        let args = Reached::asks(found).map(OsString::from);
        let mut child = look(&self.lsof, &args).map_err(|_| Failure::Unsure)?;
        let wrote = child.stdout.take();
        let running = self.hold(&mut held, child);
        drop(held);
        let wrote = wrote.ok_or(Failure::Unsure)?;
        let (give, given) = mpsc::channel();
        let reads = move || {
            let mut text = String::new();
            let read = wrote.take(MAX_SAID + 1).read_to_string(&mut text);
            let _ = give.send(read.map(|_| text));
        };
        std::thread::Builder::new()
            .spawn(reads)
            .map_err(|_| Failure::Unsure)?;
        // `running` goes at the end of this, and its `lsof` with it.
        match given.recv_timeout(self.looks) {
            Ok(Ok(text)) if text.len() as u64 <= MAX_SAID => {
                Ok(Reached::of(found, running.ended(), &text)?)
            }
            _ => Err(Failure::Unsure),
        }
    }

    /// Holds `child`, which ends with what this gives.
    fn hold(&self, held: &mut Held, child: Child) -> Running {
        let number = held.next;
        held.next += 1;
        held.runs.push((number, child));
        let Held { runs, curls, .. } = held;
        curls.retain(|curl| runs.iter().any(|(run, _)| run == curl));
        Running {
            number,
            curls: self.clone(),
        }
    }

    /// How many run.
    #[cfg(test)]
    pub(super) fn running(&self) -> usize {
        self.held().runs.len()
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Ends the runs of its [`Curls`] as it goes.
pub struct AtTheEnd(Curls);

impl Drop for AtTheEnd {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// What a run gives.
pub(super) struct Out {
    /// The answers' bytes.
    pub(super) answer: ChildStdout,
    /// The interface's status, at the end.
    pub(super) status: ChildStderr,
}

/// A run of curl or of `lsof`, which ends with this.
pub(super) struct Running {
    number: u64,
    curls: Curls,
}

impl Running {
    /// The exit code of a run whose output ended: it has a moment to go by itself. `None` if a
    /// signal ended it.
    pub(super) fn ended(&self) -> Option<i32> {
        let until = Instant::now() + GRACE;
        loop {
            let mut held = self.curls.held();
            let at = held.runs.iter().position(|(of, _)| *of == self.number)?;
            if let Ok(Some(status)) = held.runs[at].1.try_wait() {
                held.runs.swap_remove(at);
                return status.code();
            }
            if Instant::now() > until {
                return None;
            }
            drop(held);
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut held = self.curls.held();
        if let Some(at) = held.runs.iter().position(|(of, _)| *of == self.number) {
            let (_, mut child) = held.runs.swap_remove(at);
            drop(held);
            kill(&mut child);
        }
    }
}

/// Says `message`, the only one, to a call.
fn says(mut asks: ChildStdin, message: &[u8]) {
    // It fails only if curl is gone already, which its end says better.
    let _ = asks.write_all(&framed(message));
}

/// Ends `child` and reaps it, which takes no time after a KILL.
fn kill(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// What curl added, read to its end.
pub(super) fn said(status: ChildStderr) -> String {
    let mut said = Vec::new();
    let _ = status.take(MAX_SAID).read_to_end(&mut said);
    String::from_utf8_lossy(&said).trim().to_owned()
}

/// Starts `lsof` with `args`.
fn look(lsof: &Executable, args: &[OsString]) -> io::Result<Child> {
    spawn(&Spawn {
        executable: lsof,
        args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
}

/// Starts curl with `config`.
fn begin(program: &Executable, config: &str) -> io::Result<Child> {
    if config.len() > MAX_CONFIG {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let (reads, mut writes) = io::pipe()?;
    writes.write_all(config.as_bytes())?;
    drop(writes);
    let args = ["-q", "--config", "/dev/fd/3"].map(OsString::from);
    spawn(&Spawn {
        executable: program,
        args: &args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Piped,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        // In the helper's own group: who ends that ends this too.
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: Some(PassedFd::new(reads.as_fd())),
        args_logged: true,
    })
}

/// curl's configuration for a call. Only options that the curl of macOS 11 has; what it does not know
/// in `write-out` it writes as it stands, which is no status.
fn config(reached: &Reached<'_>, method: &str, lasts: Lasts) -> String {
    let limits = match lasts {
        Lasts::Short(most) => format!("max-time = {}\nmax-filesize = {}\n", LIMIT.as_secs(), most),
        Lasts::On | Lasts::Sends => String::new(),
    };
    // With `.` curl sends what there is, and with `@-` only once it has all.
    let asks = match lasts {
        Lasts::Sends => "request = \"POST\"\nupload-file = \".\"",
        Lasts::Short(_) | Lasts::On => "data-binary = \"@-\"",
    };
    format!(
        "silent\nno-buffer\ngloboff\n{limits}connect-timeout = {}\n\
         noproxy = \"*\"\nproto = \"=http\"\nmax-redirs = 0\nhttp2-prior-knowledge\n\
         header = \"content-type: application/grpc\"\nheader = \"te: trailers\"\nheader = \"expect:\"\n\
         header = \"authorization: Bearer {}\"\n\
         {asks}\nwrite-out = \"%{{stderr}}%header{{grpc-status}}\"\n\
         url = \"http://127.0.0.1:{}{SERVICE}{method}\"\n",
        LIMIT.as_secs(),
        reached.token(),
        reached.port(),
    )
}

#[cfg(test)]
mod tests;
