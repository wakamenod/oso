//! The directories oso gives a server that needs one of its own (ADR 0356, ADR 0359): `jdtls/<hash>`
//! and `kotlin-lsp/<hash>` in oso's state directory, one for each root. More oso processes on a
//! root get `-2` to `-4` after it for jdtls, and wait for the one there is for kotlin-lsp, whose
//! index has one lock for each project. Each is locked while a server uses it, and removed once its
//! project is gone.
//!
//! Must not depend on: the window system or the editor; it runs in the gate, on the server's
//! thread.
//!
//! - A directory is used or removed only if its `root` file holds the full path that its name is
//!   the hash of. The hash is a name and no proof: it resists no made-up collision.
//! - The lock is held by oso and by the server, which gets the open file: a server that outlives
//!   its oso keeps its directory. On Windows oso alone holds it.
//! - Directories are chosen, made and removed under one more lock, `jdtls/lock` or
//!   `kotlin-lsp/lock`, which no one holds while it waits for a directory.
//! - Removal follows no link, stays on one file system, and leaves a directory it is unsure of.
//! - The file `imported` says that oso had the project imported by itself, which it does once.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_lsp::server::FirstImport;
use oso_platform::file_meta::Directory;
use oso_platform::privacy::PrivateDir;

use crate::config::Keeps;
use crate::sessions::record::{lock_file, read_file, replace_file};

/// The word before the data directory in jdtls's command.
const DATA: &str = "-data";
/// What names it in kotlin-lsp's, before a `=` or as a word of its own.
const SYSTEM_PATH: &str = "--system-path";
/// The lock's name, in each directory and beside them all.
const LOCK: &str = "lock";
/// The file that holds the root's full path, and its name while it is written.
const ROOT: &str = "root";
const ROOT_PART: &str = "root.part";
/// The file that says a project's first import was asked for, and its name while it is written.
const IMPORTED: &str = "imported";
const IMPORTED_PART: &str = "imported.part";
/// The longest path kept.
const ROOT_MAX: u64 = 64 * 1024;
/// How long another oso may choose or remove directories before this one gives up.
const CHOOSING_WAIT: Duration = Duration::from_secs(10);
/// How often a directory in use is looked at again.
const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// What follows the hash: one oso's server each.
const PLACES: [&str; 4] = ["", "-2", "-3", "-4"];

/// How one server's directories are kept.
struct Way {
    /// The directory that holds them all.
    folder: &'static str,
    places: &'static [&'static str],
    /// How long one in use is waited for.
    wait: Duration,
    /// Whose projects they are, for a person.
    language: &'static str,
}

/// `keeps`' way.
fn way(keeps: Keeps) -> Way {
    match keeps {
        Keeps::Jdtls => Way {
            folder: "jdtls",
            places: &PLACES,
            wait: Duration::ZERO,
            language: "Java",
        },
        // A server that ends writes its index first: up to 8 s, tried.
        Keeps::KotlinLsp => Way {
            folder: "kotlin-lsp",
            places: &PLACES[..1],
            wait: Duration::from_secs(15),
            language: "Kotlin",
        },
    }
}

/// The directory an entry's server needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Wanted {
    keeps: Keeps,
    /// The entry's command names a place for the data itself, which then stands.
    named: bool,
}

impl Wanted {
    /// What the server of `command` needs. jdtls needs none when the command names one; kotlin-lsp
    /// does, for the lock and the word on its import.
    pub(super) fn of(keeps: Keeps, command: &[String]) -> Option<Self> {
        let named = command.iter().any(|word| match keeps {
            Keeps::Jdtls => word == DATA,
            Keeps::KotlinLsp => word.split('=').next() == Some(SYSTEM_PATH),
        });
        (keeps == Keeps::KotlinLsp || !named).then_some(Self { keeps, named })
    }
}
/// The most directories one start removes, tens of megabytes each: the next goes on.
const REMOVED_MAX: usize = 4;

/// A directory taken for a server's run.
#[derive(Debug)]
pub(super) struct Taken {
    /// Held for as long as it is open, here or in the server.
    pub lock: File,
    /// The words that name it to the server.
    pub args: Vec<OsString>,
    /// Marks the project's first import, if it had none and the server imports when asked.
    pub first_import: Option<FirstImport>,
}

