//! The browser's history (ADR 0206, "Browsing", B4a): the addresses the person's pages showed,
//! each with its title and when, kept in `browser/history` under the state directory, mode
//! `0600`, for the address prompt's completion, the newest first. One JSON object a line,
//! `{"address": …, "title": …, "time": <ms since the epoch>}`.
//!
//! Must not depend on: key presses, how a frame is drawn, or CEF; the pages tell it what they
//! showed.
//!
//! - Only `http:` and `https:` addresses of printable ASCII, as CEF gives them, of at most
//!   [`MAX_ADDRESS`] bytes, are kept: no `data:` and no `about:blank`. A title is a site's text,
//!   kept as the modeline shows it: no control, bidi or invisible characters, at most 256 bytes.
//! - Each address once, at its latest visit; at most [`MAX_ENTRIES`], none older than
//!   [`MAX_AGE`], and at most [`MAX_BYTES`] on disk.
//! - Never shown to agents: no command of the agent channel reads it, and the prompt that
//!   completes over it needs a person.
//! - A thread of its own reads the file once, as `sessions` reads its own, and writes it
//!   [`QUIET`] after the last change, whole, through a `.part`, merging what another instance
//!   wrote there, as the recent files do (ADR 0148). A clear is kept as a line of its own, the
//!   time it was made, before which no visit is kept, so that another instance's write does not
//!   bring the visits back. A file it could not read is never replaced. The UI thread never
//!   waits, but at an exit or a restart, at most a second.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread;
use std::time::Duration;

use oso_core::complete::Candidate;
use oso_platform::privacy::PrivateDir;
use serde_json::{Value, json};

use super::names::note_title;

/// The file's name in `browser/`.
const FILE: &str = "history";
/// Where a write goes first, so that the file is whole or not there.
const PART: &str = "history.part";
/// The most addresses kept (the author's choice, 2026-12-01).
pub(super) const MAX_ENTRIES: usize = 10_000;
/// The oldest visit kept (the author's choice, 2026-12-01).
pub(super) const MAX_AGE: Duration = Duration::from_secs(90 * 24 * 60 * 60);
/// The longest address kept, in bytes; a longer one is not kept, so that the list stays a few
/// MiB at most (the orchestrator's bound, 2026-12-01).
pub(super) const MAX_ADDRESS: usize = 2048;
/// The most bytes read or written of the file.
const MAX_BYTES: u64 = 8 << 20;
/// How long a write waits after the last change, so that a run of visits writes once.
const QUIET: Duration = Duration::from_secs(1);
/// How far past now a visit's time may be, for clocks a little apart; a later one is no visit.
const AHEAD: u64 = 24 * 60 * 60 * 1000;

/// A visit: an address, its page's title then, and when, in milliseconds since the epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) address: String,
    pub(super) title: String,
    pub(super) time: u64,
}

/// What goes to the thread.
enum Job {
    Visit(Entry),
    /// The address's entry, if there is one, takes the title.
    Title(Entry),
    /// Forget every visit up to this time.
    Clear(u64),
    /// Answer once what was handed over before is written.
    Flush(SyncSender<()>),
}

/// The history, as the UI thread holds it for the prompt.
#[derive(Default)]
pub(super) struct History {
    /// The newest first, each address once.
    entries: Vec<Entry>,
    /// What the thread read at its start, and whether it may write the file, until taken.
    read: Option<Receiver<(Vec<Entry>, bool)>>,
    /// Whether the file may be written: false once the thread found one it could not read.
    writable: bool,
    jobs: Option<Sender<Job>>,
}

impl History {
    /// Starts the thread that reads and writes `history` in `directory`, the state directory's
    /// `browser/`. With none, as in tests, nothing is read or written.
    pub(super) fn start(directory: Option<PathBuf>) -> Self {
        let Some(directory) = directory else {
            return Self::default();
        };
        let (found, read) = mpsc::channel();
        let (jobs, waiting) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("oso-browser-history".into())
            .spawn(move || run(&directory, &found, &waiting));
        match spawned {
            Ok(_) => Self {
                entries: Vec::new(),
                read: Some(read),
                writable: true,
                jobs: Some(jobs),
            },
            Err(e) => {
                log::warn!("the browser's history will not be kept: {e}");
                Self::default()
            }
        }
    }

    /// Takes what the thread read, once it has: those visits go after this instance's own.
    pub(super) fn take_read(&mut self) {
        let Some(receiver) = &self.read else {
            return;
        };
        let (read, writable) = match receiver.try_recv() {
            Ok(read) => read,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => (Vec::new(), false),
        };
        self.read = None;
        self.writable = writable;
        let mine = std::mem::take(&mut self.entries);
        self.entries = merged(mine, read);
    }

    /// Whether the person's pages showed an address within `within` of now, once the thread
    /// has read the file: `None` until then.
    pub(super) fn visited_within(&mut self, within: Duration) -> Option<bool> {
        self.take_read();
        if self.read.is_some() {
            return None;
        }
        let within = u64::try_from(within.as_millis()).unwrap_or(u64::MAX);
        let since = now_ms().saturating_sub(within);
        Some(
            self.entries
                .first()
                .is_some_and(|entry| entry.time >= since),
        )
    }

