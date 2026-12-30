//! The script that oso hands to Gradle (ADR 0361, step 7d), as one file in oso's state directory.
//!
//! Must not depend on: a project, or how Gradle is started. It writes the disk, so it is called on a run's
//! thread.
//!
//! - Gradle runs the script as code, with the person's rights, so the file is looked at before each run: it
//!   holds oso's own fixed text and nothing else, is a regular file of this user's with one name, and no one
//!   else can change it or the way to it. One that is not so is replaced, whole or not at all.
//! - It stays there. An oso with another text puts its own in its place.

use std::path::{Path, PathBuf};

use oso_platform::privacy::PrivateDir;

use crate::own_file::{is_right, replace};

const TEXT: &str = include_str!("oso.gradle");
const NAME: &str = "oso.gradle";

/// Its directory. A test's is one that no test may write in: it must not touch the person's.
fn directory() -> Option<PathBuf> {
    let state = if cfg!(test) {
        Some(PathBuf::from("/oso-state"))
    } else {
        oso_platform::privacy::state_dir()
    };
    Some(state?.join("runs"))
}

/// Where it is, or will be.
pub(super) fn path() -> Option<PathBuf> {
    Some(directory()?.join(NAME))
}

/// Has the file there as it should be, or says why it is not.
pub(in crate::app) fn put() -> Result<(), String> {
    let directory = directory().ok_or("oso has no state directory")?;
    put_in(&directory).map_err(|error| format!("oso's script for Gradle was not written: {error}"))
}

fn put_in(directory: &Path) -> std::io::Result<()> {
    use std::io::Write as _;
    let directory = PrivateDir::open(directory)?;
    // One that is not there, or cannot be read, is written anew, or that says why not.
    if is_right(&directory.path().join(NAME), TEXT.as_bytes()).unwrap_or(false) {
        return Ok(());
    }
    replace(directory.path(), NAME, |file| {
        file.write_all(TEXT.as_bytes())
    })
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    use super::*;

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_file_is_put_there_and_put_right_again() {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let scratch = Scratch(base.join(format!("oso-gradle-script-{}", std::process::id())));
        let _ = fs::remove_dir_all(&scratch.0);
        let (directory, other) = (scratch.0.join("runs"), scratch.0.join("other"));
        let file = directory.join(NAME);
        let is_as_it_should_be = || {
            let metadata = fs::symlink_metadata(&file).unwrap();
            assert!(metadata.is_file());
            assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
            assert_eq!(fs::read_to_string(&file).unwrap(), TEXT);
            // Nothing of a write is left.
            assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        };
        put_in(&directory).unwrap();
        is_as_it_should_be();
        fs::write(&file, "println 'no'").unwrap();
        put_in(&directory).unwrap();
        is_as_it_should_be();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).unwrap();
        put_in(&directory).unwrap();
        is_as_it_should_be();
        // A link is replaced, and what it leads to stays as it was.
        fs::write(&other, TEXT).unwrap();
        fs::remove_file(&file).unwrap();
        symlink(&other, &file).unwrap();
        put_in(&directory).unwrap();
        is_as_it_should_be();
        assert_eq!(fs::read_to_string(&other).unwrap(), TEXT);
        // One that has a second name could be changed by it.
        fs::remove_file(&other).unwrap();
        fs::hard_link(&file, &other).unwrap();
        put_in(&directory).unwrap();
        is_as_it_should_be();
        fs::write(&other, "println 'no'").unwrap();
        is_as_it_should_be();
        // Nothing is written where others can change what is there.
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(put_in(&directory).is_err());
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    }
}
