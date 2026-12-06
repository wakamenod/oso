//! The temporary repositories the review's and the status's tests run git in, and what their
//! stand-ins for other programs share.
//!
//! Must not depend on: `app`, `dispatch` or winit; git runs only through the process module.

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};

use super::Template;

/// A fresh directory for one test, with no links in its path.
pub(crate) fn scratch_dir(name: &str) -> PathBuf {
    let name = format!("oso-review-test-{}-{name}", std::process::id());
    let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir(&path).unwrap();
    path
}

/// A temporary repository, with a state directory beside it.
pub(crate) struct Repo {
    pub(crate) dir: PathBuf,
    pub(crate) root: PathBuf,
}

/// A repository as `git init -b main` leaves it.
// `cfg(test)` again, as this file is a test module only through `tests.rs`: the architecture
// test sees each file alone, and lets a `static` be only in a test item (ADR 0038).
#[cfg(test)]
static INIT: Template = Template::new("init", |name| {
    let dir = scratch_dir(name);
    let root = dir.join("repo");
    fs::create_dir(&root).unwrap();
    let repo = Repo { dir, root };
    repo.git(&["init", "-q", "-b", "main"]);
    repo
});

/// A repository on `main` whose one commit, `first`, adds `a.txt` of `one`.
#[cfg(test)]
static ONE_COMMIT: Template = Template::new("one-commit", |name| {
    let repo = Repo::new(name);
    repo.write("a.txt", b"one\n");
    repo.commit("first");
    repo
});

impl Repo {
    /// A repository on `main` with nothing committed, a copy of [`INIT`].
    pub(crate) fn new(name: &str) -> Repo {
        INIT.copy(name)
    }

    /// A repository on `main` whose one commit, `first`, adds `a.txt` of `one`: a copy of
    /// [`ONE_COMMIT`].
    pub(crate) fn one_commit(name: &str) -> Repo {
        ONE_COMMIT.copy(name)
    }

    /// Adds `text`, lines of git's configuration file, to the repository's own, as `git
    /// config` would write them, without starting git.
    pub(crate) fn configure(&self, text: &str) {
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(self.root.join(".git/config"))
            .unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    /// Runs git in the repository for the test's own setup, with a fixed identity and no
    /// configuration of the person's.
    pub(crate) fn git(&self, args: &[&str]) -> Vec<u8> {
        let (ok, out) = self.git_ran(args);
        assert!(ok, "git {args:?}");
        out
    }

    /// [`Repo::git`] that says whether git went well, for a run that may fail, as a merge that
    /// stops on a conflict.
    pub(crate) fn git_ran(&self, args: &[&str]) -> (bool, Vec<u8>) {
        self.git_with(args, None)
    }

    /// Commits each of `commits`, a file's path, its text and the message, on the branch
    /// checked out, with one `git fast-import` rather than an add and a commit each; then the
    /// index and the work tree are the last one's, as after `git commit -am`. For a clean tree.
    pub(crate) fn import(&self, commits: &[(&str, &[u8], &str)]) {
        let branch = self.git(&["symbolic-ref", "HEAD"]);
        let branch = String::from_utf8(branch).unwrap();
        let branch = branch.trim();
        let mut stream = Vec::new();
        for (n, (path, text, message)) in commits.iter().enumerate() {
            stream
                .extend_from_slice(format!("commit {branch}\ncommitter t <t@t> now\n").as_bytes());
            stream.extend_from_slice(format!("data {}\n{message}\n", message.len() + 1).as_bytes());
            if n == 0 {
                stream.extend_from_slice(format!("from {branch}^0\n").as_bytes());
            }
            stream.extend_from_slice(
                format!("M 100644 inline {path}\ndata {}\n", text.len()).as_bytes(),
            );
            stream.extend_from_slice(text);
            stream.push(b'\n');
        }
        let (ok, _) = self.git_with(
            &["fast-import", "--quiet", "--date-format=now"],
            Some(&stream),
        );
        assert!(ok, "git fast-import");
        self.git(&["reset", "-q", "--hard"]);
    }

    /// Runs git as [`Repo::git_ran`] does, with `input` written to it.
    fn git_with(&self, args: &[&str], input: Option<&[u8]>) -> (bool, Vec<u8>) {
        use std::io::{Read, Write};
        let git = Executable::from_path("git", None).expect("git is on PATH");
        let mut all: Vec<OsString> = [
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            // No housekeeping left running after git returns, which could take files away
            // while a template is read: a merge or a push starts it in the background.
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
        ]
        .map(OsString::from)
        .to_vec();
        all.extend(args.iter().map(OsString::from));
        let home = self.dir.as_os_str();
        let mut child = spawn(&Spawn {
            executable: &git,
            args: &all,
            cwd: Some(&self.root),
            project: None,
            inherit: &[],
            stdin: if input.is_some() {
                Source::Piped
            } else {
                Source::Closed
            },
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[("HOME", home), ("GIT_CONFIG_NOSYSTEM", "1".as_ref())],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        if let Some(input) = input {
            let mut stdin = child.stdin.take().unwrap();
            stdin.write_all(input).unwrap();
        }
        let mut out = Vec::new();
        child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
        (child.wait().unwrap().success(), out)
    }

    pub(crate) fn write(&self, path: &str, text: &[u8]) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub(crate) fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
