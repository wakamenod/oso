//! The Org files whose tangle targets the person said yes to (ADR 0228, "Tangle: reach and the
//! one-time question"), in `org/tangle-files` under the state directory, mode `0600`, never in
//! `config.toml`, which the author tangles from an Org file of their own.
//!
//! Must not depend on: the tangle's plan or the question; this keeps paths and nothing else.
//!
//! - Each record is an Org file's canonical path on a line, then its targets, each on a line
//!   of its own after a tab, as the plan's target set gives them: absolute, sorted, each once.
//!   After the Org file's path and a tab comes its stamp as oso last saved or read it unmarked
//!   (ADR 0228, step 7): its time in seconds and nanoseconds, its length, and its device and
//!   inode or `-`. No path kept holds a tab or a line break, so neither part can pass for the
//!   other. A record with no stamp, as step 6 wrote them, or one that cannot be read, has none.
//! - A thread of its own reads the file once, then applies each change to what the file holds
//!   by then, and writes it whole through a `.part`, so that another instance's records stay. A
//!   file it could not read, as one past [`MOST_BYTES`] or not this user's, is never replaced.
//!   The UI thread never waits: a tangle planned before the read waits for it, and the thread
//!   wakes the event loop once it has read.
//! - At most [`MOST_FILES`] files, the oldest dropped, and [`MOST_TARGETS`] targets a file. A
//!   path holding a line break or a tab, longer than [`MOST_PATH`] bytes, not absolute, or not
//!   UTF-8, is never remembered, so its file asks each time; such a line read from the file is
//!   dropped, with its record if it names the Org file.
//! - The agent channel never opens, changes or saves the file, in any build, by any name a link
//!   gives it (`app::agent::sites`).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use std::time::{Duration, SystemTime};

use oso_core::buffer::FileStamp;
use oso_platform::privacy::PrivateDir;

use crate::app::agent::sites::TANGLE_FILES;

/// The most bytes of the file read.
const MOST_BYTES: u64 = 256 << 10;
/// The most Org files kept.
pub(super) const MOST_FILES: usize = 1_000;
/// The most targets kept of one Org file: as many as one may have.
pub(super) const MOST_TARGETS: usize = oso_core::org::tangle::MAX_TARGETS;
/// The longest path kept, in bytes.
const MOST_PATH: usize = 4 << 10;

/// An Org file and the targets the person said yes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Record {
    /// The Org file's canonical path.
    pub(super) file: PathBuf,
    /// Its targets: absolute, sorted, each once.
    pub(super) targets: Vec<PathBuf>,
    /// The Org file as oso last saved or read it with no mark (ADR 0228, step 7), if known.
    pub(super) stamp: Option<FileStamp>,
}

/// A change to the file.
enum Job {
    /// Keep this record, in place of any for its file, as the newest.
    Set(Record),
    /// Drop the record of this file.
    Forget(PathBuf),
}

/// The records, as the UI thread holds them.
#[derive(Default)]
pub(super) struct Remembered {
    /// The oldest first.
    records: Vec<Record>,
    /// What the thread read at its start, until taken.
    read: Option<Receiver<Vec<Record>>>,
    jobs: Option<Sender<Job>>,
}

impl Remembered {
    /// Starts the thread that reads and writes the file in `directory`, the state directory's
    /// `org/`, which calls `wake` once it has read. With none, as in tests, nothing is read or
    /// written.
    pub(super) fn start(directory: Option<PathBuf>, wake: impl Fn() + Send + 'static) -> Self {
        let Some(directory) = directory else {
            return Self::default();
        };
        let (found, read) = mpsc::channel();
        let (jobs, waiting) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("oso-tangle-files".into())
            .spawn(move || run(&directory, &found, &wake, &waiting));
        match spawned {
            Ok(_) => Self {
                records: Vec::new(),
                read: Some(read),
                jobs: Some(jobs),
            },
            Err(e) => {
                log::warn!("the Org files that tangle unasked will not be kept: {e}");
                Self::default()
            }
        }
    }

    /// Takes what the thread read, once it has. Records kept here since go over it.
    pub(super) fn take_read(&mut self) {
        let Some(read) = &self.read else {
            return;
        };
        let Ok(found) = read.try_recv() else {
            return;
        };
        self.read = None;
        let mut records = found;
        for record in std::mem::take(&mut self.records) {
            put(&mut records, record);
        }
        self.records = records;
    }

