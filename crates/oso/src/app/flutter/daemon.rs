//! `flutter daemon` (ADR 0343, Devices and emulators): found, started, asked and stopped on a
//! thread of its own, `oso-flutter`, which tells the UI of the devices and emulators there are.
//!
//! Must not depend on: the editor or how a frame is drawn; [`Daemon::leave`] alone is for the UI
//! thread, and waits for nothing.
//!
//! - It starts at the person's command only, for a project whose trust is checked here just
//!   before, from the SDK `find` gives, by absolute path. One runs at a time, and serves every
//!   trusted project with the same SDK, so it runs in the SDK's directory, not in a project.
//! - Its output is read on `oso-flutter-read`, a bounded number of pieces waiting, so that a
//!   daemon that writes faster than it is read waits on its pipe. Of its errors, read on
//!   `oso-flutter-err`, the start is kept, to say why it ended.
//! - It is stopped after [`Times::idle`] with no question, for another SDK, and when a project it
//!   served is no longer trusted: its input closes, at which it ends by itself, then `SIGTERM`
//!   and `SIGKILL`. Signals go to it alone, not to its group: an Android emulator it started is
//!   its child, and stays open (the author, 2026-12-23).
//! - The thread sleeps until it is asked, told, or something is due.
//! - Nothing it writes reaches the log.

mod job;
mod pipes;

use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ChildStdin;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::process::{self, Child, Sink, Source, Spawn};

use super::find;
use super::talk::{Heard, Question, Talk};
use super::wire::{self, Lines};
pub(super) use job::{Job, Project};
pub(crate) use job::{Place, Told};
use pipes::Pipes;

/// How often one that is stopping is looked at.
const POLL: Duration = Duration::from_millis(50);

/// The variables a program of the SDK gets on top of the base set (ADR 0343, Safety).
const VARIABLES: [&str; 13] = [
    "FLUTTER_ROOT",
    "PUB_CACHE",
    "PUB_HOSTED_URL",
    "FLUTTER_STORAGE_BASE_URL",
    "ANDROID_HOME",
    "ANDROID_SDK_ROOT",
    "JAVA_HOME",
    "GRADLE_USER_HOME",
    "CHROME_EXECUTABLE",
    "DEVELOPER_DIR",
    "GEM_HOME",
    "GEM_PATH",
    "SSH_AUTH_SOCK",
];

/// How long things may take.
#[derive(Debug, Clone, Copy)]
pub(super) struct Times {
    /// With no question, until it is stopped.
    idle: Duration,
    /// From its input's close to `SIGTERM`, and from that to `SIGKILL`.
    grace: Duration,
    /// Until an emulator asked for is up.
    launch: Duration,
    /// Between two looks for that emulator's device, which may be told of before its emulator is
    /// known.
    look: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(600),
            grace: Duration::from_secs(5),
            launch: Duration::from_secs(180),
            look: Duration::from_secs(5),
        }
    }
}

/// What comes to the thread.
enum Input {
    Job(Job),
    /// The daemon of this number wrote this.
    Out(u64, Vec<u8>),
    /// It wrote all it will.
    Closed(u64),
}

/// The daemons not yet reaped, by their number, shared so that the UI thread can end them.
type Children = Arc<Mutex<Vec<(u64, Child)>>>;

fn locked(children: &Children) -> MutexGuard<'_, Vec<(u64, Child)>> {
    children.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The thread, as the UI holds it.
pub(super) struct Daemon {
    input: Sender<Input>,
    children: Children,
}

impl Daemon {
    /// Starts the thread, which hands `tell` what it finds.
    pub(super) fn start(times: Times, tell: impl Fn(Told) + Send + 'static) -> io::Result<Self> {
        let (input, waiting) = mpsc::channel();
        let children = Children::default();
        let mut keeper = Keeper {
            input: input.clone(),
            children: Arc::clone(&children),
            times,
            tell: Box::new(tell),
            started: 0,
            running: None,
            ending: Vec::new(),
        };
        thread::Builder::new()
            .name("oso-flutter".into())
            .spawn(move || keeper.run(&waiting))?;
        Ok(Self { input, children })
    }