/// Takes the directory `wanted` in `state`, oso's state directory, for a server of `root`, and
/// removes those of projects that are gone. It may wait for a server that still ends, until
/// `stopped` says that the start is no longer wanted.
///
/// # Errors
///
/// Why none can be had, for a person.
pub(super) fn take(
    state: &Path,
    root: &Path,
    wanted: Wanted,
    stopped: &dyn Fn() -> bool,
) -> Result<Taken, String> {
    take_within(state, root, wanted, stopped, way(wanted.keeps).wait)
}

/// As [`take`], waiting for `wait` at most.
fn take_within(
    state: &Path,
    root: &Path,
    wanted: Wanted,
    stopped: &dyn Fn() -> bool,
    wait: Duration,
) -> Result<Taken, String> {
    let failed = |e: io::Error| format!("no directory for its data: {e}");
    let way = way(wanted.keeps);
    let root = root.to_str().ok_or("its project's path is not Unicode")?;
    PrivateDir::open(state).map_err(failed)?;
    let all = PrivateDir::open(state.join(way.folder)).map_err(failed)?;
    let until = Instant::now() + wait;
    let mut cleaned = false;
    loop {
        // Let go before the wait, so that other projects' servers start meanwhile.
        let choosing = lock_file(&all, LOCK, CHOOSING_WAIT)
            .map_err(failed)?
            .ok_or("the directory for its data cannot be locked")?;
        let taken = choose(&all, root, &way, wanted).map_err(failed)?;
        if !std::mem::replace(&mut cleaned, true) {
            remove_gone(&all, &way);
        }
        drop(choosing);
        // The session looks at no ask while it waits here. One taken is let go.
        if stopped() {
            return Err("it was stopped first".into());
        }
        match taken {
            Some(taken) => return Ok(taken),
            None if Instant::now() < until => std::thread::sleep(LOOK_AGAIN),
            None => return Err(none_left(wanted.keeps)),
        }
    }
}

/// Why no directory was left, for a person.
fn none_left(keeps: Keeps) -> String {
    match keeps {
        Keeps::Jdtls => format!(
            "all {} directories for its data are in use by other servers, or not to be trusted",
            PLACES.len()
        ),
        Keeps::KotlinLsp => "another oso's Kotlin server uses this project, or the directory for \
                             its data is not to be trusted"
            .into(),
    }
}

/// The first place of `root`'s that no server uses, made if it is missing.
fn choose(all: &PrivateDir, root: &str, way: &Way, wanted: Wanted) -> io::Result<Option<Taken>> {
    let hash = hash_of(root);
    for place in way.places {
        let Ok(directory) = PrivateDir::open(all.path().join(format!("{hash}{place}"))) else {
            continue;
        };
        let Ok(Some(lock)) = lock_file(&directory, LOCK, Duration::ZERO) else {
            continue;
        };
        match root_in(directory.path()) {
            Ok(Some(kept)) if kept == root => {}
            // Only one with nothing in it yet: what else is there is not known to be ours.
            Ok(None) if is_new(directory.path())? => {
                replace_file(&directory, ROOT, ROOT_PART, root)?;
            }
            _ => continue,
        }
        let first_import = (wanted.keeps == Keeps::KotlinLsp)
            .then(|| first_import(directory.path()))
            .flatten();
        return Ok(Some(Taken {
            lock,
            args: args(directory.path(), wanted),
            first_import,
        }));
    }
    Ok(None)
}

/// The words that name `directory` to the server.
fn args(directory: &Path, wanted: Wanted) -> Vec<OsString> {
    let at = |name| directory.join(name).into_os_string();
    match wanted.keeps {
        _ if wanted.named => Vec::new(),
        Keeps::Jdtls => vec![
            "-configuration".into(),
            at("configuration"),
            DATA.into(),
            at("data"),
        ],
        Keeps::KotlinLsp => {
            let mut word = OsString::from(SYSTEM_PATH);
            word.push("=");
            word.push(at("system"));
            vec![word]
        }
    }
}