    /// The page showed `address`, called `title`: it goes first, if it is one kept.
    pub(super) fn visit(&mut self, address: &str, title: &str) {
        let Some(entry) = entry(address, title, now_ms()) else {
            return;
        };
        put_first(&mut self.entries, entry.clone());
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Job::Visit(entry));
        }
    }

    /// The entry of `address`, if there is one, takes `title`, where it stands.
    pub(super) fn retitle(&mut self, address: &str, title: &str) {
        let Some(entry) = entry(address, title, 0) else {
            return;
        };
        if retitled(&mut self.entries, &entry)
            && let Some(jobs) = &self.jobs
        {
            let _ = jobs.send(Job::Title(entry));
        }
    }

    /// Forgets every visit, here and on disk: false if the file is one the thread could not
    /// read, which it leaves as it is.
    pub(super) fn clear(&mut self) -> bool {
        self.take_read();
        self.entries.clear();
        // A read not yet taken would bring them back.
        self.read = None;
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Job::Clear(now_ms()));
        }
        self.writable || self.jobs.is_none()
    }

    /// The prompt's candidates: each address, with its title at the end of its row, the
    /// newest first.
    pub(super) fn candidates(&self) -> Arc<[Candidate]> {
        (self.entries.iter())
            .map(|entry| Candidate::new(entry.address.as_str(), "", entry.title.as_str()))
            .collect()
    }

    /// Asks the thread to write what it holds now; the answer comes once it has.
    pub(super) fn flush(&self) -> Option<Receiver<()>> {
        let (done, answer) = mpsc::sync_channel(1);
        let jobs = self.jobs.as_ref()?;
        jobs.send(Job::Flush(done)).ok().map(|()| answer)
    }
}

/// The entry for a visit of `address`, called `title`, at `time`, if it is one kept: without
/// its fragment, which may hold a token, and never one with a user or a password, whose host
/// a row's start could hide.
pub(super) fn entry(address: &str, title: &str, time: u64) -> Option<Entry> {
    let address = address.split_once('#').map_or(address, |(kept, _)| kept);
    let lower = address.get(..8).map(str::to_ascii_lowercase);
    let rest = match lower.as_deref() {
        Some(start) if start.starts_with("http://") => address.get(7..)?,
        Some("https://") => address.get(8..)?,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '\\']).next()?;
    let plain = address.bytes().all(|b| b.is_ascii_graphic());
    let fits = plain && !authority.is_empty() && !authority.contains('@');
    (fits && address.len() <= MAX_ADDRESS).then(|| Entry {
        address: address.to_owned(),
        title: note_title(title),
        time,
    })
}

/// Gives the entry of `entry`'s address in `entries` its title, if it has one and the title is
/// not empty; whether it did.
fn retitled(entries: &mut [Entry], entry: &Entry) -> bool {
    match entries.iter_mut().find(|e| e.address == entry.address) {
        Some(found) if !entry.title.is_empty() && found.title != entry.title => {
            found.title.clone_from(&entry.title);
            true
        }
        _ => false,
    }
}

/// Puts `entry` first in `entries`, in place of its address's older visit, keeping that
/// visit's title if this one has none yet, and at most [`MAX_ENTRIES`].
fn put_first(entries: &mut Vec<Entry>, mut entry: Entry) {
    if let Some(at) = entries.iter().position(|e| e.address == entry.address) {
        let before = entries.remove(at);
        if entry.title.is_empty() {
            entry.title = before.title;
        }
    }
    entries.insert(0, entry);
    entries.truncate(MAX_ENTRIES);
}

/// `newer` and `older`, each address once at its latest visit, with that visit's title, or
/// `newer`'s on a tie, the newest first, at most [`MAX_ENTRIES`].
fn merged(newer: Vec<Entry>, older: Vec<Entry>) -> Vec<Entry> {
    let mut all = newer;
    let mut at: std::collections::HashMap<String, usize> = (all.iter().enumerate())
        .map(|(index, entry)| (entry.address.clone(), index))
        .collect();
    for entry in older {
        match at.get(&entry.address) {
            Some(&index) if all[index].time < entry.time => all[index] = entry,
            Some(_) => {}
            None => {
                at.insert(entry.address.clone(), all.len());
                all.push(entry);
            }
        }
    }
    all.sort_by_key(|entry| std::cmp::Reverse(entry.time));
    all.truncate(MAX_ENTRIES);
    all
}

/// Now, in milliseconds since the epoch.
fn now_ms() -> u64 {
    crate::sessions::spaces::stored::now_ms()
}

/// What the file holds: the visits, and the time of the last clear, before which none counts.
#[derive(Debug, Default, PartialEq, Eq)]
struct Kept {
    entries: Vec<Entry>,
    cleared: u64,
}