    pub(super) fn send(&self, job: Job) {
        let _ = self.input.send(Input::Job(job));
    }

    /// Asks every daemon to end, at oso's exit, and waits for none: its input closes as oso goes.
    pub(super) fn leave(&self) {
        for (_, child) in locked(&self.children).iter_mut() {
            let _ = child.terminate();
        }
    }
}

/// A daemon that runs.
struct Running {
    number: u64,
    /// What it was started as: another SDK, or other variables, needs another.
    program: PathBuf,
    env: Vec<String>,
    stdin: ChildStdin,
    pipes: Pipes,
    lines: Lines,
    talk: Talk,
    /// The last job asked of it, and when.
    job: u64,
    asked: Instant,
    launching: Option<Launching>,
}

/// An emulator on its way up.
struct Launching {
    number: u64,
    emulator: String,
    until: Instant,
    look: Instant,
}

/// A daemon asked to end, or that ended.
struct Ending {
    number: u64,
    pipes: Pipes,
    /// When `SIGTERM`, then `SIGKILL`, is due.
    due: Instant,
    terminated: bool,
    /// The jobs that waited for it, when it ended by itself.
    failed: Vec<u64>,
}

struct Keeper {
    input: Sender<Input>,
    children: Children,
    times: Times,
    tell: Box<dyn Fn(Told) + Send>,
    /// How many daemons were started.
    started: u64,
    running: Option<Running>,
    ending: Vec<Ending>,
}

