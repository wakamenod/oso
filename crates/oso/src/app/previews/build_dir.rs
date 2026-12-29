//! The directory of oso's own that a project's previews are built in (ADR 0360, step 6):
//! `previews/swift/<hash>` in oso's state directory, one for each scheme of a project, and for the Mac
//! and the iPhone each.
//!
//! Must not depend on: the editor, or what is built: it reads and writes the disk, so it belongs
//! on a thread.
//!
//! - It stays for the next run of oso, as a first build is slow: for 14 days, and at most 10 do.
//! - It is locked while it is used, as Xcode cannot build twice in one.
//! - **It says whether Xcode may have a file wrong** ([`BuildDir::flag`]). Xcode compiles the copy oso
//!   made, but knows it by the file's own time. So a save between the two leaves it with an old copy
//!   under the new time, and it would not compile that file again until the next save.
//! - The hash is a name alone. A made-up collision gives a build of another project of the same
//!   person's, whose code runs in either case only after its own question.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use oso_platform::file_meta::open_regular_here;
use oso_platform::privacy::PrivateDir;

use super::picture::On;
use super::shelf::{Shelf, Taken};
use crate::app::servers::hash_of;
use crate::sessions::record::replace_file;

/// All of them. Whoever has built in one sweeps it, and so does oso at its start.
pub(super) const BUILDS: Shelf = Shelf {
    directory: "previews/swift",
    most: 10,
    kept: Some(Duration::from_secs(14 * 24 * 60 * 60)),
};
/// How long another oso's build in one is waited for.
const WAIT: Duration = Duration::from_secs(2);

/// The number of the next build, on a line of its own.
const NOTE: &str = "next";
const PART: &str = "next.part";
/// The most bytes read of it.
const MAX_NOTE: u64 = 64;

const IN_USE: &str = "Another oso is drawing this project's previews.";

/// A build directory, for this oso alone until it is dropped.
#[derive(Debug)]
pub(super) struct BuildDir {
    taken: Taken,
    /// What gets the changed copies, and nothing else.
    pub(super) copies: PrivateDir,
    /// What it builds for.
    pub(super) on: On,
    number: u64,
}

impl BuildDir {
    /// The one for `scheme` of `project`, a full path, built for `on`, in the state directory `state`.
    ///
    /// # Errors
    ///
    /// Why there is none, for a person.
    pub(super) fn take(state: &Path, project: &Path, scheme: &str, on: On) -> Result<Self, String> {
        let failed = |e: io::Error| match e.kind() {
            io::ErrorKind::WouldBlock => IN_USE.into(),
            _ => failed(&e),
        };
        let its = match on {
            On::Mac => "",
            On::IPhone => "\niPhone",
        };
        let name = hash_of(&format!("{}\n{scheme}{its}", project.to_string_lossy()));
        let taken = BUILDS.take(state, &name, WAIT).map_err(failed)?;
        Ok(Self {
            copies: PrivateDir::open(taken.dir.path().join("copies")).map_err(failed)?,
            on,
            number: noted(taken.dir.path()).unwrap_or_else(unused),
            taken,
        })
    }

    /// What makes Xcode compile all again once its number is another: an option of the compiler's that no
    /// code asks about. **A number that was left is never used again:** Xcode may still know a file by it.
    /// Nor do two osos have the same one: it is read and written under the folder's lock.
    pub(super) fn flag(&self) -> String {
        format!("-DOSO_PREVIEWS_{}", self.number)
    }

    /// Says on the disk that a build begins, just before it does: should oso end before
    /// [`Self::same`], the next one has another number.
    ///
    /// # Errors
    ///
    /// Why it could not be written, for a person: then nothing may be built.
    pub(super) fn begins(&self) -> Result<(), String> {
        self.note(self.number.checked_add(1).unwrap_or_else(unused))
            .map_err(|e| failed(&e))
    }

    /// Says that the build ended by itself, and the files are the same as it had them: the next one keeps
    /// the number, and compiles what changed alone.
    pub(super) fn same(&self) {
        if let Err(e) = self.note(self.number) {
            log::warn!("the next build of the previews compiles all: {e}");
        }
    }

    fn note(&self, number: u64) -> io::Result<()> {
        replace_file(&self.taken.dir, NOTE, PART, &format!("{number}\n"))
    }

    /// The folder all else of this build is in.
    pub(super) fn path(&self) -> &Path {
        self.taken.dir.path()
    }

    /// Where Xcode builds.
    pub(super) fn data(&self) -> PathBuf {
        self.path().join("data")
    }

    /// Where the built apps are there.
    pub(super) fn products(&self) -> PathBuf {
        self.data().join("Build/Products").join(match self.on {
            On::Mac => "Debug",
            On::IPhone => "Debug-iphonesimulator",
        })
    }
}

fn failed(e: &io::Error) -> String {
    format!("oso's folder for the build could not be made: {e}")
}

/// The number in the note in `folder`, if that is whole.
fn noted(folder: &Path) -> Option<u64> {
    let (file, _) = open_regular_here(&folder.join(NOTE)).ok()??;
    let mut text = String::new();
    file.take(MAX_NOTE).read_to_string(&mut text).ok()?;
    text.strip_suffix('\n')?.parse().ok()
}

/// One that no build in a folder had, should its note be lost: the nanoseconds of now, far above what
/// counting from an earlier one gives.
fn unused() -> u64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |since| u64::try_from(since.as_nanos()).unwrap_or(0))
}

#[cfg(test)]
mod tests;
