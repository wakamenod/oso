//! The directory of oso's own that a project's previews are built in (ADR 0360, step 6):
//! `previews/swift/<hash>` in oso's state directory, one for each scheme of a project.
//!
//! Must not depend on: the editor, or what is built: it reads and writes the disk, so it belongs
//! on a thread.
//!
//! - It stays for the next run of oso, as a first build is slow: for 14 days, and at most 10 do.
//! - It is locked while it is used, as Xcode cannot build twice in one.
//! - The hash is a name alone. A made-up collision gives a build of another project of the same
//!   person's, whose code runs in either case only after its own question.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use oso_platform::privacy::PrivateDir;

use super::shelf::{Shelf, Taken};
use crate::app::servers::hash_of;

/// All of them. Whoever has built in one sweeps it, and so does oso at its start.
pub(super) const BUILDS: Shelf = Shelf {
    directory: "previews/swift",
    most: 10,
    kept: Some(Duration::from_secs(14 * 24 * 60 * 60)),
};
/// How long another oso's build in one is waited for.
const WAIT: Duration = Duration::from_secs(2);

const IN_USE: &str = "Another oso is drawing this project's previews.";

/// A build directory, for this oso alone until it is dropped.
#[derive(Debug)]
pub(super) struct BuildDir {
    taken: Taken,
    /// What gets the changed copies, and nothing else.
    pub(super) copies: PrivateDir,
}

impl BuildDir {
    /// The one for `scheme` of `project`, a full path, in the state directory `state`.
    ///
    /// # Errors
    ///
    /// Why there is none, for a person.
    pub(super) fn take(state: &Path, project: &Path, scheme: &str) -> Result<Self, String> {
        let failed = |e: io::Error| match e.kind() {
            io::ErrorKind::WouldBlock => IN_USE.into(),
            _ => format!("oso's folder for the build could not be made: {e}"),
        };
        let name = hash_of(&format!("{}\n{scheme}", project.to_string_lossy()));
        let taken = BUILDS.take(state, &name, WAIT).map_err(failed)?;
        Ok(Self {
            copies: PrivateDir::open(taken.dir.path().join("copies")).map_err(failed)?,
            taken,
        })
    }

    /// The folder all else of this build is in.
    pub(super) fn path(&self) -> &Path {
        self.taken.dir.path()
    }

    /// Where Xcode builds.
    pub(super) fn data(&self) -> PathBuf {
        self.path().join("data")
    }
}

#[cfg(test)]
mod tests;