/// The thread: reads the file, says what it read and whether it may write it, then writes
/// the newest list [`QUIET`] after a change, or at once when asked to flush, until the app is
/// gone. A file it could not read is never replaced.
fn run(directory: &Path, found: &Sender<(Vec<Entry>, bool)>, jobs: &Receiver<Job>) {
    let (mut kept, writable) = match read(directory, now_ms()) {
        Ok(kept) => (kept, true),
        Err(e) => {
            log::warn!("not reading the browser's history, nor writing it: {e}");
            (Kept::default(), false)
        }
    };
    let _ = found.send((kept.entries.clone(), writable));
    let mut changed = false;
    loop {
        let job = if changed {
            match jobs.recv_timeout(QUIET) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match jobs.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            }
        };
        match job {
            Some(Job::Visit(entry)) => {
                put_first(&mut kept.entries, entry);
                changed = true;
            }
            Some(Job::Title(entry)) => changed |= retitled(&mut kept.entries, &entry),
            Some(Job::Clear(at)) => {
                kept.entries.retain(|entry| entry.time > at);
                kept.cleared = kept.cleared.max(at);
                changed = true;
            }
            Some(Job::Flush(done)) => {
                write_changed(directory, &mut kept, writable, &mut changed);
                let _ = done.send(());
            }
            None => write_changed(directory, &mut kept, writable, &mut changed),
        }
    }
    write_changed(directory, &mut kept, writable, &mut changed);
}

/// Writes `kept` if it changed and the file may be written, with what another instance wrote.
fn write_changed(directory: &Path, kept: &mut Kept, writable: bool, changed: &mut bool) {
    if !std::mem::take(changed) || !writable {
        return;
    }
    if let Err(e) = write(directory, kept, now_ms()) {
        log::warn!("could not keep the browser's history: {e}");
    }
}

/// What the file in `directory` holds, none older than [`MAX_AGE`] nor later than now and
/// [`AHEAD`]: nothing if there is none, and an error if there is one that may not be read.
fn read(directory: &Path, now: u64) -> std::io::Result<Kept> {
    let bytes = crate::sessions::record::read_file(directory, FILE, MAX_BYTES)?;
    Ok(bytes.map_or_else(Kept::default, |bytes| parse(&bytes, now)))
}

/// What the file's bytes hold, each visit kept as a visit is, after the last clear, none older
/// than [`MAX_AGE`] at `now` nor later than `now` and [`AHEAD`], each address once, the newest
/// first.
fn parse(bytes: &[u8], now: u64) -> Kept {
    let mut entries = Vec::new();
    let mut cleared = 0;
    let mut bad = 0;
    for line in bytes.split(|&b| b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(value) = serde_json::from_slice::<Value>(line) else {
            bad += 1;
            continue;
        };
        if let Some(at) = value.get("cleared").and_then(Value::as_u64) {
            cleared = cleared.max(at.min(now));
            continue;
        }
        match parse_entry(&value) {
            Some(entry) => entries.push(entry),
            None => bad += 1,
        }
    }
    if bad > 0 {
        log::warn!("left out {bad} lines of the browser's history that hold no whole entry");
    }
    let mut entries = merged(Vec::new(), entries);
    entries.retain(|entry| entry.time > cleared && fresh(entry, now));
    Kept { entries, cleared }
}

/// The entry a line's value holds, if it is one a visit keeps.
fn parse_entry(value: &Value) -> Option<Entry> {
    let address = value.get("address")?.as_str()?;
    let title = value.get("title")?.as_str()?;
    let time = value.get("time")?.as_u64()?;
    entry(address, title, time)
}

/// Whether `entry` is no older than [`MAX_AGE`] at `now`, and not later than [`AHEAD`] past it.
fn fresh(entry: &Entry, now: u64) -> bool {
    let age = u64::try_from(MAX_AGE.as_millis()).unwrap_or(u64::MAX);
    entry.time >= now.saturating_sub(age) && entry.time <= now.saturating_add(AHEAD)
}

/// Writes `kept` in `directory`, which is made private if it is missing, with the visits
/// another instance wrote there since, after the later of the two clears, dropping those
/// older than [`MAX_AGE`] at `now`, and the oldest past [`MAX_BYTES`]. `kept` becomes what was
/// written. A file there that may not be read is not replaced.
fn write(directory: &Path, kept: &mut Kept, now: u64) -> std::io::Result<()> {
    let theirs = read(directory, now)?;
    let cleared = kept.cleared.max(theirs.cleared);
    let mut entries = merged(std::mem::take(&mut kept.entries), theirs.entries);
    entries.retain(|entry| entry.time > cleared && fresh(entry, now));
    let directory = PrivateDir::open(directory)?;
    let most = usize::try_from(MAX_BYTES).unwrap_or(usize::MAX);
    let mut text = String::new();
    if cleared > 0 {
        text.push_str(&json!({ "cleared": cleared }).to_string());
        text.push('\n');
    }
    let mut written = 0;
    for entry in &entries {
        let line = json!({
            "address": entry.address,
            "title": entry.title,
            "time": entry.time,
        })
        .to_string();
        if text.len() + line.len() + 1 > most {
            break;
        }
        text.push_str(&line);
        text.push('\n');
        written += 1;
    }
    entries.truncate(written);
    *kept = Kept { entries, cleared };
    crate::sessions::record::replace_file(&directory, FILE, PART, &text)
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
