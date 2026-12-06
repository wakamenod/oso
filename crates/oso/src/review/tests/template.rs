//! Repositories copied from one built once per test binary: a test writes its own copy of what
//! git left there, its hooks and configuration included, rather than starting git for each step
//! of its setup.
//!
//! Must not depend on: anything but the file system and [`Repo`]; the template's own directory,
//! as a remote's address names it, is written as the copy's.

#![expect(
    clippy::disallowed_types,
    reason = "each template is built once for the whole test binary and only read after: a git run per setup step took most of these tests' time (ADR 0038)"
)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::{Repo, scratch_dir};

/// A directory's folders and files as read, to be written again elsewhere.
struct Tree {
    /// The directory read, as git names it.
    from: String,
    /// Each folder under the root, before what is in it, so that empty ones are kept too.
    dirs: Vec<PathBuf>,
    /// Each file's path under the root, its bytes and its permissions, as a hook's execute bit.
    files: Vec<(PathBuf, Vec<u8>, fs::Permissions)>,
}

impl Tree {
    fn read(root: &Path) -> Tree {
        let mut tree = Tree {
            from: git_path(root),
            dirs: Vec::new(),
            files: Vec::new(),
        };
        tree.read_dir(root, Path::new(""));
        tree
    }

    fn read_dir(&mut self, root: &Path, under: &Path) {
        for entry in fs::read_dir(root.join(under)).unwrap() {
            let entry = entry.unwrap();
            let path = under.join(entry.file_name());
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                self.dirs.push(path.clone());
                self.read_dir(root, &path);
            } else {
                assert!(kind.is_file(), "a template holds only files: {path:?}");
                let read = entry
                    .metadata()
                    .and_then(|metadata| Ok((fs::read(root.join(&path))?, metadata.permissions())));
                match read {
                    Ok((bytes, permissions)) => self.files.push((path, bytes, permissions)),
                    // Removed since the folder was listed, as a lock git let go of.
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => panic!("cannot read {path:?}: {e}"),
                }
            }
        }
    }

    /// Writes the tree in `root`, an existing empty directory, with the directory it was read
    /// from named as `root` in git's own files: a remote's address, or a reflog's line.
    fn write(&self, root: &Path) {
        let to = git_path(root);
        // As given, as a configuration file escapes it, and with forward slashes.
        let mut swaps = vec![
            (self.from.clone(), to.clone()),
            (self.from.replace('\\', "\\\\"), to.replace('\\', "\\\\")),
            (self.from.replace('\\', "/"), to.replace('\\', "/")),
        ];
        swaps.dedup();
        for dir in &self.dirs {
            fs::create_dir(root.join(dir)).unwrap();
        }
        for (path, bytes, permissions) in &self.files {
            let named = in_git_dir(path) && !is_object_or_index(path);
            let bytes = if named {
                swaps
                    .iter()
                    .fold(bytes.clone(), |bytes, (from, to)| swap(&bytes, from, to))
            } else {
                bytes.clone()
            };
            let path = root.join(path);
            fs::write(&path, bytes).unwrap();
            fs::set_permissions(&path, permissions.clone()).unwrap();
        }
    }
}

/// `path` as git takes it, without Windows' verbatim prefix.
fn git_path(path: &Path) -> String {
    crate::git::for_git(path).to_str().unwrap().to_owned()
}

/// Whether `path` is in a git directory: `.git` or a bare repository's.
fn in_git_dir(path: &Path) -> bool {
    path.components().any(|part| {
        let part = part.as_os_str().to_string_lossy();
        part.ends_with(".git")
    })
}

/// Whether `path` is an object or an index, binary files that name no directory.
fn is_object_or_index(path: &Path) -> bool {
    path.components().any(|part| part.as_os_str() == "objects")
        || path.file_name().is_some_and(|name| name == "index")
}

/// `bytes` with each `from` in them as `to`.
fn swap(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
    let (from, to) = (from.as_bytes(), to.as_bytes());
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at..].starts_with(from) {
            out.extend_from_slice(to);
            at += from.len();
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    out
}

/// A repository built once, by `build`, the first time a test asks for a copy.
pub(crate) struct Template {
    /// The template's own directory's name, beside the tests' ones.
    name: &'static str,
    /// Builds the template in a fresh test directory named as it is given.
    build: fn(&str) -> Repo,
    /// The template's directory as `build` left it: the repository and anything beside it.
    tree: OnceLock<Tree>,
}

impl Template {
    pub(crate) const fn new(name: &'static str, build: fn(&str) -> Repo) -> Template {
        Template {
            name,
            build,
            tree: OnceLock::new(),
        }
    }

    /// A copy of the template, for one test, in its own directory named `name`. The
    /// repository's index is refreshed, as it holds the template's files' times and inodes.
    pub(crate) fn copy(&self, name: &str) -> Repo {
        let tree = self.tree.get_or_init(|| {
            let built = (self.build)(&format!("template-{}", self.name));
            Tree::read(&built.dir)
        });
        let dir = scratch_dir(name);
        tree.write(&dir);
        let repo = Repo {
            root: dir.join("repo"),
            dir,
        };
        if repo.root.join(".git/index").exists() {
            repo.git(&["update-index", "-q", "--refresh"]);
        }
        repo
    }
}
