//! The record of an `oso-restart`'s exit (ADR 0296): the instance going times each step of
//! its exit, and a thread of its own rewrites `restart/last-exit.txt` in the state directory
//! after each one, so that a step that hangs is named even if the process gets no further.
//! The new instance reads it once the instance going has gone, after a wait long enough to tell
//! the person of.
//!
//! Must not depend on: `app`. It holds step names, times and a process id, never a path, a
//! buffer's name or any text.

use std::fs::{self, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use oso_platform::file_meta;
use oso_platform::privacy::{PrivateDir, has_one_name, is_this_users};

/// The record's directory in the state directory.
const DIR: &str = "restart";
/// The record's name there.
const FILE: &str = "last-exit.txt";
/// Where a write goes first, so that the record is whole or not there.
const PART: &str = "last-exit.txt.part";
/// The record's first line, which names its format.
const FIRST: &str = "oso-exit 1";
/// The most of the record that is read.
const MOST_BYTES: u64 = 4096;
/// What a step under way has in place of its time.
const UNDER_WAY: &str = "-";

/// A step of the exit, in the order `App::ending` takes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Emergency,
    Clipboard,
    Records,
    Servers,
    Git,
    Shell,
    Dictation,
    Jejeje,
    Flutter,
    BrowserPages,
    CefShutdown,
    BrowserRecords,
    Trial,
}

impl Step {
    const ALL: [Self; 13] = [
        Self::Emergency,
        Self::Clipboard,
        Self::Records,
        Self::Servers,
        Self::Git,
        Self::Shell,
        Self::Dictation,
        Self::Jejeje,
        Self::Flutter,
        Self::BrowserPages,
        Self::CefShutdown,
        Self::BrowserRecords,
        Self::Trial,
    ];

    /// Its name in the record.
    pub fn name(self) -> &'static str {
        match self {
            Self::Emergency => "emergency",
            Self::Clipboard => "clipboard",
            Self::Records => "records",
            Self::Servers => "servers",
            Self::Git => "git",
            Self::Shell => "shell",
            Self::Dictation => "dictation",
            Self::Jejeje => "jejeje",
            Self::Flutter => "flutter",
            Self::BrowserPages => "browser-pages",
            Self::CefShutdown => "cef-shutdown",
            Self::BrowserRecords => "browser-records",
            Self::Trial => "trial",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|step| step.name() == name)
    }
}

/// What the record holds: the writer's process id, and each step begun, with its time once it
/// ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub pid: u32,
    pub steps: Vec<(Step, Option<Duration>)>,
}

impl Record {
    /// The record as it is written.
    fn text(&self) -> String {
        let mut text = format!("{FIRST}\npid {}\n", self.pid);
        for (step, took) in &self.steps {
            let took = took.map_or_else(|| UNDER_WAY.to_owned(), |t| t.as_millis().to_string());
            text.push_str(&format!("{} {took}\n", step.name()));
        }
        text
    }

    /// The record `text` holds, if it is one, of process `pid`.
    fn parse(text: &str, pid: u32) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()? != FIRST {
            return None;
        }
        let written_by: u32 = lines.next()?.strip_prefix("pid ")?.parse().ok()?;
        if written_by != pid {
            return None;
        }
        let steps = lines
            .map(|line| {
                let (name, took) = line.split_once(' ')?;
                let took = match took {
                    UNDER_WAY => None,
                    millis => Some(Duration::from_millis(millis.parse().ok()?)),
                };
                Some((Step::named(name)?, took))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self { pid, steps })
    }

    /// What it says of the steps that took longest: each that took `at_least` or more, or is
    /// still under way, slowest first. `None` if none did.
    pub fn slowest(&self, at_least: Duration) -> Option<String> {
        let mut slow: Vec<_> = (self.steps.iter())
            .filter(|(_, took)| took.is_none_or(|t| t >= at_least))
            .collect();
        slow.sort_by_key(|(_, took)| std::cmp::Reverse(took.unwrap_or(Duration::MAX)));
        let said: Vec<String> = slow
            .iter()
            .map(|(step, took)| match took {
                Some(took) => format!("{} {:.1} s", step.name(), took.as_secs_f64()),
                None => format!("{} under way", step.name()),
            })
            .collect();
        (!said.is_empty()).then(|| said.join(", "))
    }

    /// How long the steps that ended took in all.
    pub fn total(&self) -> Duration {
        self.steps.iter().filter_map(|(_, took)| *took).sum()
    }
}

/// A step this long or longer is named when the person is told of a slow exit.
const SLOW: Duration = Duration::from_millis(500);

