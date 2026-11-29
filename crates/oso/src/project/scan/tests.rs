//! The tests of looking for projects (ADR 0197), on scratch directories: what is found and in
//! which order, what is not entered, worktrees left out, the depth, the limits, and a stopped
//! scan.
//!
//! Must not depend on: `app`, winit or the GPU.

use std::sync::Mutex;
use std::sync::atomic::AtomicU64;

use super::*;

/// A scratch directory with no links in its path, removed at the end of the test.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let name = format!("oso-scan-test-{}-{test}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn dir(&self, relative: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn file(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A request whose generation is live.
fn request() -> ProjectScanRequest {
    ProjectScanRequest {
        generation: 1,
        live: Arc::new(AtomicU64::new(1)),
    }
}

/// Runs `scan` here, and gives what it sent, batch by batch.
fn scanned(scan: &Scan) -> Vec<Scanned> {
    let sent = Mutex::new(Vec::new());
    let send = |scanned: Scanned| {
        sent.lock().unwrap().push(scanned);
        true
    };
    assert!(run(scan, None, &send));
    sent.into_inner().unwrap()
}

/// Every root found, in the order sent, from `top` with `/` between parts.
fn roots(sent: &[Scanned], top: &Path) -> Vec<String> {
    sent.iter()
        .flat_map(|scanned| &scanned.roots)
        .map(|root| {
            let rest = root.strip_prefix(top).unwrap_or(root);
            rest.to_string_lossy().replace('\\', "/")
        })
        .collect()
}

/// The layout most tests look at, under `top`.
fn layout(scratch: &Scratch) -> PathBuf {
    let top = scratch.dir("top");
    scratch.dir("top/work/app/.git");
    // Inside a project, so never entered.
    scratch.dir("top/work/app/vendor/lib/.git");
    scratch.dir("top/notes/.hg");
    scratch.dir("top/work/tool/.jj");
    // Hidden, and too deep.
    scratch.dir("top/.cache/c/.git");
    scratch.dir("top/work/deeper/x/.git");
    // A worktree of `app`, whose own `.git` is a file naming the main repository's record.
    let main = top.join("work/app/.git/worktrees/wt");
    scratch.file(
        "top/wt/.git",
        &format!("gitdir: {}\n", main.to_string_lossy()),
    );
    top
}

#[test]
fn projects_are_found_by_path_up_to_the_depth_and_not_entered() {
    let scratch = Scratch::new("found");
    let top = layout(&scratch);
    let scan = Scan {
        request: request(),
        known: Vec::new(),
        recent: Vec::new(),
        search: vec![top.clone()],
        depth: 2,
        limits: Limits::default(),
    };
    let sent = scanned(&scan);
    assert_eq!(roots(&sent, &top), ["notes", "work/app", "work/tool"]);
    let end = sent.last().unwrap().end;
    assert_eq!(end, Some(WalkEnd { cut: false }));
    // One level finds only `notes`; three finds `deeper/x` too, after the shallower ones.
    let only_children = Scan { depth: 1, ..scan };
    assert_eq!(roots(&scanned(&only_children), &top), ["notes"]);
    let deeper = Scan {
        depth: 3,
        ..only_children
    };
    assert_eq!(
        roots(&scanned(&deeper), &top),
        ["notes", "work/app", "work/tool", "work/deeper/x"]
    );
}

#[test]
fn known_roots_and_recent_files_come_first_each_once_and_worktrees_are_left_out() {
    let scratch = Scratch::new("first");
    let top = layout(&scratch);
    let recent = scratch.file("top/notes/today.md", "");
    let in_app = scratch.file("top/work/app/src/main.rs", "");
    let scan = Scan {
        request: request(),
        known: vec![
            top.join("work/tool"),
            top.join("wt"),
            top.join("gone"),
            top.join("work"),
        ],
        recent: vec![recent, in_app.clone(), in_app],
        search: vec![top.clone()],
        depth: 2,
        limits: Limits::default(),
    };
    let sent = scanned(&scan);
    // What oso knows goes in a batch of its own, before the directories are looked at.
    assert_eq!(roots(&sent[..1], &top), ["work/tool", "notes", "work/app"]);
    assert_eq!(roots(&sent, &top), ["work/tool", "notes", "work/app"]);
}

#[cfg(unix)]
#[test]
fn a_link_is_not_followed_below_the_directory_named() {
    let scratch = Scratch::new("link");
    let top = layout(&scratch);
    let elsewhere = scratch.dir("elsewhere");
    scratch.dir("elsewhere/hidden-project/.git");
    std::os::unix::fs::symlink(&elsewhere, top.join("linked")).unwrap();
    // The directory named may itself be a link.
    let named = scratch.0.join("named");
    std::os::unix::fs::symlink(&top, &named).unwrap();
    let scan = Scan {
        request: request(),
        known: Vec::new(),
        recent: Vec::new(),
        search: vec![named],
        depth: 2,
        limits: Limits::default(),
    };
    assert_eq!(
        roots(&scanned(&scan), &top),
        ["notes", "work/app", "work/tool"]
    );
}

