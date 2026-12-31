//! The tests of keeping bundles aside: with a stand-in for the process table, and with a real
//! process, a copy of this test binary started from inside a bundle.
//!
//! Must not depend on: the network, the keychain or the person's `oso.app`.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::time::Duration;

use oso_platform::process::{self, Child, Executable, Sink, Source, Spawn};

use super::{Done, Swept, label, remove_or_keep, sweep};
use crate::fetching::{Ended, run};
use crate::update::tests::Scratch;

/// A stand-in bundle at `path`, with a file inside.
fn bundle(path: &Path) {
    let contents = path.join("Contents/MacOS");
    fs::create_dir_all(&contents).unwrap();
    fs::write(contents.join("oso"), "stand-in").unwrap();
}

/// Set in the process [`running_in`] starts.
const ROLE: &str = "OSO_ASIDE_TEST_ROLE";
/// What it says once it runs.
const SLEEPING: &str = "aside: sleeping";

/// A copy of this test binary in `bundle`'s `Contents/MacOS`, started, so that a process runs
/// from it until it is killed; once it says it runs, as a process whose directory is renamed
/// while it is still starting may be ended by the system. Not a copy of a system program:
/// macOS ends one of those as it starts outside the system's folders.
pub(in crate::update) fn running_in(bundle: &Path) -> Child {
    let dir = bundle.join("Contents/MacOS");
    fs::create_dir_all(&dir).unwrap();
    let copy = dir.join("sleeping");
    fs::copy(std::env::current_exe().unwrap(), &copy).unwrap();
    let mut child = process::spawn(&Spawn {
        executable: &Executable::absolute(&copy).unwrap(),
        args: &[
            "update::aside::tests::sleeping_role".into(),
            "--exact".into(),
            "--ignored".into(),
            "--test-threads=1".into(),
            "--nocapture".into(),
        ],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[(ROLE, OsStr::new("sleeper"))],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    // After what the test harness writes on the same line.
    let said = stdout
        .lines()
        .map_while(Result::ok)
        .any(|line| line.ends_with(SLEEPING));
    assert!(said, "the copy did not start");
    child
}

/// What the process [`running_in`] starts runs. Nothing without [`ROLE`].
#[test]
#[ignore = "run only by the tests that call running_in"]
fn sleeping_role() {
    if std::env::var(ROLE).as_deref() == Ok("sleeper") {
        let mut out = std::io::stdout();
        writeln!(out, "{SLEEPING}").unwrap();
        out.flush().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

/// Ends `child`, started by [`running_in`].
pub(in crate::update) fn end(mut child: Child) {
    child.kill().unwrap();
    child.wait().unwrap();
}

/// The entries of `browser/kept/`, by name.
fn kept(browser: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(browser.join("kept"))
        .map(|list| {
            list.flatten()
                .map(|i| i.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn never(_: &Path) -> io::Result<bool> {
    Ok(false)
}

fn always(_: &Path) -> io::Result<bool> {
    Ok(true)
}

#[test]
fn a_bundle_no_process_runs_from_is_removed() {
    let scratch = Scratch::new("aside-removed");
    let app = scratch.0.join("oso.app.new");
    bundle(&app);
    assert_eq!(
        remove_or_keep(&scratch.0, &app, "dist-8", &never).unwrap(),
        Done::Removed
    );
    assert!(!app.exists());
    assert!(kept(&scratch.0).is_empty());
}

/// A removal that does not get to its end, here for a file macOS lets no one remove, leaves
/// nothing in the bundle's place, and a sweep removes the rest once it can.
#[test]
fn a_removal_cut_short_leaves_the_slot_free_and_a_sweep_ends_it() {
    let scratch = Scratch::new("aside-short");
    let app = scratch.0.join("oso.app.new");
    bundle(&app);
    fs::write(app.join("Contents/stays"), "").unwrap();
    let flag = |flag: &str, file: &Path| {
        let args = [flag.into(), file.into()];
        let limit = Duration::from_secs(60);
        let ended = run(
            "/usr/bin/chflags",
            &args,
            &scratch.0,
            &scratch.0,
            1 << 30,
            limit,
        );
        assert_eq!(ended.unwrap(), Ended::Exited(0));
    };
    flag("uchg", &app.join("Contents/stays"));
    assert_eq!(
        remove_or_keep(&scratch.0, &app, "dist-8", &never).unwrap(),
        Done::Removed
    );
    assert!(!app.exists());
    let names = kept(&scratch.0);
    assert_eq!(names.len(), 1, "{names:?}");
    let rest = scratch.0.join("kept").join(&names[0]).join("oso.app");
    flag("nouchg", &rest.join("Contents/stays"));
    assert_eq!(sweep(&scratch.0, &never).removed, names);
    assert!(kept(&scratch.0).is_empty());
}

/// Where it cannot go aside first, as on another volume, it is removed in its place.
#[test]
fn a_bundle_that_cannot_go_aside_is_removed_in_its_place() {
    let scratch = Scratch::new("aside-direct");
    let app = scratch.0.join("oso.app.new");
    bundle(&app);
    fs::write(scratch.0.join("kept"), "").unwrap();
    assert_eq!(
        remove_or_keep(&scratch.0, &app, "dist-8", &never).unwrap(),
        Done::Removed
    );
    assert!(!app.exists());
}

#[test]
fn a_bundle_in_use_is_moved_aside_whole_and_private() {
    let scratch = Scratch::new("aside-kept");
    let app = scratch.0.join("oso.app.new");
    bundle(&app);
    let Done::Kept(at) = remove_or_keep(&scratch.0, &app, "dist-8", &always).unwrap() else {
        panic!("not kept");
    };
    assert!(!app.exists(), "the slot is free for the next install");
    assert_eq!(
        fs::read_to_string(at.join("Contents/MacOS/oso")).unwrap(),
        "stand-in"
    );
    let names = kept(&scratch.0);
    assert_eq!(names.len(), 1);
    assert_eq!(label(&names[0]), "dist-8");
    assert_eq!(at, scratch.0.join("kept").join(&names[0]).join("oso.app"));
    for dir in [
        scratch.0.join("kept"),
        scratch.0.join("kept").join(&names[0]),
    ] {
        let mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "{}", dir.display());
    }
}

#[test]
fn a_bundle_whose_use_cannot_be_read_is_kept() {
    let scratch = Scratch::new("aside-unread");
    let app = scratch.0.join("oso.app.new");
    bundle(&app);
    let unread = |_: &Path| Err(io::Error::other("no table"));
    let done = remove_or_keep(&scratch.0, &app, "dist-8", &unread).unwrap();
    assert!(matches!(done, Done::Kept(_)), "{done:?}");
}

#[test]
fn a_move_that_fails_leaves_the_bundle_where_it_was() {
    let scratch = Scratch::new("aside-fails");
    let app = scratch.0.join("oso.app.new");
    bundle(&app);
    // `kept` is a file: nothing can be made in it.
    fs::write(scratch.0.join("kept"), "").unwrap();
    assert!(remove_or_keep(&scratch.0, &app, "dist-8", &always).is_err());
    assert!(app.join("Contents/MacOS/oso").is_file());
}

#[test]
fn several_bundles_kept_in_a_row_each_have_their_own_entry() {
    let scratch = Scratch::new("aside-row");
    for label in ["dist-7", "dist-8", "dist-8"] {
        let app = scratch.0.join("oso.app.new");
        bundle(&app);
        remove_or_keep(&scratch.0, &app, label, &always).unwrap();
    }
    let labels: Vec<String> = kept(&scratch.0)
        .iter()
        .map(|n| label(n).to_owned())
        .collect();
    assert_eq!(labels, ["dist-7", "dist-8", "dist-8"]);
}

#[test]
fn a_sweep_removes_what_no_process_runs_from_and_keeps_the_rest() {
    let scratch = Scratch::new("aside-sweep");
    let mut paths: Vec<PathBuf> = Vec::new();
    for label in ["dist-7", "dist-8", "dist-9"] {
        let app = scratch.0.join("oso.app.new");
        bundle(&app);
        let Done::Kept(at) = remove_or_keep(&scratch.0, &app, label, &always).unwrap() else {
            panic!("not kept");
        };
        paths.push(at.parent().unwrap().to_path_buf());
    }
    // An entry a keep left half-made, with no bundle in it.
    fs::create_dir(scratch.0.join("kept/dist-6-0123")).unwrap();
    let used = paths[1].clone();
    let in_use = move |dir: &Path| Ok(dir == used);
    let Swept {
        removed,
        kept: left,
    } = sweep(&scratch.0, &in_use);
    let labels =
        |names: &[String]| -> Vec<String> { names.iter().map(|n| label(n).to_owned()).collect() };
    assert_eq!(labels(&removed), ["dist-6", "dist-7", "dist-9"]);
    assert_eq!(labels(&left), ["dist-8"]);
    assert_eq!(kept(&scratch.0), left);
    assert!(paths[1].join("oso.app/Contents/MacOS/oso").is_file());
}

#[test]
fn a_sweep_removes_a_link_and_not_what_it_points_to() {
    let scratch = Scratch::new("aside-link");
    let elsewhere = scratch.0.join("elsewhere");
    bundle(&elsewhere);
    fs::create_dir(scratch.0.join("kept")).unwrap();
    symlink(&elsewhere, scratch.0.join("kept/dist-8-0123")).unwrap();
    let swept = sweep(&scratch.0, &always);
    assert_eq!(swept.removed, ["dist-8-0123"]);
    assert!(elsewhere.join("Contents/MacOS/oso").is_file());
    assert!(kept(&scratch.0).is_empty());
}

#[test]
fn a_sweep_with_nothing_kept_does_nothing() {
    let scratch = Scratch::new("aside-none");
    assert_eq!(sweep(&scratch.0, &always), Swept::default());
}

/// With the process table itself: kept while a process runs from the bundle, also once moved,
/// and removed by the sweep after it ended.
#[test]
fn a_bundle_a_process_runs_from_is_kept_until_it_ends() {
    let scratch = Scratch::new("aside-real");
    let app = scratch.0.join("oso.app.new");
    bundle(&app);
    let child = running_in(&app);
    let in_use = |dir: &Path| process::running_from(dir);
    let done = remove_or_keep(&scratch.0, &app, "dist-8", &in_use).unwrap();
    assert!(matches!(done, Done::Kept(_)), "{done:?}");
    let swept = sweep(&scratch.0, &in_use);
    assert!(swept.removed.is_empty(), "{swept:?}");
    assert_eq!(swept.kept.len(), 1);
    end(child);
    let swept = sweep(&scratch.0, &in_use);
    assert_eq!(swept.removed.len(), 1, "{swept:?}");
    assert!(kept(&scratch.0).is_empty());
}