/// What the person is told of an instance before that went `took` after the pair ended, with
/// its exit's `record` if one read: its slowest steps, and the time outside them, as its drops
/// and its process's teardown after `App::ending`.
pub fn said(took: Duration, record: Option<&Record>) -> String {
    let head = format!(
        "oso-restart: the oso before took {:.1} s to end",
        took.as_secs_f64()
    );
    let Some(record) = record else {
        return format!("{head}; it left no record of its exit");
    };
    let ended = record.steps.iter().all(|(_, took)| took.is_some());
    let steps = match record.slowest(SLOW) {
        Some(slowest) => format!("{head}: {slowest}"),
        None => format!(
            "{head}: its exit steps took {:.1} s",
            record.total().as_secs_f64()
        ),
    };
    if !ended {
        return steps;
    }
    let rest = took.saturating_sub(record.total());
    format!(
        "{steps}; {:.1} s went outside its exit steps",
        rest.as_secs_f64()
    )
}

/// Times the exit's steps and has a thread write the record after each one. One that is off
/// times nothing and writes nothing.
pub struct Recorder {
    record: Record,
    begun: Option<Instant>,
    writes: Option<mpsc::Sender<Record>>,
    written: Option<mpsc::Receiver<()>>,
}

impl Recorder {
    /// A recorder that writes nothing.
    pub fn off() -> Self {
        Self {
            record: Record {
                pid: std::process::id(),
                steps: Vec::new(),
            },
            begun: None,
            writes: None,
            written: None,
        }
    }

    /// A recorder that writes in `state`'s `restart/`, on a thread of its own; one that writes
    /// nothing if that thread does not start.
    pub fn start(state: PathBuf) -> Self {
        Self::writing_with(move |record| write(&state, record))
    }

    /// A recorder that hands each record to `write`, on a thread of its own: only the newest of
    /// those that wait.
    fn writing_with(write: impl Fn(&Record) -> io::Result<()> + Send + 'static) -> Self {
        let (writes, records) = mpsc::channel::<Record>();
        let (done, written) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("oso-exit-record".into())
            .spawn(move || {
                while let Ok(mut record) = records.recv() {
                    while let Ok(newer) = records.try_recv() {
                        record = newer;
                    }
                    if let Err(e) = write(&record) {
                        log::warn!("the exit's record was not written: {e}");
                    }
                }
                let _ = done.send(());
            });
        match started {
            Ok(_) => Self {
                writes: Some(writes),
                written: Some(written),
                ..Self::off()
            },
            Err(e) => {
                log::warn!("the exit's record has no thread: {e}");
                Self::off()
            }
        }
    }

    /// Runs `step`, `run`, timing it, the record written as it begins and once it has ended.
    pub fn step<T>(&mut self, step: Step, run: impl FnOnce() -> T) -> T {
        self.begin(step);
        let ran = run();
        self.end();
        ran
    }

    /// `step` begins: the record says it is under way.
    pub fn begin(&mut self, step: Step) {
        if self.writes.is_none() {
            return;
        }
        self.end();
        self.record.steps.push((step, None));
        self.begun = Some(Instant::now());
        self.send();
    }

    /// The step under way, if any, has ended.
    pub fn end(&mut self) {
        let Some(begun) = self.begun.take() else {
            return;
        };
        if let Some((_, took)) = self.record.steps.last_mut() {
            *took = Some(begun.elapsed());
        }
        self.send();
    }

    /// The exit's steps are over: waits at most `wait` for the last write.
    pub fn finish(mut self, wait: Duration) {
        self.end();
        drop(self.writes.take());
        if let Some(written) = self.written.take() {
            let _ = written.recv_timeout(wait);
        }
    }

    fn send(&self) {
        if let Some(writes) = &self.writes {
            let _ = writes.send(self.record.clone());
        }
    }
}

/// Writes `record` in `state`'s `restart/`, made private if it is missing. The record is
/// replaced whole, or left as it was. Not synced: a record lost with the power is no loss.
fn write(state: &Path, record: &Record) -> io::Result<()> {
    let directory = PrivateDir::open(state.join(DIR))?;
    let part = directory.path().join(PART);
    match fs::remove_file(&part) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&part)?;
    file.write_all(record.text().as_bytes())?;
    drop(file);
    fs::rename(&part, directory.path().join(FILE))
}

/// The record in `state`'s `restart/`, if it is a small regular file of this user's that
/// process `pid` wrote. Anything else is none.
pub fn read(state: &Path, pid: u32) -> Option<Record> {
    let directory = PrivateDir::existing(state.join(DIR)).ok()??;
    let (file, meta) = file_meta::open_regular_here(&directory.path().join(FILE)).ok()??;
    if !(is_this_users(&meta) && has_one_name(&meta) && meta.len() <= MOST_BYTES) {
        return None;
    }
    let mut text = String::new();
    file.take(MOST_BYTES).read_to_string(&mut text).ok()?;
    Record::parse(&text, pid)
}

#[cfg(test)]
mod tests;
