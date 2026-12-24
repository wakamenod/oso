//! Opening a file so that something is read of it for the agent channel with no buffer (ADR
//! 0350): judged once it is open, on the file opened, as a load for a buffer is.
//!
//! Must not depend on: `app` or the UI thread; this touches the file system and runs on the
//! thread that answers the agent.

use std::fs::{File, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};

use oso_core::buffer::Buffer;

use super::{LoadError, Resolved, for_the_agent, open, resolve, stamp_of, verdict_of_opened};

/// Why nothing of a file is given to an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotForTheAgent {
    /// It may hold secrets by its name or by a place its links lead through, or nobody can tell.
    Secret,
    /// It has more than one name, so its other names, which could say more, are not seen.
    SeveralNames,
    /// It is larger than asked for.
    TooLarge,
    /// It is not there, is no regular file, or cannot be read.
    Unreadable,
}

/// A file opened for an agent, judged to hold no secrets, with nothing read of it yet.
#[derive(Debug)]
pub struct OpenedForTheAgent {
    file: File,
    metadata: Metadata,
    /// Every place the path led through, the file's own last.
    names: Vec<PathBuf>,
}

/// Opens the file at `path` and judges it: by its name, by every place its links lead through
/// and by the path the system gives for the file opened, so that none swapped in meanwhile
/// gets past.
///
/// # Errors
///
/// Why nothing of it may be given.
pub fn open_for_the_agent(path: &Path) -> Result<OpenedForTheAgent, NotForTheAgent> {
    if Buffer::name_may_hold_secrets(path) {
        return Err(NotForTheAgent::Secret);
    }
    let (file, metadata) = open(path).map_err(|_| NotForTheAgent::Unreadable)?;
    let names = match verdict_of_opened(resolve(path), Some((&file, &metadata))) {
        Resolved::Paths(names) if !names.iter().any(|name| Buffer::name_may_hold_secrets(name)) => {
            names
        }
        Resolved::Paths(_) | Resolved::Unknown(_) => return Err(NotForTheAgent::Secret),
    };
    for_the_agent(&metadata).map_err(|e| match e {
        LoadError::SeveralNames => NotForTheAgent::SeveralNames,
        _ => NotForTheAgent::TooLarge,
    })?;
    Ok(OpenedForTheAgent {
        file,
        metadata,
        names,
    })
}

impl OpenedForTheAgent {
    /// Every place the path led through, the file's own last.
    pub fn names(&self) -> &[PathBuf] {
        &self.names
    }

    /// Its device and inode, where the system gives them.
    pub fn identity(&self) -> Option<(u64, u64)> {
        stamp_of(&self.metadata).ok()?.identity
    }

    /// Its bytes, if they are at most `limit`, also when it grows while it is read.
    ///
    /// # Errors
    ///
    /// [`NotForTheAgent::TooLarge`], and [`NotForTheAgent::Unreadable`] when a read fails.
    pub fn read(self, limit: u64) -> Result<Vec<u8>, NotForTheAgent> {
        if self.metadata.len() > limit {
            return Err(NotForTheAgent::TooLarge);
        }
        let mut bytes = Vec::new();
        (self.file.take(limit + 1).read_to_end(&mut bytes))
            .map_err(|_| NotForTheAgent::Unreadable)?;
        if bytes.len() as u64 > limit {
            return Err(NotForTheAgent::TooLarge);
        }
        Ok(bytes)
    }
}

// Links and second names are Unix's here.
#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use super::{NotForTheAgent, open_for_the_agent};

    /// A fresh directory for one test, with no links in its path.
    fn scratch_dir(name: &str) -> PathBuf {
        let name = format!("oso-agent-read-test-{}-{name}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn a_file_is_read_whole_up_to_the_limit_and_its_own_place_is_last() {
        let dir = scratch_dir("whole");
        let file = dir.join("a.rs");
        fs::write(&file, b"fn a() {}\n").unwrap();
        symlink(&file, dir.join("b.rs")).unwrap();
        let opened = open_for_the_agent(&dir.join("b.rs")).unwrap();
        assert_eq!(opened.names().last(), Some(&file));
        assert!(opened.identity().is_some());
        assert_eq!(opened.read(10).unwrap(), b"fn a() {}\n");
        let opened = open_for_the_agent(&file).unwrap();
        assert_eq!(opened.read(9), Err(NotForTheAgent::TooLarge));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_grown_after_it_was_opened_is_too_large() {
        let dir = scratch_dir("grown");
        let file = dir.join("a.rs");
        fs::write(&file, b"1").unwrap();
        let opened = open_for_the_agent(&file).unwrap();
        fs::write(&file, b"12345").unwrap();
        assert_eq!(opened.read(4), Err(NotForTheAgent::TooLarge));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_may_hold_secrets_has_two_names_or_is_no_file_is_refused() {
        let dir = scratch_dir("refused");
        let refused = |name: &str| open_for_the_agent(&dir.join(name)).unwrap_err();
        fs::write(dir.join(".env"), b"KEY=1\n").unwrap();
        // By its own name, and by where a link with an ordinary name leads.
        assert_eq!(refused(".env"), NotForTheAgent::Secret);
        symlink(dir.join(".env"), dir.join("conf.ts")).unwrap();
        assert_eq!(refused("conf.ts"), NotForTheAgent::Secret);
        fs::write(dir.join("a.rs"), b"").unwrap();
        fs::hard_link(dir.join("a.rs"), dir.join("b.rs")).unwrap();
        assert_eq!(refused("a.rs"), NotForTheAgent::SeveralNames);
        fs::create_dir(dir.join("d.rs")).unwrap();
        assert_eq!(refused("d.rs"), NotForTheAgent::Unreadable);
        assert_eq!(refused("none.rs"), NotForTheAgent::Unreadable);
        fs::remove_dir_all(dir).unwrap();
    }
}
