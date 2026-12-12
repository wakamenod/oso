//! The crash record: a file that says oso ended in a panic, or hung, which is announced once at
//! the next start (ADR 0279).
//!
//! Must not depend on: `app`, `dispatch`, winit or the editor; it is given what to say, and
//! knows of no buffer.
//!
//! A record never holds text: not the panic's message, which may quote a buffer (ADR 0028,
//! ADR 0051), and no buffer's name or path. It says oso's version, when, and where: a panic's
//! thread, place and stack, or what a hang was handling and for how long. A record is
//! `<seconds>-<process>-<panic|hang>.txt` in `crashes` under oso's state directory, a private
//! directory (`0700`), each file made under a temporary name with mode `0600` and put where
//! nothing is. Once announced, or once a hang ends and the person is told there, it is
//! renamed `<…>.seen.txt`. The newest [`KEPT`] stay, and older ones are removed as the next
//! start announces.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use oso_platform::file_meta;
use oso_platform::privacy::{PrivateDir, state_dir};

use crate::saver::{PRIVATE_MODE, Temporary, all_digits, sync_directory, unless_unsupported};

/// The first line of every record, with the format's version.
const HEADER: &str = "oso-crash-record 1";

/// How many records stay, seen or not.
const KEPT: usize = 20;

/// How much of a record the announcement reads: its first lines, before the stack.
const READ_LIMIT: u64 = 8 * 1024;

/// How long a piece of a record the announcement quotes may be.
const QUOTED: usize = 200;

/// Where the records go: `crashes` under oso's directory of per-user state. Asks the
/// environment and not the disk.
pub fn directory() -> Option<PathBuf> {
    Some(state_dir()?.join("crashes"))
}

/// What ended oso, or held it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Panic,
    Hang,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Panic => "panic",
            Self::Hang => "hang",
        }
    }
}

/// Records a panic that ends the process: on `thread`, at `location`, with `stack`.
pub(super) fn write_panic(
    directory: &Path,
    location: &str,
    thread: &str,
    stack: &str,
    now: SystemTime,
) -> io::Result<PathBuf> {
    let body = format!("thread {thread}\nat {location}\nstack\n{stack}\n");
    write(directory, Kind::Panic, &body, now)
}

/// Records a hang: what the UI thread was handling, as a line names it, and for how long so far.
pub(super) fn write_hang(
    directory: &Path,
    what: &str,
    seconds: u64,
    now: SystemTime,
) -> io::Result<PathBuf> {
    let body = format!("in {what}\nseconds {seconds}\n");
    write(directory, Kind::Hang, &body, now)
}

fn write(directory: &Path, kind: Kind, body: &str, now: SystemTime) -> io::Result<PathBuf> {
    let directory = PrivateDir::open(directory)?;
    let seconds = seconds_of(now);
    let target = directory.path().join(format!(
        "{seconds}-{}-{}.txt",
        std::process::id(),
        kind.as_str()
    ));
    let (temporary, mut file) = Temporary::create(directory.path(), PRIVATE_MODE)?;
    file_meta::seal(&file)?;
    write!(
        file,
        "{HEADER}\nversion {}\nwritten {seconds}\nwhat {}\n{body}",
        env!("CARGO_PKG_VERSION"),
        kind.as_str()
    )?;
    unless_unsupported(file.sync_all())?;
    drop(file);
    temporary.put_where_nothing_is(&target)?;
    let _ = sync_directory(directory.path());
    Ok(target)
}

/// The hang recorded at `record` has ended at `now`, and the person was told: the record says
/// when, and counts as announced. Returns where it is now.
pub(super) fn hang_ended(record: &Path, now: SystemTime) -> io::Result<PathBuf> {
    let mut file = OpenOptions::new().append(true).open(record)?;
    writeln!(file, "ended {}", seconds_of(now))?;
    drop(file);
    let seen = seen_path(record).ok_or_else(|| io::Error::other("not a record's name"))?;
    fs::rename(record, &seen)?;
    Ok(seen)
}