#[test]
fn a_scan_a_newer_list_stopped_sends_nothing() {
    let scratch = Scratch::new("stopped");
    let top = layout(&scratch);
    let request = request();
    request.live.store(2, Ordering::Relaxed);
    let scan = Scan {
        request,
        known: vec![top.join("notes")],
        recent: Vec::new(),
        search: vec![top],
        depth: 2,
        limits: Limits::default(),
    };
    assert!(scanned(&scan).is_empty());
}

#[test]
fn a_directory_that_is_a_project_is_kept_and_not_entered() {
    let scratch = Scratch::new("itself");
    let top = layout(&scratch);
    let scan = Scan {
        request: request(),
        known: Vec::new(),
        recent: Vec::new(),
        search: vec![top.join("work/app")],
        depth: 2,
        limits: Limits::default(),
    };
    assert_eq!(roots(&scanned(&scan), &top), ["work/app"]);
}

#[test]
fn shallow_projects_of_every_directory_come_before_deep_ones_and_entries_are_bounded() {
    let scratch = Scratch::new("levels");
    let first = scratch.dir("first");
    let second = scratch.dir("second");
    scratch.dir("first/a/b/deep/.git");
    scratch.dir("second/near/.git");
    // Files cost entries, not directories.
    for index in 0..50 {
        scratch.file(&format!("first/a/file-{index}"), "");
    }
    let scan = Scan {
        request: request(),
        known: Vec::new(),
        recent: Vec::new(),
        search: vec![first.clone(), second.clone()],
        depth: 3,
        limits: Limits::default(),
    };
    let sent = scanned(&scan);
    let found: Vec<_> = sent.iter().flat_map(|scanned| &scanned.roots).collect();
    assert_eq!(found, [&second.join("near"), &first.join("a/b/deep")]);
    assert_eq!(sent.last().unwrap().end, Some(WalkEnd { cut: false }));
}

/// A layout of `count` projects, `p-000` and on, under `top`, each beside a plain directory.
fn many(scratch: &Scratch, count: usize) -> PathBuf {
    let top = scratch.dir("many");
    for index in 0..count {
        scratch.dir(&format!("many/p-{index:03}/.git"));
        scratch.dir(&format!("many/q-{index:03}"));
    }
    top
}

#[test]
fn each_limit_stops_the_scan_and_says_it_was_cut() {
    let scratch = Scratch::new("limits");
    let top = many(&scratch, 6);
    let scan = |limits: Limits| Scan {
        request: request(),
        known: Vec::new(),
        recent: Vec::new(),
        search: vec![top.clone()],
        depth: 2,
        limits,
    };
    let whole = scanned(&scan(Limits::default()));
    assert_eq!(roots(&whole, &top).len(), 6);
    assert_eq!(whole.last().unwrap().end, Some(WalkEnd { cut: false }));
    for limits in [
        Limits {
            found: 3,
            ..Limits::default()
        },
        // `many` itself, then two of its children.
        Limits {
            looked: 3,
            ..Limits::default()
        },
        // The twelve entries of `many` are more than ten.
        Limits {
            entries: 10,
            ..Limits::default()
        },
    ] {
        let sent = scanned(&scan(limits));
        assert!(roots(&sent, &top).len() < 6, "{limits:?}");
        let end = sent.last().map(|scanned| scanned.end);
        assert_eq!(end, Some(Some(WalkEnd { cut: true })), "{limits:?}");
    }
}

#[test]
fn neither_the_home_directory_nor_the_root_is_looked_through() {
    let scratch = Scratch::new("home");
    let top = layout(&scratch);
    let scan = Scan {
        request: request(),
        known: Vec::new(),
        recent: Vec::new(),
        search: vec![top.clone(), PathBuf::from("/")],
        depth: 2,
        limits: Limits::default(),
    };
    let sent = scanned(&scan);
    assert!(
        sent.iter()
            .all(|scanned| scanned.roots.iter().all(|root| root.starts_with(&top)))
    );
    let sent = {
        let sent = Mutex::new(Vec::new());
        let send = |scanned: Scanned| {
            sent.lock().unwrap().push(scanned);
            true
        };
        assert!(run(&scan, Some(&top), &send));
        sent.into_inner().unwrap()
    };
    assert!(
        roots(&sent, &top).is_empty(),
        "home is never looked through"
    );
}

#[cfg(unix)]
#[test]
fn a_link_to_a_project_is_not_listed() {
    let scratch = Scratch::new("link-project");
    let top = scratch.dir("top");
    scratch.dir("elsewhere/.git");
    std::os::unix::fs::symlink(scratch.0.join("elsewhere"), top.join("linked")).unwrap();
    let scan = Scan {
        request: request(),
        known: Vec::new(),
        recent: Vec::new(),
        search: vec![top.clone()],
        depth: 2,
        limits: Limits::default(),
    };
    assert!(roots(&scanned(&scan), &top).is_empty());
}