    /// Whether the file was read, or never will be: until then nothing is known to be approved.
    pub(super) fn ready(&self) -> bool {
        self.read.is_none()
    }

    /// The targets the person said yes to for the Org file at `file`, its canonical path.
    pub(super) fn targets(&self, file: &Path) -> Option<&[PathBuf]> {
        (self.records.iter())
            .find(|record| record.file == file)
            .map(|record| record.targets.as_slice())
    }

    /// The Org file at `file` as oso last saved or read it unmarked, if it is kept with a stamp.
    pub(super) fn stamp(&self, file: &Path) -> Option<FileStamp> {
        (self.records.iter())
            .find(|record| record.file == file)
            .and_then(|record| record.stamp)
    }

    /// Keeps `stamp` for `file`, if it is kept: the person saved it unmarked.
    pub(super) fn restamp(&mut self, file: &Path, stamp: FileStamp) {
        let Some(record) = self.records.iter().find(|record| record.file == file) else {
            return;
        };
        if record.stamp == Some(stamp) {
            return;
        }
        let record = Record {
            stamp: Some(stamp),
            ..record.clone()
        };
        put(&mut self.records, record.clone());
        self.send(Job::Set(record));
    }

    /// The Org files kept, the newest first.
    pub(super) fn files(&self) -> impl Iterator<Item = &Path> {
        self.records
            .iter()
            .rev()
            .map(|record| record.file.as_path())
    }

    /// Keeps `targets` for `file`, with its `stamp`, here and in the file: false if either is
    /// no path to keep, or there are too many targets, so that the file asks each time.
    pub(super) fn remember(
        &mut self,
        file: &Path,
        targets: &[PathBuf],
        stamp: Option<FileStamp>,
    ) -> bool {
        let record = Record {
            file: file.to_path_buf(),
            targets: targets.to_vec(),
            stamp,
        };
        if !keeps(&record) {
            return false;
        }
        put(&mut self.records, record.clone());
        self.send(Job::Set(record));
        true
    }

    /// Forgets `file`, here and in the file: false if it was not kept.
    pub(super) fn forget(&mut self, file: &Path) -> bool {
        let before = self.records.len();
        self.records.retain(|record| record.file != file);
        let forgot = self.records.len() != before;
        if forgot {
            self.send(Job::Forget(file.to_path_buf()));
        }
        forgot
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs
            && jobs.send(job).is_err()
        {
            log::warn!(
                "the Org files that tangle unasked could not be written: their thread ended"
            );
        }
    }
}

/// Puts `record` in `records` as the newest, in place of any for its file, dropping the oldest
/// past [`MOST_FILES`].
fn put(records: &mut Vec<Record>, record: Record) {
    records.retain(|held| held.file != record.file);
    records.push(record);
    if records.len() > MOST_FILES {
        let over = records.len() - MOST_FILES;
        records.drain(..over);
    }
}

/// Whether `path` is one the file keeps.
fn kept_path(path: &Path) -> Option<&str> {
    let text = path.to_str()?;
    let fits = path.is_absolute()
        && !text.is_empty()
        && text.len() <= MOST_PATH
        && !text.contains(['\n', '\r', '\t']);
    fits.then_some(text)
}

/// Whether the file keeps `record`.
fn keeps(record: &Record) -> bool {
    kept_path(&record.file).is_some()
        && record.targets.len() <= MOST_TARGETS
        && record
            .targets
            .iter()
            .all(|target| kept_path(target).is_some())
}