/// Looks for records not yet announced in `directory`, marks them seen, removes all but the
/// newest [`KEPT`], and returns what to tell the person, if anything. Off the UI thread: it
/// reads the disk. Creates nothing.
pub(super) fn announce(directory: &Path) -> Option<String> {
    let directory = PrivateDir::existing(directory).ok()??;
    let mut records: Vec<(u64, String, bool)> = fs::read_dir(directory.path())
        .ok()?
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            let (seconds, seen) = parse_name(&name)?;
            Some((seconds, name, seen))
        })
        .collect();
    records.sort_unstable();
    let unseen: Vec<PathBuf> = (records.iter())
        .filter(|(_, _, seen)| !seen)
        .map(|(_, name, _)| directory.path().join(name))
        .collect();
    let said = unseen.last().map(|newest| {
        let earlier = unseen.len() - 1;
        let what = summary(newest).unwrap_or_else(|| "it said no more".to_owned());
        let shown = seen_path(newest).unwrap_or_else(|| newest.clone());
        let mut said = format!("oso {what}. Record: {}", shown.display());
        if earlier > 0 {
            said.push_str(&format!(" ({earlier} earlier beside it)"));
        }
        said
    });
    for path in &unseen {
        if let Some(seen) = seen_path(path) {
            let _ = fs::rename(path, seen);
        }
    }
    let excess = records.len().saturating_sub(KEPT);
    for (_, name, seen) in &records[..excess] {
        let name = if *seen {
            name.clone()
        } else {
            seen_name(name).unwrap_or_else(|| name.clone())
        };
        let _ = fs::remove_file(directory.path().join(name));
    }
    said
}

/// What the announcement says of the record at `path`: `crashed last time (panic at …)` or
/// `was stuck last time (in …, for 5 s or more)`.
fn summary(path: &Path) -> Option<String> {
    let mut head = String::new();
    File::open(path)
        .ok()?
        .take(READ_LIMIT)
        .read_to_string(&mut head)
        .ok()?;
    let mut lines = head.lines();
    if lines.next()? != HEADER {
        return None;
    }
    let value = |key: &str| {
        let prefix = format!("{key} ");
        head.lines()
            .take_while(|line| *line != "stack")
            .find_map(|line| line.strip_prefix(&prefix))
            .map(quoted)
    };
    match value("what")?.as_str() {
        "panic" => Some(format!(
            "crashed last time (panic at {})",
            value("at").unwrap_or_else(|| "an unknown place".to_owned())
        )),
        "hang" => Some(format!(
            "was stuck last time (in {}, for {} s or more) and did not come back",
            value("in").unwrap_or_else(|| "an event".to_owned()),
            value("seconds").unwrap_or_else(|| "?".to_owned())
        )),
        _ => None,
    }
}

/// `text` as the announcement may quote it: on one line, and not too long.
fn quoted(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(QUOTED)
        .collect()
}

/// The seconds in a record's name, and whether it has been seen, if `name` is a record's.
fn parse_name(name: &str) -> Option<(u64, bool)> {
    let stem = name.strip_suffix(".txt")?;
    let (stem, seen) = stem
        .strip_suffix(".seen")
        .map_or((stem, false), |stem| (stem, true));
    let mut parts = stem.split('-');
    let seconds = parts.next()?;
    let process = parts.next()?;
    let kind = parts.next()?;
    let fits = all_digits(seconds)
        && all_digits(process)
        && matches!(kind, "panic" | "hang")
        && parts.next().is_none();
    fits.then(|| seconds.parse().ok())
        .flatten()
        .map(|s| (s, seen))
}

/// The name a record not yet seen gets once it is.
fn seen_name(name: &str) -> Option<String> {
    match parse_name(name)? {
        (_, false) => Some(format!("{}.seen.txt", name.strip_suffix(".txt")?)),
        (_, true) => None,
    }
}

/// Where the record at `path` is once seen.
pub(super) fn seen_path(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    Some(path.with_file_name(seen_name(name)?))
}

fn seconds_of(now: SystemTime) -> u64 {
    now.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
#[path = "record_tests.rs"]
mod tests;
