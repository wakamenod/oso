//! The zoom kept per site (ADR 0313, Q10): `browser/zoom.json` under the state directory, one
//! JSON object, `{"version":1,"hosts":{"example.com":{"percent":125,"changed":1765000000}}}`,
//! `changed` in seconds since the epoch. Only a page's exact host is a key: an `http` or
//! `https` host in ASCII of at most [`MAX_HOST`] bytes, as `names::host_of` gives it. Only
//! Chromium's steps but 100% are kept ([`STEPS`]); 100% is no entry. Nothing else of a page.
//!
//! Must not depend on: the views, CEF or the UI thread.
//!
//! - It is read once, on a thread of its own, as the PDFs' places are: only if the directory
//!   is private and the file a regular one of this user's with one name, of at most
//!   [`MAX_BYTES`]. An entry that is not whole, or whose host or percent is not one kept, is
//!   left out, and only how many were is logged. A file of another version is not read.
//! - A write waits [`QUIET`] after the last change, then replaces the file whole through a
//!   `.part` of mode `0600`, keeping what another instance wrote: for each host this instance
//!   changed since its last write, the newer of the two changes wins, and a reset to 100%
//!   takes the host out. At most [`MAX_HOSTS`], the newest kept, and at most [`MAX_BYTES`].
//!   A file there that may not be read, or of another version, is not replaced.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread;
use std::time::Duration;

use oso_platform::privacy::PrivateDir;
use serde_json::{Map, Value, json};

/// The file's name in its directory.
const FILE: &str = "zoom.json";
/// Where a write goes first, so that the file is whole or not there.
const PART: &str = "zoom.json.part";
/// The only version read and written.
const VERSION: u64 = 1;
/// The most bytes read or written of the file.
const MAX_BYTES: u64 = 256 * 1024;
/// The most hosts kept.
pub(super) const MAX_HOSTS: usize = 1_000;
/// The longest host kept, in bytes: a DNS name's most.
pub(super) const MAX_HOST: usize = 253;
/// How long a write waits after the last change, so that a run of steps writes once.
const QUIET: Duration = Duration::from_secs(1);
/// Chromium's zoom steps, in percent; 100 is the one never kept.
pub(super) const STEPS: [u16; 17] = [
    25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500,
];

/// A host's zoom, with when it was chosen; 100% means it was reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Zoom {
    pub(super) percent: u16,
    pub(super) changed: u64,
}

/// What goes to the writer.
pub(super) enum Job {
    /// A host's zoom, as chosen in this instance.
    Change(String, Zoom),
    /// Answer once what was handed over before is written.
    Flush(SyncSender<()>),
}

/// Whether `host` may be a key: ASCII letters, digits, `.`, `-` and `_`, or an IPv6 literal in
/// brackets, of at most [`MAX_HOST`] bytes, lowercased.
pub(super) fn keeps_host(host: &str) -> bool {
    let plain =
        |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_');
    let ipv6 = |c: char| c.is_ascii_digit() || matches!(c, 'a'..='f' | '[' | ']' | ':' | '.');
    !host.is_empty()
        && host.len() <= MAX_HOST
        && (host.chars().all(plain) || (host.starts_with('[') && host.chars().all(ipv6)))
}

/// What [`start`] gives: the read's answer and the writer's queue, each if its thread started.
pub(super) type Started = (
    Option<Receiver<BTreeMap<String, Zoom>>>,
    Option<Sender<Job>>,
);

/// Starts reading the file in `directory`, and the thread that writes it: the read's answer
/// and the writer's queue, each if its thread started.
pub(super) fn start(directory: PathBuf) -> Started {
    let reading = directory.clone();
    let (sender, found) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("oso-browser-zoom-read".into())
        .spawn(move || {
            let _ = sender.send(read(&reading));
        });
    let read = match spawned {
        Ok(_) => Some(found),
        Err(e) => {
            log::warn!("not reading the pages' zoom: {e}");
            None
        }
    };
    let (jobs, waiting) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("oso-browser-zoom".into())
        .spawn(move || run(&directory, &waiting));
    let jobs = match spawned {
        Ok(_) => Some(jobs),
        Err(e) => {
            log::warn!("the pages' zoom will not be kept: {e}");
            None
        }
    };
    (read, jobs)
}

/// The writer's thread: writes this instance's changes once [`QUIET`] has passed with no
/// others, or at once when asked to flush, until the app is gone.
fn run(directory: &Path, jobs: &Receiver<Job>) {
    let mut waiting: BTreeMap<String, Zoom> = BTreeMap::new();
    loop {
        let job = if waiting.is_empty() {
            match jobs.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            }
        } else {
            match jobs.recv_timeout(QUIET) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => {
                    write_waiting(directory, &mut waiting);
                    return;
                }
            }
        };
        match job {
            Some(Job::Change(host, zoom)) => {
                if keeps_host(&host) && STEPS.contains(&zoom.percent) {
                    waiting.insert(host, zoom);
                }
            }
            Some(Job::Flush(done)) => {
                write_waiting(directory, &mut waiting);
                let _ = done.send(());
            }
            None => write_waiting(directory, &mut waiting),
        }
    }
}

