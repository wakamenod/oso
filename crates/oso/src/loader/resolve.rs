//! Where a path really leads, for telling whether a file may hold secrets
//! (ADR 0044). It walks the path as `fs::canonicalize` does, but keeps each
//! symbolic link's target, so a chain through a secret path is caught wherever
//! it ends. Also the place a save of the path writes, which the load records and
//! the save compares (ADR 0059).
//!
//! Must not depend on: `app` or the UI thread; this touches the file system
//! and runs on the loading thread.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use oso_core::buffer::Buffer;

/// The most symbolic links one path may pass through, as in Linux.
const MAX_LINKS: usize = 40;

/// Where a path really leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// Each link's target on the way, then the canonical path.
    Paths(Vec<PathBuf>),
    /// Nobody can tell: a link to nothing, a missing directory, an error. This holds what
    /// the walk passed before it failed, as those names count for an emergency copy too
    /// (ADR 0051).
    Unknown(Vec<PathBuf>),
}

impl Resolved {
    /// Tells `buffer` what this says of whether it may hold secrets.
    pub fn judge(&self, buffer: &mut Buffer) {
        match self {
            Self::Paths(paths) => buffer.judge_secret(Some(paths)),
            Self::Unknown(seen) => buffer.judge_unresolved(seen),
        }
    }

    /// Every name the walk found, whether or not it could tell where the path leads: each
    /// link's target, the canonical path, and the opened file's own path.
    pub fn names(&self) -> &[PathBuf] {
        match self {
            Self::Paths(names) | Self::Unknown(names) => names,
        }
    }

    /// The paths, or `None` if nobody could tell.
    #[cfg(test)]
    pub fn paths(&self) -> Option<&[PathBuf]> {
        match self {
            Self::Paths(paths) => Some(paths),
            Self::Unknown(_) => None,
        }
    }

    /// What the walk passed before it failed, if it did.
    #[cfg(all(test, unix))]
    fn seen(&self) -> &[PathBuf] {
        match self {
            Self::Paths(_) => &[],
            Self::Unknown(seen) => seen,
        }
    }
}

/// Where `path` really leads. A file that does not exist yet counts as being
/// where its directory really is; a link to nothing does not, since it may
/// point anywhere.
pub fn resolve(path: &Path) -> Resolved {
    let mut walk = Walk::default();
    let walked = std::path::absolute(path)
        .ok()
        .and_then(|path| walk.follow(&path, true));
    walk.visited.push(walk.current);
    if walked.is_none() {
        return Resolved::Unknown(walk.visited);
    }
    // The system's own answer too: on Windows it also expands short names
    // such as `SSH~1`, which a walk along links never sees.
    match fs::canonicalize(path) {
        Ok(canonical) if walk.visited.last() != Some(&canonical) => walk.visited.push(canonical),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Resolved::Unknown(walk.visited),
    }
    Resolved::Paths(walk.visited)
}

