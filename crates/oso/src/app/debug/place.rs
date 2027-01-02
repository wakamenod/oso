//! Where oso has a program built that is not the project's to keep (ADR 0371): a directory for each start, private
//! and oso's own, which goes with its session.
//!
//! Must not depend on: the editor's state, or what the program is.
//!
//! - Each is `debug/go/<pid>-<n>`, or `debug/python/<pid>-<n>` for a script of oso's, in oso's state directory, `n` being the start's number, so that two of oso's
//!   never share one. What leads there is checked as any private directory: this user's, `0700`, and no link.
//! - **What is removed** is only a directory with a name of exactly that form, whose oso has gone, or which this
//!   one made. Of what is in it only files and links go, never a directory: nothing else was put there.
//! - One left by a crash goes at the next start.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;

use oso_platform::privacy::PrivateDir;
use oso_platform::process::start_time;

/// The place of one start's program. It is removed when this is dropped, by a thread of its own.
#[derive(Debug)]
pub(super) struct Place(PathBuf);

impl Place {
    /// The one of the start `number`, below oso's state directory `state`. Nothing is made yet.
    pub(super) fn of(state: &Path, number: u64) -> Self {
        Self(all(state).join(name(number)))
    }

    /// As [`Place::of`], for a script of oso's that the start `number` runs.
    pub(super) fn of_script(state: &Path, number: u64) -> Self {
        Self(state.join("debug").join("python").join(name(number)))
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }

    /// Removes it now. This reads and writes the disk.
    pub(super) fn remove(mut self) {
        clear(&std::mem::take(&mut self.0));
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let place = std::mem::take(&mut self.0);
        if !place.as_os_str().is_empty() {
            let clears = move || clear(&place);
            // Without a thread it goes at a later start.
            let _ = thread::Builder::new()
                .name("oso-debug-clear".into())
                .spawn(clears);
        }
    }
}

/// What the one of the start `number` is called.
fn name(number: u64) -> String {
    format!("{}-{number}", std::process::id())
}

/// The directory of the programs' ones.
fn all(state: &Path) -> PathBuf {
    state.join("debug").join("go")
}

/// Makes the directory `place`, that of a [`Place`], empty, once those that other osos left are gone.
///
/// # Errors
///
/// Why it cannot be made, for a person.
pub(super) fn make(place: &Path) -> Result<(), String> {
    let said = |error: io::Error| format!("There is no place for the program: {error}");
    let above = place.parent().unwrap_or(place);
    let above = PrivateDir::open(above).map_err(said)?;
    remove_left(above.path());
    // One of this number can only be of an oso that had this process's number before.
    clear(place);
    if fs::symlink_metadata(place).is_ok() {
        return Err(format!("{} is not oso's", place.display()));
    }
    PrivateDir::open(place).map_err(said)?;
    Ok(())
}

/// Removes those in `above` whose oso has gone.
fn remove_left(above: &Path) {
    let own = std::process::id();
    for entry in fs::read_dir(above).into_iter().flatten().flatten() {
        let left = (entry.file_name().to_str())
            .and_then(owner)
            .is_some_and(|pid| pid != own && start_time(pid).is_ok_and(|at| at.is_none()));
        if left {
            clear(&entry.path());
        }
    }
}

/// The process that made the directory `name`, if it is named as one of these.
fn owner(name: &str) -> Option<u32> {
    let is_number =
        |digits: &str| !digits.starts_with('0') && digits.bytes().all(|b| b.is_ascii_digit());
    let (pid, start) = name.split_once('-')?;
    if !is_number(pid) || !is_number(start) {
        return None;
    }
    start.parse::<u64>().ok()?;
    pid.parse().ok()
}

/// Removes the files in `place` and then itself, unless it is a link or holds a directory. What does not go
/// stays for a later start.
fn clear(place: &Path) {
    if !fs::symlink_metadata(place).is_ok_and(|found| found.is_dir()) {
        return;
    }
    for entry in fs::read_dir(place).into_iter().flatten().flatten() {
        let _ = fs::remove_file(entry.path());
    }
    let _ = fs::remove_dir(place);
}

#[cfg(all(test, unix))]
mod tests;
