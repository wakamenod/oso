//! Which Android emulators run and can be spoken to (ADR 0380, step 3): what each one's own file
//! says, if the file and the process that it names can be trusted that far.
//!
//! Must not depend on: how an emulator is spoken to.
//!
//! - An emulator that was started with the option for it writes `pid_PID.ini` with its port and its
//!   token into a folder of the person's caches. Nothing else is read, and nothing is written.
//! - The folder and the file must be the person's own, no links, and not writable by others. The
//!   process must run, must have begun before the file was written, and its program must be called as an
//!   emulator's is. The name is a sign and no proof: a program of the person's could take it.
//! - Whose is the person's is told by the home directory's owner: the standard library does not give a
//!   process's user ID. If the home cannot be looked at, nothing is found.
//! - The token is never printed: [`Token`] shows nothing of itself, and only [`Reached`] gives it.

use std::ffi::OsStr;
use std::fmt;
use std::fs::Metadata;
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;

use oso_platform::file_meta::Directory;
use oso_platform::process::{Carried, start_time};

mod reached;

pub(super) use reached::{Reached, Unreached};

/// Where an emulator says on macOS that it runs, under the home directory: the folder's parent, and it.
const PARENT: &str = "Library/Caches/TemporaryItems/avd";
const FOLDER: &str = "running";

/// The most files looked at, and the most bytes of one.
const MAX_FILES: usize = 64;
const MAX_FILE: u64 = 64 << 10;

/// What an emulator's program is called at the start.
const PROGRAM: &str = "qemu-system-";

/// The longest ID of a device, and the longest token.
const MAX_ID: usize = 128;
const MAX_TOKEN: usize = 1024;

/// What an emulator wants to hear from who speaks to it.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Token(String);

impl Token {
    /// `text`, if it can stand in curl's configuration as it is.
    fn of(text: &str) -> Option<Self> {
        let fits = |b: u8| b.is_ascii_alphanumeric() || b"._~+/=-".contains(&b);
        ((1..=MAX_TOKEN).contains(&text.len()) && text.bytes().all(fits))
            .then(|| Self(text.to_owned()))
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(withheld)")
    }
}

/// An emulator that runs and can be spoken to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Found {
    /// Its device's ID.
    pub(super) id: String,
    pub(super) port: u16,
    pub(super) token: Token,
    pub(super) process: Carried,
}

/// Whether `id` can be a device's: letters, digits, `_`, `.` and `-`, and no option of a program's.
pub(super) fn is_id(id: &str) -> bool {
    (1..=MAX_ID).contains(&id.len())
        && !id.starts_with('-')
        && (id.bytes()).all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

/// The process with an ID: when it started, and what its program is called.
type Look<'a> = &'a dyn Fn(u32) -> Option<(SystemTime, String)>;

/// Those of the person whose home directory `home` is, by their devices' IDs.
pub(super) fn all(home: &Path) -> Vec<Found> {
    found(home, &process).unwrap_or_default()
}

/// The one whose device's ID is `id`.
pub(super) fn one(home: &Path, id: &str) -> Option<Found> {
    all(home).into_iter().find(|found| found.id == id)
}

fn process(pid: u32) -> Option<(SystemTime, String)> {
    let started = start_time(pid).ok()??;
    let program = Carried::new(pid, started).program().ok()?;
    let name = program.file_name()?.to_str()?;
    Some((started, name.to_owned()))
}

fn found(home: &Path, look: Look<'_>) -> io::Result<Vec<Found>> {
    let owner = std::fs::metadata(home)?.uid();
    let Some(folder) = Directory::open(&home.join(PARENT))?.open_directory(OsStr::new(FOLDER))?
    else {
        return Ok(Vec::new());
    };
    if !is_own(&folder.metadata()?, owner) {
        return Ok(Vec::new());
    }
    let mut found: Vec<Found> = (folder.entries()?.filter_map(Result::ok))
        .filter_map(|entry| Some((pid_of(entry.name.to_str()?)?, entry.name)))
        .take(MAX_FILES)
        .filter_map(|(pid, name)| {
            let (file, metadata) = folder.open_file(&name).ok()??;
            if !metadata.is_file() || !is_own(&metadata, owner) {
                return None;
            }
            let mut text = String::new();
            (file.take(MAX_FILE + 1).read_to_string(&mut text)).ok()?;
            let (started, program) = look(pid)?;
            let its = text.len() as u64 <= MAX_FILE
                && started <= metadata.modified().ok()?
                && program.starts_with(PROGRAM);
            its.then(|| said(&text, Carried::new(pid, started)))?
        })
        .collect();
    // Two cannot run for one device, but a start may be under way: the later one counts.
    found.sort_by(|a, b| {
        let later = b.process.started().cmp(&a.process.started());
        a.id.cmp(&b.id).then(later)
    });
    found.dedup_by(|a, b| a.id == b.id);
    Ok(found)
}

/// Whether it is `owner`'s, and nobody else can write to it.
fn is_own(metadata: &Metadata, owner: u32) -> bool {
    metadata.uid() == owner && metadata.mode() & 0o022 == 0
}

/// The process whose file is called `name`.
fn pid_of(name: &str) -> Option<u32> {
    let pid = name.strip_prefix("pid_")?.strip_suffix(".ini")?;
    // `parse` takes a sign too.
    (pid.bytes().all(|b| b.is_ascii_digit())).then(|| pid.parse().ok())?
}

/// What `text`, the file of `process`, says, if it says all of it.
pub(super) fn said(text: &str, process: Carried) -> Option<Found> {
    let of = |name: &str| {
        let mut lines = text.lines().filter_map(|line| line.split_once('='));
        lines.find(|(key, _)| *key == name).map(|(_, value)| value)
    };
    Some(Found {
        id: of("avd.id").filter(|id| is_id(id))?.to_owned(),
        port: of("grpc.port")?.parse().ok().filter(|&port| port != 0)?,
        token: Token::of(of("grpc.token")?)?,
        process,
    })
}

#[cfg(test)]
mod tests;