/// The mark of the first import in `directory`, if it has none. Any doubt says it was imported, as
/// an import runs the project's build.
fn first_import(directory: &Path) -> Option<FirstImport> {
    let there = std::fs::symlink_metadata(directory.join(IMPORTED));
    if !matches!(there, Err(e) if e.kind() == io::ErrorKind::NotFound) {
        return None;
    }
    let directory = directory.to_owned();
    Some(FirstImport(Box::new(move || {
        PrivateDir::open(&directory)
            .and_then(|directory| replace_file(&directory, IMPORTED, IMPORTED_PART, "1\n"))
            .map_err(|e| format!("that it was cannot be kept: {e}"))
    })))
}

/// Whether `directory` holds nothing but what is made before its `root` file.
fn is_new(directory: &Path) -> io::Result<bool> {
    for entry in std::fs::read_dir(directory)? {
        let name = entry?.file_name();
        if name != LOCK && name != ROOT_PART {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The path `directory`'s `root` file holds: `None` if there is no file.
fn root_in(directory: &Path) -> io::Result<Option<String>> {
    let Some(bytes) = read_file(directory, ROOT, ROOT_MAX)? else {
        return Ok(None);
    };
    String::from_utf8(bytes).map(Some).map_err(io::Error::other)
}

/// Removes the directories in `all` whose project is gone and that no server uses, a few at a
/// time. The caller holds `all`'s lock.
fn remove_gone(all: &PrivateDir, way: &Way) {
    let Ok(entries) = std::fs::read_dir(all.path()) else {
        return;
    };
    let gone = entries.flatten().filter_map(|entry| {
        is_gone(all, way, &entry.file_name()).map(|root| (entry.file_name(), root))
    });
    let language = way.language;
    for (name, root) in gone.take(REMOVED_MAX) {
        match remove(all, &name) {
            Ok(true) => {
                log::info!("removed the data of a {language} project that is gone: {root:?}");
            }
            Ok(false) => {}
            Err(e) => {
                log::warn!("cannot remove the data of a {language} project that is gone: {e}");
            }
        }
    }
}

/// The root of the directory `name` in `all`, if `name` is one of ours, private and no link, its
/// `root` file names a path with that hash, and nothing is at that path. Any doubt keeps it.
fn is_gone(all: &PrivateDir, way: &Way, name: &OsStr) -> Option<PathBuf> {
    let name = name.to_str()?;
    let (hash, place) = name.split_at_checked(HASH_LETTERS)?;
    if !way.places.contains(&place) {
        return None;
    }
    // A link, or a directory others can write to, is refused here.
    let directory = PrivateDir::existing(all.path().join(name)).ok()??;
    let root = root_in(directory.path()).ok()??;
    if hash_of(&root) != hash {
        return None;
    }
    let root = PathBuf::from(root);
    let there = std::fs::symlink_metadata(&root);
    let nothing = matches!(there, Err(e) if e.kind() == io::ErrorKind::NotFound);
    (root.is_absolute() && nothing).then_some(root)
}

/// Removes the directory `name` in `all`, unless a server uses it.
fn remove(all: &PrivateDir, name: &OsStr) -> io::Result<bool> {
    let directory = PrivateDir::open(all.path().join(name))?;
    let lock = match lock_file(&directory, LOCK, Duration::ZERO) {
        Ok(Some(lock)) => lock,
        Ok(None) => return Ok(false),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
        Err(e) => return Err(e),
    };
    // The `root` file goes last: one removed in part is still known at the next start.
    let inside = Directory::open(directory.path())?;
    for entry in std::fs::read_dir(directory.path())? {
        let entry = entry?.file_name();
        if entry != ROOT && entry != LOCK {
            inside.remove_tree(&entry, &|| false, &mut || {})?;
        }
    }
    // No one takes it meanwhile, as `all` is locked; Windows removes no open file.
    drop((inside, lock));
    Directory::open(all.path())?.remove_tree(name, &|| false, &mut || {})?;
    Ok(true)
}

/// How many letters [`hash_of`] gives.
const HASH_LETTERS: usize = 32;

/// The name of `root`'s directory: the 128-bit FNV-1a of its bytes, in hexadecimal.
pub(in crate::app) fn hash_of(root: &str) -> String {
    const BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    let hash = root.bytes().fold(BASIS, |hash, byte| {
        (hash ^ u128::from(byte)).wrapping_mul(PRIME)
    });
    format!("{hash:032x}")
}

#[cfg(test)]
mod tests;