/// Where `path` leads through symbolic links, one at a time. Unlike
/// `fs::canonicalize`, this also goes through a link to a file that does not exist,
/// which a save creates.
///
/// # Errors
///
/// On a loop of links, or if a link cannot be read.
pub fn follow_links(path: &Path) -> io::Result<PathBuf> {
    let mut current = path.to_path_buf();
    for _ in 0..=MAX_LINKS {
        match fs::symlink_metadata(&current) {
            // Relative to the link's directory, whatever that directory leads through.
            Ok(metadata) if metadata.is_symlink() => {
                let target = fs::read_link(&current)?;
                current = parent(&current).join(target);
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => return Ok(current),
        }
    }
    Err(io::Error::other("too many levels of symbolic links"))
}

/// The real place `path` leads, whether or not anything is there: its links followed,
/// and the part of its directory that exists canonical. Two paths have the same answer
/// only if a file made through either lands in one place.
///
/// # Errors
///
/// If it cannot be told: as for [`follow_links`], or a directory that cannot be read.
pub fn location(path: &Path) -> io::Result<PathBuf> {
    let target = follow_links(path)?;
    let name = target
        .file_name()
        .ok_or_else(|| io::Error::other("the path names no file"))?;
    let directory = parent(&target);
    match fs::canonicalize(directory) {
        Ok(real) => Ok(real.join(name)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(location(directory)?.join(name)),
        Err(e) => Err(e),
    }
}

/// The spelling the file at `location` has on disk, if it is there, as a file system that
/// ignores case or normalizes names opens it under others (ADR 0064). This is for an emergency
/// copy to find its file by. A save does not compare it: it would differ once the file has gone.
pub fn own_spelling(location: &Path) -> Option<PathBuf> {
    fs::canonicalize(location).ok()
}

/// The directory holding `path`.
pub fn parent(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// A walk along a path, one name at a time, following links. It is the same
/// walk `fs::canonicalize` does, but it keeps the paths it passes through.
#[derive(Default)]
struct Walk {
    /// Where the walk has got to, with no links in it.
    current: PathBuf,
    /// Each link's target, as far as it can be told from where the link is.
    visited: Vec<PathBuf>,
    links: usize,
}

impl Walk {
    /// Walks `path` from `current`. `None` if it leads nowhere. The last name
    /// may be missing only if `may_be_new`, which a link's target never is.
    fn follow(&mut self, path: &Path, may_be_new: bool) -> Option<()> {
        let mut components = path.components().peekable();
        while let Some(component) = components.next() {
            match component {
                // Pushing a root replaces the path.
                Component::Prefix(_) | Component::RootDir => self.current.push(component),
                Component::CurDir => {}
                Component::ParentDir => {
                    self.current.pop();
                }
                Component::Normal(name) => {
                    let next = self.current.join(name);
                    match fs::symlink_metadata(&next) {
                        Ok(metadata) if metadata.is_symlink() => {
                            self.links += 1;
                            if self.links > MAX_LINKS {
                                return None;
                            }
                            let target = fs::read_link(&next).ok()?;
                            self.visited.push(self.current.join(&target));
                            self.follow(&target, false)?;
                        }
                        Ok(_) => self.current = next,
                        Err(e)
                            if e.kind() == io::ErrorKind::NotFound
                                && may_be_new
                                && components.peek().is_none() =>
                        {
                            self.current = next;
                        }
                        Err(_) => return None,
                    }
                }
            }
        }
        Some(())
    }
}

/// Whether the file at `path` may hold secrets, as the loader would judge a buffer of it: by
/// its name, and every place its links lead through. One nobody can resolve is taken to.
pub fn file_may_hold_secrets(path: &Path) -> bool {
    Buffer::name_may_hold_secrets(path)
        || match resolve(path) {
            Resolved::Paths(paths) => paths.iter().any(|path| Buffer::name_may_hold_secrets(path)),
            Resolved::Unknown(_) => true,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh directory for one test, with no links in its path.
    fn scratch_dir(name: &str) -> PathBuf {
        let name = format!("oso-resolve-test-{}-{name}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn following_links_goes_as_far_as_the_limit_and_no_further() {
        use std::os::unix::fs::symlink;
        let dir = scratch_dir("follow-limit");
        let real = dir.join("real.txt");
        fs::write(&real, b"text").unwrap();
        let mut target = "real.txt".to_owned();
        for index in 1..=MAX_LINKS + 1 {
            let name = format!("link{index}");
            symlink(&target, dir.join(&name)).unwrap();
            target = name;
        }
        let longest = dir.join(format!("link{MAX_LINKS}"));
        assert_eq!(follow_links(&longest).unwrap(), real);
        assert!(follow_links(&dir.join(format!("link{}", MAX_LINKS + 1))).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Default volumes on macOS and Windows open a file under another case. Its location stays
    /// as typed, for a save to compare, and only its own spelling is the same either way.
    #[test]
    fn a_files_own_spelling_is_the_same_however_it_is_typed_and_its_location_stays_as_typed() {
        let dir = scratch_dir("case");
        fs::write(dir.join("Notes.txt"), b"x").unwrap();
        let other = dir.join("NOTES.txt");
        assert_eq!(location(&other).unwrap(), other, "as typed");
        if other.exists() {
            assert_eq!(own_spelling(&other), Some(dir.join("Notes.txt")));
        } else {
            assert_eq!(own_spelling(&other), None, "nothing there yet");
        }
        assert_eq!(
            own_spelling(&dir.join("Notes.txt")),
            Some(dir.join("Notes.txt"))
        );
        fs::remove_dir_all(dir).unwrap();
    }

    /// macOS opens a file under another normalization, as Japanese names often come to differ.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_files_own_spelling_is_the_same_under_either_normalization_on_macos() {
        let dir = scratch_dir("normalization");
        let (composed, decomposed) = ("\u{304C}.txt", "\u{304B}\u{3099}.txt");
        fs::write(dir.join(composed), b"x").unwrap();
        assert_eq!(
            own_spelling(&dir.join(decomposed)),
            Some(dir.join(composed))
        );
        fs::remove_file(dir.join(composed)).unwrap();
        fs::write(dir.join(decomposed), b"x").unwrap();
        assert_eq!(
            own_spelling(&dir.join(composed)),
            Some(dir.join(decomposed))
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_location_needs_no_file_or_directory_there_yet() {
        let dir = scratch_dir("new-location");
        let deep = dir.join("not").join("yet").join("file.txt");
        assert_eq!(location(&deep).unwrap(), deep);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resolves_a_new_file_through_its_directory() {
        let directory = scratch_dir("new");
        let new = directory.join("new-file");
        assert_eq!(resolve(&new), Resolved::Paths(vec![new.clone()]));
        assert_eq!(
            resolve(&directory.join("no-dir").join("file")).paths(),
            None,
            "fails closed"
        );
        // Windows reports this as a missing file, which a new file may be.
        #[cfg(unix)]
        {
            fs::write(&new, b"x").unwrap();
            assert_eq!(
                resolve(&new.join("file")).paths(),
                None,
                "a file is not a directory"
            );
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    mod links {
        use super::*;
        use oso_core::buffer::Buffer;
        use std::os::unix::fs::symlink;

        /// Whether a buffer visiting `path` counts as secret.
        fn is_secret(path: &Path) -> bool {
            let mut buffer = Buffer::visiting(path.to_owned());
            resolve(path).judge(&mut buffer);
            buffer.is_secret()
        }

        #[test]
        fn a_link_is_followed_to_its_target() {
            let directory = scratch_dir("link");
            let target = directory.join("target.txt");
            fs::write(&target, b"x").unwrap();
            let link = directory.join("link");
            symlink(&target, &link).unwrap();
            assert_eq!(
                resolve(&link),
                Resolved::Paths(vec![target.clone(), target.clone()])
            );
            assert!(!is_secret(&link));
            assert_eq!(
                resolve(&link).paths().unwrap().last(),
                Some(&fs::canonicalize(&link).unwrap()),
                "the walk ends where canonicalize does"
            );
            fs::remove_file(&target).unwrap();
            let resolved = resolve(&link);
            assert_eq!(resolved.paths(), None, "a link to nothing");
            assert!(
                resolved.seen().contains(&target),
                "the walk says where the link led"
            );
            assert!(is_secret(&link));
            fs::remove_dir_all(directory).unwrap();
        }

        #[test]
        fn a_link_to_a_secret_is_secret() {
            let directory = scratch_dir("to-secret");
            fs::create_dir(directory.join(".ssh")).unwrap();
            let key = directory.join(".ssh").join("deploy");
            fs::write(&key, b"x").unwrap();
            let link = directory.join("notes.txt");
            symlink(&key, &link).unwrap();
            assert!(is_secret(&link));
            fs::remove_dir_all(directory).unwrap();
        }

        #[test]
        fn a_chain_through_a_secret_path_is_secret_wherever_it_ends() {
            let directory = scratch_dir("chain");
            let target = directory.join("aws-creds");
            fs::write(&target, b"x").unwrap();
            fs::create_dir(directory.join(".aws")).unwrap();
            let middle = directory.join(".aws").join("credentials");
            symlink(&target, &middle).unwrap();
            let link = directory.join("notes.txt");
            symlink(&middle, &link).unwrap();
            assert!(is_secret(&link));
            fs::remove_dir_all(directory).unwrap();
        }

        #[test]
        fn a_link_to_a_secret_directory_is_secret() {
            let directory = scratch_dir("to-directory");
            let real = directory.join("dotfiles");
            fs::create_dir(&real).unwrap();
            fs::write(real.join("deploy"), b"x").unwrap();
            let ssh = directory.join(".ssh");
            symlink(&real, &ssh).unwrap();
            let link = directory.join("notes.txt");
            symlink(ssh.join("deploy"), &link).unwrap();
            assert!(is_secret(&link), "through the link named .ssh");
            assert!(is_secret(&ssh.join("deploy")), "opened through it");
            assert!(is_secret(&ssh.join("new-file")), "a new file there");
            assert!(!is_secret(&real.join("deploy")), "nothing tells");
            fs::remove_dir_all(directory).unwrap();
        }

        #[test]
        fn relative_targets_and_parents_are_followed_from_the_link() {
            let directory = scratch_dir("relative");
            fs::create_dir(directory.join("a")).unwrap();
            fs::create_dir(directory.join("a").join("b")).unwrap();
            let target = directory.join("a").join("target.txt");
            fs::write(&target, b"x").unwrap();
            let link = directory.join("a").join("b").join("link");
            symlink("../target.txt", &link).unwrap();
            let paths = resolve(&link);
            assert_eq!(paths.paths().unwrap().last(), Some(&target));
            fs::remove_dir_all(directory).unwrap();
        }

        #[test]
        fn a_loop_of_links_fails_closed() {
            let directory = scratch_dir("loop");
            let (a, b) = (directory.join("a"), directory.join("b"));
            symlink(&b, &a).unwrap();
            symlink(&a, &b).unwrap();
            assert_eq!(resolve(&a).paths(), None);
            fs::remove_dir_all(directory).unwrap();
        }
    }
}

#[cfg(all(test, unix))]
mod secret_link_tests {
    use std::fs;

    use super::file_may_hold_secrets;

    #[test]
    fn a_file_whose_link_leads_to_a_secret_file_may_hold_secrets() {
        use std::os::unix::fs::symlink;
        let name = format!("oso-agent-secret-file-{}", std::process::id());
        let dir = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join(".env"), b"KEY=1\n").unwrap();
        fs::write(dir.join("src/plain.ts"), b"x\n").unwrap();
        symlink(dir.join(".env"), dir.join("src/conf.ts")).unwrap();
        symlink(dir.join("gone"), dir.join("src/dangling.ts")).unwrap();
        assert!(!file_may_hold_secrets(&dir.join("src/plain.ts")));
        assert!(
            file_may_hold_secrets(&dir.join("src/conf.ts")),
            "its link leads to `.env`"
        );
        assert!(
            file_may_hold_secrets(&dir.join("src/dangling.ts")),
            "nobody can tell"
        );
        assert!(file_may_hold_secrets(&dir.join(".env")));
        fs::remove_dir_all(dir).unwrap();
    }
}