impl Keeper {
    fn run(&mut self, waiting: &Receiver<Input>) {
        loop {
            let input = match self.due() {
                Some(due) => waiting.recv_timeout(due.saturating_duration_since(Instant::now())),
                None => waiting.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match input {
                Ok(Input::Job(job)) => self.job(job),
                Ok(Input::Out(number, piece)) => self.wrote(number, &piece),
                Ok(Input::Closed(number)) => self.closed(number),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.look_at_running(Instant::now());
            self.look_at_ending(Instant::now());
        }
    }

    /// When something is to be done with nothing asked or told.
    fn due(&self) -> Option<Instant> {
        let ending = (!self.ending.is_empty()).then(|| Instant::now() + POLL);
        let running = self.running.as_ref().map(|running| {
            (running.launching.as_ref()).map_or(running.asked + self.times.idle, |launching| {
                launching.until.min(launching.look)
            })
        });
        ending.into_iter().chain(running).min()
    }

    fn fail(&self, number: u64, why: impl Into<String>) {
        (self.tell)(Told::Failed {
            number,
            why: why.into(),
        });
    }

    fn job(&mut self, job: Job) {
        match job {
            Job::Place { number, root, near } => {
                let place = near.place(&root);
                (self.tell)(Told::Placed { number, place });
            }
            Job::Ask { number, project } => {
                let place = project.near.place(project.trust.path());
                let placed = place.is_ok();
                (self.tell)(Told::Placed { number, place });
                if placed && let Err(why) = self.ask(number, &project) {
                    self.fail(number, why);
                }
            }
            Job::Launch {
                number,
                trust,
                emulator,
            } => {
                if let Err(why) = trust.check().and_then(|()| self.launch(number, emulator)) {
                    self.fail(number, why);
                }
            }
            Job::Stop => self.stop(),
        }
    }

    /// Asks for the devices and the emulators, of a daemon of the project's SDK, started if none
    /// runs.
    fn ask(&mut self, number: u64, project: &Project) -> Result<(), String> {
        project.trust.check()?;
        if cfg!(not(unix)) {
            return Err("flutter is not started on this system yet".into());
        }
        let mut passed = Vec::new();
        let sdk = project.sdk.as_deref();
        let root = project.trust.path();
        let found = (project.near)
            .sdk(sdk, root, &mut passed, find::flutter)
            .map_err(|why| {
                let all: Vec<String> = std::iter::once(why).chain(passed).collect();
                all.join("; ")
            })?;
        let same = |running: &Running| {
            running.program == found.executable.path() && running.env == project.env
        };
        if !self.running.as_ref().is_some_and(same) {
            self.stop();
            self.running = Some(self.spawn(&found, project)?);
            // Said once a daemon, not at each question.
            if let Some(said) = found.said {
                (self.tell)(Told::Said(said));
            }
            self.write(Question::Enable);
        }
        if let Some(running) = &mut self.running {
            running.job = number;
            running.asked = Instant::now();
        }
        self.write(Question::Devices);
        self.write(Question::Emulators);
        // What is known already, at once.
        self.tell_listed();
        Ok(())
    }

    fn launch(&mut self, number: u64, emulator: String) -> Result<(), String> {
        let Some(running) = &mut self.running else {
            return Err("flutter daemon has ended: choose again".into());
        };
        let now = Instant::now();
        running.job = number;
        running.asked = now;
        // The last emulator chosen is the one waited for.
        running.launching = Some(Launching {
            number,
            emulator: emulator.clone(),
            until: now + self.times.launch,
            look: now + self.times.look,
        });
        self.write(Question::Launch(emulator));
        // It may be up already.
        self.look_for_launched();
        Ok(())
    }

    /// Starts the daemon of the SDK `found`, for `project`.
    fn spawn(&mut self, found: &find::Program, project: &Project) -> Result<Running, String> {
        let args = ["--suppress-analytics", "--no-version-check", "daemon"].map(OsString::from);
        let inherit: Vec<&str> = (VARIABLES.into_iter())
            .chain(project.env.iter().map(String::as_str))
            .collect();
        // The last thing before the start.
        project.trust.check()?;
        let mut child = process::spawn(&Spawn {
            executable: &found.executable,
            args: &args,
            cwd: Some(&found.sdk),
            project: Some(project.trust.path()),
            inherit: &inherit,
            stdin: Source::Piped,
            stdout: Sink::Piped,
            stderr: Sink::Piped,
            own_process_group: true,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: false,
        })
        .map_err(|e| format!("flutter could not be started: {e}"))?;
        self.started += 1;
        let number = self.started;
        let piped = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("no input"));
        let started = piped.and_then(|stdin| {
            let (pieces, end) = (self.input.clone(), self.input.clone());
            let pipes = Pipes::read(
                &mut child,
                move |piece| pieces.send(Input::Out(number, piece)).is_ok(),
                move || drop(end.send(Input::Closed(number))),
            )?;
            Ok((stdin, pipes))
        });
        let (stdin, pipes) = match started {
            Ok(started) => started,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("flutter's output could not be read: {e}"));
            }
        };
        locked(&self.children).push((number, child));
        Ok(Running {
            number,
            program: found.executable.path().to_owned(),
            env: project.env.clone(),
            stdin,
            pipes,
            lines: Lines::default(),
            talk: Talk::default(),
            job: 0,
            asked: Instant::now(),
            launching: None,
        })
    }

    /// Asks the daemon `question`, if it is not asked already. One that does not take it has
    /// ended, though a program it started may keep its output open.
    fn write(&mut self, question: Question) {
        if let Some(running) = &mut self.running
            && let Some(line) = running.talk.ask(question)
        {
            let number = running.number;
            if running.stdin.write_all(&line).is_err() {
                self.closed(number);
            }
        }
    }

    /// The daemon `number` wrote `piece`.
    fn wrote(&mut self, number: u64, piece: &[u8]) {
        if let Some(ending) = self.ending.iter().find(|ending| ending.number == number) {
            // Read so that it can end, and dropped.
            ending.pipes.handled();
            return;
        }
        let Some(running) = self.running.as_mut().filter(|r| r.number == number) else {
            return;
        };
        let mut heard = Vec::new();
        let talk = &mut running.talk;
        (running.lines).feed(piece, |line| heard.push(talk.hear(wire::read(line))));
        running.pipes.handled();
        let dropped = running.lines.take_dropped();
        if dropped > 0 {
            log::warn!("dropped {dropped} lines of flutter daemon, too long");
        }
        for heard in &heard {
            if let Heard::NotLaunched(emulator, why) = heard
                && let Some(launching) =
                    (running.launching).take_if(|launching| launching.emulator == *emulator)
            {
                (self.tell)(Told::Failed {
                    number: launching.number,
                    why: format!("The emulator did not start: {why}"),
                });
            }
        }
        // Once for all the piece told.
        if heard.contains(&Heard::Listed) {
            self.tell_listed();
            self.look_for_launched();
        }
    }

    fn tell_listed(&self) {
        if let Some(running) = &self.running {
            (self.tell)(Told::Listed {
                devices: running.talk.devices(),
                emulators: running.talk.emulators(),
                whole: running.talk.whole(),
            });
        }
    }

    /// Tells of the device of the emulator on its way up, once it is there.
    fn look_for_launched(&mut self) {
        let Some(running) = &mut self.running else {
            return;
        };
        let Some(launching) = &running.launching else {
            return;
        };
        let up = (running.talk.devices.iter())
            .find(|device| device.emulator.as_deref() == Some(&launching.emulator));
        if let Some(device) = up {
            (self.tell)(Told::Up {
                number: launching.number,
                device: device.clone(),
            });
            running.launching = None;
            running.asked = Instant::now();
        }
    }

    /// The daemon `number` ended by itself, or is about to.
    fn closed(&mut self, number: u64) {
        let Some(running) = self.running.take_if(|running| running.number == number) else {
            return;
        };
        let mut failed = vec![running.job];
        failed.extend(running.launching.as_ref().map(|launching| launching.number));
        failed.dedup();
        self.end(running, failed);
    }

    /// Asks the daemon to end, if one runs.
    fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            self.end(running, Vec::new());
        }
    }

    /// Closes the input of `running`, and looks at it until it has gone.
    fn end(&mut self, running: Running, failed: Vec<u64>) {
        drop(running.stdin);
        self.ending.push(Ending {
            number: running.number,
            pipes: running.pipes,
            due: Instant::now() + self.times.grace,
            terminated: false,
            failed,
        });
    }

    /// Looks again for an emulator on its way up, gives it up when it is late, and stops the
    /// daemon when nothing was asked of it for long.
    fn look_at_running(&mut self, now: Instant) {
        let Some(running) = &mut self.running else {
            return;
        };
        let Some(launching) = &mut running.launching else {
            if now >= running.asked + self.times.idle {
                self.stop();
            }
            return;
        };
        if now >= launching.until {
            let number = launching.number;
            running.launching = None;
            running.asked = now;
            self.fail(number, "The emulator did not come up");
        } else if now >= launching.look {
            launching.look = now + self.times.look;
            self.write(Question::Devices);
        }
    }

    /// Reaps the daemons that ended, and signals those that are late.
    fn look_at_ending(&mut self, now: Instant) {
        let mut left = Vec::new();
        for mut ending in std::mem::take(&mut self.ending) {
            // Its errors say why it ended, so they are read first, but not waited for for long.
            let reading = !ending.pipes.errors_read();
            if !ending.failed.is_empty() && reading && now < ending.due {
                left.push(ending);
                continue;
            }
            let mut children = locked(&self.children);
            let Some(at) = children.iter().position(|(n, _)| *n == ending.number) else {
                continue;
            };
            let child = &mut children[at].1;
            // One that cannot be asked about is gone too.
            let status = child.try_wait().transpose();
            if let Some(status) = status {
                children.remove(at);
                drop(children);
                let how = status.map_or_else(|e| e.to_string(), |status| status.to_string());
                let why = ending.pipes.why_ended(&how);
                for number in ending.failed {
                    self.fail(number, why.clone());
                }
                continue;
            }
            if now >= ending.due {
                let _ = if ending.terminated {
                    child.kill()
                } else {
                    child.terminate()
                };
                ending.terminated = true;
                ending.due = now + self.times.grace;
            }
            drop(children);
            left.push(ending);
        }
        self.ending = left;
    }
}

#[cfg(all(test, unix))]
mod tests;