/// Writes what waits, if anything does; what could not be written is not tried again.
fn write_waiting(directory: &Path, waiting: &mut BTreeMap<String, Zoom>) {
    if waiting.is_empty() {
        return;
    }
    if let Err(e) = write(directory, &std::mem::take(waiting)) {
        log::warn!("could not keep the pages' zoom: {e}");
    }
}

/// What the file in `directory` keeps: nothing if there is none or it may not be read.
fn read(directory: &Path) -> BTreeMap<String, Zoom> {
    match read_checked(directory) {
        Ok(hosts) => hosts,
        Err(e) => {
            log::warn!("not reading the pages' zoom: {e}");
            BTreeMap::new()
        }
    }
}

/// What the file in `directory` keeps: nothing if there is none, and an error if there is one
/// that may not be read or is of another version, which a write must then not replace.
fn read_checked(directory: &Path) -> io::Result<BTreeMap<String, Zoom>> {
    match crate::sessions::record::read_file(directory, FILE, MAX_BYTES)? {
        None => Ok(BTreeMap::new()),
        Some(bytes) => parse(&bytes).ok_or_else(|| io::Error::other("zoom.json is not version 1")),
    }
}

/// The hosts in the file's bytes, at most [`MAX_HOSTS`], the newest kept; `None` if it is not
/// a version 1 object.
fn parse(bytes: &[u8]) -> Option<BTreeMap<String, Zoom>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    if value.get("version")?.as_u64()? != VERSION {
        return None;
    }
    let mut hosts = BTreeMap::new();
    let mut bad = 0;
    for (host, entry) in value.get("hosts")?.as_object()? {
        match zoom_of(host, entry) {
            Some(zoom) => {
                hosts.insert(host.clone(), zoom);
            }
            None => bad += 1,
        }
    }
    if bad > 0 {
        log::warn!("left out {bad} hosts of the pages' zoom that hold no whole entry");
    }
    keep_newest(&mut hosts);
    Some(hosts)
}

/// A host's entry, if its host and percent are ones kept.
fn zoom_of(host: &str, entry: &Value) -> Option<Zoom> {
    let percent = u16::try_from(entry.get("percent")?.as_u64()?).ok()?;
    let changed = entry.get("changed")?.as_u64()?;
    (keeps_host(host) && percent != 100 && STEPS.contains(&percent))
        .then_some(Zoom { percent, changed })
}

/// Drops all but the [`MAX_HOSTS`] newest of `hosts`.
pub(super) fn keep_newest(hosts: &mut BTreeMap<String, Zoom>) {
    if hosts.len() <= MAX_HOSTS {
        return;
    }
    let mut changed: Vec<u64> = hosts.values().map(|zoom| zoom.changed).collect();
    changed.sort_unstable_by(|a, b| b.cmp(a));
    let oldest_kept = changed[MAX_HOSTS - 1];
    hosts.retain(|_, zoom| zoom.changed >= oldest_kept);
}

/// `theirs` with `mine` over it: for each host of `mine`, the newer change wins, and 100% takes
/// the host out.
fn merged(
    mine: &BTreeMap<String, Zoom>,
    mut theirs: BTreeMap<String, Zoom>,
) -> BTreeMap<String, Zoom> {
    for (host, zoom) in mine {
        if theirs
            .get(host)
            .is_some_and(|kept| kept.changed > zoom.changed)
        {
            continue;
        }
        if zoom.percent == 100 {
            theirs.remove(host);
        } else {
            theirs.insert(host.clone(), *zoom);
        }
    }
    keep_newest(&mut theirs);
    theirs
}

/// The file's text for `hosts`: the newest first until [`MAX_BYTES`] would be passed.
fn text(hosts: &BTreeMap<String, Zoom>) -> String {
    let mut newest: Vec<(&String, &Zoom)> = hosts.iter().collect();
    newest.sort_by(|a, b| b.1.changed.cmp(&a.1.changed).then_with(|| a.0.cmp(b.0)));
    let most = usize::try_from(MAX_BYTES).unwrap_or(usize::MAX);
    // `{"version":1,"hosts":{` and `}}`, with room for the commas.
    let mut used = 24;
    let mut kept = Map::new();
    for (host, zoom) in newest {
        let entry = json!({"percent": zoom.percent, "changed": zoom.changed});
        let size = host.len() + entry.to_string().len() + 4;
        if used + size > most {
            break;
        }
        used += size;
        kept.insert(host.clone(), entry);
    }
    json!({"version": VERSION, "hosts": kept}).to_string()
}

/// Writes `mine` in `directory`, which is made private if it is missing, over what is there
/// already. A file there that may not be read, or of another version, is not replaced.
fn write(directory: &Path, mine: &BTreeMap<String, Zoom>) -> io::Result<()> {
    let theirs = read_checked(directory)?;
    let directory = PrivateDir::open(directory)?;
    crate::sessions::record::replace_file(&directory, FILE, PART, &text(&merged(mine, theirs)))
}

#[cfg(all(test, unix))]
mod tests;
