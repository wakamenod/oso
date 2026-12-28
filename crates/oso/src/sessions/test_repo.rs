//! The sessions' tests' repositories: one with a commit on `main`, and a bare one holding that
//! `main`, made once in a test process with git and written out again for each test, so a test
//! does not start several gits only to have them. Each test gets a copy of its own, `.git`
//! with its hooks and configuration as `git init` left them, and shares nothing it can write.
//!
//! Must not depend on: `app`, the network or the person's own configuration; git runs only
//! through the process module, with a fixed identity.

use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};

/// git for a test's own setup in `cwd`, with `home` as `HOME`, a fixed identity and no
/// configuration of the person's: what it printed.
pub(super) fn git(home: &Path, cwd: &Path, args: &[&str]) -> Vec<u8> {
    let git = Executable::from_path("git", None).expect("git is on PATH");
    let mut all: Vec<OsString> = [
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "-c",
        "commit.gpgsign=false",
        // No maintenance left running after git returns: a commit starts it in the background, and
        // its lock comes and goes in `.git` while a test looks there.
        "-c",
        "gc.auto=0",
        "-c",
        "maintenance.auto=false",
    ]
    .map(OsString::from)
    .to_vec();
    all.extend(args.iter().map(OsString::from));
    let mut child = spawn(&Spawn {
        executable: &git,
        args: &all,
        cwd: Some(cwd),
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[
            ("HOME", home.as_os_str()),
            ("GIT_CONFIG_NOSYSTEM", "1".as_ref()),
        ],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    let mut out = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    assert!(child.wait().unwrap().success(), "git {args:?}");
    out
}

/// Writes at `to`, which must not be there, a repository with one commit on `main`: `a.txt`
/// and a `.gitignore` of `.env` and `target/`.
pub(super) fn repository(to: &Path) {
    write_tree(to, &made().repository);
}

/// Writes at `to`, which must not be there, a bare repository holding [`repository`]'s `main`,
/// and gives that commit's id.
pub(super) fn origin(to: &Path) -> &'static str {
    let made = made();
    write_tree(to, &made.origin);
    &made.main
}

/// What is in each repository: a path under it, and a directory or a file's mode and bytes.
type Tree = Vec<(PathBuf, Option<(u32, Vec<u8>)>)>;

struct Made {
    repository: Tree,
    origin: Tree,
    main: String,
}

/// The repositories, made once in a process and read only once made.
// `cfg(test)` again, as this file is a test module only through `sessions.rs`: the architecture
// test sees each file alone, and lets a `static` be only in a test item (ADR 0038).
#[cfg(test)]
fn made() -> &'static Made {
    #[expect(
        clippy::disallowed_types,
        reason = "one template repository for the whole test binary, read only once made: making one per test started several gits each (ADR 0038)"
    )]
    static MADE: std::sync::OnceLock<Made> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-sessions-test-repo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let root = dir.join("repo");
        fs::create_dir(&root).unwrap();
        let bare = dir.join("origin.git");
        let in_root = |args: &[&str]| git(&dir, &root, args);
        in_root(&["init", "-q", "-b", "main"]);
        fs::write(root.join("a.txt"), "a\n").unwrap();
        fs::write(root.join(".gitignore"), ".env\ntarget/\n").unwrap();
        in_root(&["add", "."]);
        in_root(&["commit", "-q", "-m", "first"]);
        git(
            &dir,
            &dir,
            &["init", "-q", "--bare", bare.to_str().unwrap()],
        );
        // The git that takes the push starts it too, and gets none of this git's configuration.
        let takes = "--receive-pack=git -c receive.autogc=false receive-pack";
        in_root(&["push", "-q", takes, bare.to_str().unwrap(), "main"]);
        let main = String::from_utf8(in_root(&["rev-parse", "main"])).unwrap();
        let made = Made {
            repository: read_tree(&root),
            origin: read_tree(&bare),
            main: main.trim_end().to_owned(),
        };
        fs::remove_dir_all(&dir).unwrap();
        made
    })
}

/// The directories and files under `dir`, which holds nothing else.
fn read_tree(dir: &Path) -> Tree {
    let mut tree = Vec::new();
    read_into(dir, Path::new(""), &mut tree);
    tree
}

fn read_into(dir: &Path, at: &Path, tree: &mut Tree) {
    for item in fs::read_dir(dir).unwrap() {
        let item = item.unwrap();
        let kind = item.file_type().unwrap();
        let path = at.join(item.file_name());
        if kind.is_dir() {
            tree.push((path.clone(), None));
            read_into(&item.path(), &path, tree);
        } else {
            assert!(kind.is_file(), "{}", item.path().display());
            let mode = item.metadata().unwrap().permissions().mode();
            tree.push((path, Some((mode, fs::read(item.path()).unwrap()))));
        }
    }
}

/// Writes `tree` at `to`; each directory comes before what is in it.
fn write_tree(to: &Path, tree: &Tree) {
    fs::create_dir(to).unwrap();
    for (path, file) in tree {
        let at = to.join(path);
        match file {
            None => fs::create_dir(&at).unwrap(),
            Some((mode, bytes)) => {
                fs::write(&at, bytes).unwrap();
                fs::set_permissions(&at, fs::Permissions::from_mode(*mode)).unwrap();
            }
        }
    }
}