/// The records the file's bytes hold, the oldest first, each file once.
fn parse(bytes: &[u8]) -> Vec<Record> {
    let mut records: Vec<Record> = Vec::new();
    let mut current: Option<Record> = None;
    let mut spoilt = false;
    let finish = |current: Option<Record>, spoilt: bool, records: &mut Vec<Record>| {
        if let Some(record) = current
            && !spoilt
        {
            put(records, record);
        }
    };
    for line in bytes.split(|&b| b == b'\n') {
        if let Some(target) = line.strip_prefix(b"\t") {
            // A target that is not kept spoils its record, which would ask anyway.
            let path = std::str::from_utf8(target).ok().map(PathBuf::from);
            match (&mut current, path) {
                (Some(record), Some(path))
                    if kept_path(&path).is_some() && record.targets.len() < MOST_TARGETS =>
                {
                    record.targets.push(path);
                }
                _ => spoilt = true,
            }
            continue;
        }
        if line.is_empty() {
            continue;
        }
        finish(current.take(), spoilt, &mut records);
        spoilt = false;
        let (file, stamp) = match line.iter().position(|&b| b == b'\t') {
            Some(at) => (&line[..at], parse_stamp(&line[at + 1..])),
            None => (line, None),
        };
        let path = std::str::from_utf8(file).ok().map(PathBuf::from);
        current = path
            .filter(|path| kept_path(path).is_some())
            .map(|file| Record {
                file,
                targets: Vec::new(),
                stamp,
            });
    }
    finish(current, spoilt, &mut records);
    for record in &mut records {
        record.targets.sort();
        record.targets.dedup();
    }
    records
}

/// The file's text for `records`.
fn text(records: &[Record]) -> String {
    let mut text = String::new();
    for record in records {
        let Some(file) = kept_path(&record.file) else {
            continue;
        };
        text.push_str(file);
        if let Some(stamp) = record.stamp.and_then(stamp_text) {
            text.push('\t');
            text.push_str(&stamp);
        }
        text.push('\n');
        for target in record.targets.iter().filter_map(|target| kept_path(target)) {
            text.push('\t');
            text.push_str(target);
            text.push('\n');
        }
    }
    text
}

/// `stamp` as a record keeps it, if its time is one it can say.
fn stamp_text(stamp: FileStamp) -> Option<String> {
    let since = stamp.modified.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    let identity = stamp.identity.map_or_else(
        || "-".to_owned(),
        |(device, inode)| format!("{device}:{inode}"),
    );
    Some(format!(
        "{}.{:09} {} {identity}",
        since.as_secs(),
        since.subsec_nanos(),
        stamp.len
    ))
}

/// The stamp `bytes` say, as [`stamp_text`] writes it: none if they say none.
fn parse_stamp(bytes: &[u8]) -> Option<FileStamp> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut parts = text.split(' ');
    let (time, len, identity) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let (seconds, nanos) = time.split_once('.')?;
    let nanos: u32 = (nanos.len() == 9).then(|| nanos.parse().ok()).flatten()?;
    let since = Duration::new(seconds.parse().ok()?, nanos);
    let identity = match identity {
        "-" => None,
        both => {
            let (device, inode) = both.split_once(':')?;
            Some((device.parse().ok()?, inode.parse().ok()?))
        }
    };
    Some(FileStamp {
        modified: SystemTime::UNIX_EPOCH.checked_add(since)?,
        len: len.parse().ok()?,
        mode: 0,
        identity,
    })
}

/// The file's records, none if there is none.
fn read(directory: &Path) -> std::io::Result<Vec<Record>> {
    let bytes = crate::sessions::record::read_file(directory, TANGLE_FILES.file, MOST_BYTES)?;
    Ok(bytes.map_or_else(Vec::new, |bytes| parse(&bytes)))
}

/// The thread: reads the file, says what it holds and wakes the loop, then applies each change
/// to what the file holds by then. A file it could not read is never written.
fn run(directory: &Path, found: &Sender<Vec<Record>>, wake: &dyn Fn(), jobs: &Receiver<Job>) {
    let writable = match read(directory) {
        Ok(records) => {
            let _ = found.send(records);
            true
        }
        Err(e) => {
            log::warn!(
                "the Org files that tangle unasked could not be read, so they are not written: {e}"
            );
            let _ = found.send(Vec::new());
            false
        }
    };
    wake();
    for job in jobs {
        if !writable {
            continue;
        }
        if let Err(e) = apply(directory, &job) {
            log::warn!("the Org files that tangle unasked could not be written: {e}");
        }
    }
}

/// Applies `job` to the file as it is now.
fn apply(directory: &Path, job: &Job) -> std::io::Result<()> {
    let mut records = read(directory)?;
    match job {
        Job::Set(record) => put(&mut records, record.clone()),
        Job::Forget(file) => records.retain(|record| record.file != *file),
    }
    let directory = PrivateDir::open(directory)?;
    crate::sessions::record::replace_file(
        &directory,
        TANGLE_FILES.file,
        TANGLE_FILES.part,
        &text(&records),
    )
}

#[cfg(all(test, unix))]
mod tests;
