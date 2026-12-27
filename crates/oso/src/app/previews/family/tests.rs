//! Tests with shells and `sleep`s this test starts itself.
//!
//! Must not depend on: Xcode, or any process the test did not start.

use std::fs;
use std::path::Path;

use oso_platform::process::{self, Child, Executable, Sink, Source, Spawn};

use super::*;
use crate::saver::tests::Scratch;

/// How long a test waits for what must come.
const PATIENCE: Duration = Duration::from_secs(20);

/// A shell that runs `script`, which is reaped as the test goes on.
struct Build {
    child: Child,
    family: Family,
}

impl Build {
    /// `$1` is `scratch`. Each job of the shell leads a process group of its own.
    fn new(script: &str, scratch: &Path) -> Self {
        let child = process::spawn(&Spawn {
            executable: &Executable::absolute("/bin/sh").unwrap(),
            args: &[
                "-c".into(),
                format!("set -m; {script}").into(),
                "sh".into(),
                scratch.into(),
            ],
            cwd: Some(scratch),
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Null,
            own_process_group: true,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let build = carried(child.id());
        Self {
            child,
            family: Family::of(build),
        }
    }

    /// Looks until `count` others are known.
    fn knows(&mut self, count: usize) {
        until("its processes", || {
            self.family.look_now();
            self.family.others.len() == count
        });
    }

    /// Whether all of it ends as it is asked `after` its end began.
    fn ends(&mut self, begun: Instant, after: Duration) -> bool {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            let _ = self.child.try_wait();
            if self.family.ended(begun + after) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }
}

impl Drop for Build {
    /// A failed test leaves none.
    fn drop(&mut self) {
        for one in self.family.running() {
            let _ = one.signal(Signal::Kill);
        }
        let _ = self.child.wait();
    }
}

fn carried(pid: u32) -> Carried {
    Carried::new(pid, process::start_time(pid).unwrap().unwrap())
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn processes_in_groups_of_their_own_end_with_the_build() {
    let scratch = Scratch::new("family-groups");
    // The build ends by itself at `SIGINT` and leaves the others, as Xcode does.
    let mut build = Build::new(
        "trap 'exit 1' INT; sleep 61 & sh -c 'sleep 62 & wait' & while :; do wait; done",
        scratch.path(),
    );
    let mut other = Build::new("sleep 63 & wait", scratch.path());
    build.knows(3);
    other.knows(1);
    let groups: HashSet<u32> = (build.family.others.iter())
        .map(|one| process::start_and_group(one.id()).unwrap().unwrap().1)
        .collect();
    assert!(!groups.contains(&build.child.id()) && groups.len() >= 2);

    let begun = Instant::now();
    build.family.end(begun);
    until("the build's end", || {
        build.child.try_wait().unwrap().is_some()
    });
    assert!(!build.family.ended(begun), "the others were not asked yet");
    assert_eq!(build.family.running().len(), 3);
    assert!(build.ends(begun, ASKED));
    assert!(build.family.running().is_empty());
    assert_eq!(other.family.running().len(), 2, "not of this build");
}

#[test]
fn one_whose_parent_ended_is_still_known() {
    let scratch = Scratch::new("family-orphan");
    let mut build = Build::new(
        "mkfifo \"$1/go\"; sh -c 'sleep 61 & read go < \"$0/go\"' \"$1\" & sleep 62 & wait %1; while :; do wait; done",
        scratch.path(),
    );
    let sleeps = |build: &Build, parent: u32| {
        (build.family.others.iter())
            .filter(|one| {
                carried(parent)
                    .children()
                    .is_ok_and(|children| children.contains(one))
            })
            .copied()
            .collect::<Vec<_>>()
    };
    // The inner shell, and the `sleep` that lasts below it.
    let mut found = None;
    until("the inner shell's child", || {
        build.family.look_now();
        let shells = sleeps(&build, build.child.id());
        found = shells.iter().find_map(|shell| {
            let program = shell.program().ok()?;
            if program.ends_with("sleep") {
                return None;
            }
            let first = *sleeps(&build, shell.id()).first()?;
            Some((*shell, first))
        });
        found.is_some()
    });
    let (shell, orphan) = found.unwrap();
    fs::write(scratch.path().join("go"), "go\n").unwrap();
    until("the inner shell's end", || !shell.runs().unwrap());
    build.family.look_now();
    assert!(orphan.runs().unwrap());
    assert!(build.family.others.contains(&orphan));
    assert!(!build.family.others.contains(&shell));

    let begun = Instant::now();
    build.family.end(begun);
    assert!(build.ends(begun, ASKED));
    assert!(!orphan.runs().unwrap());
}

#[test]
fn one_that_ignores_signals_is_killed_last() {
    let scratch = Scratch::new("family-deaf");
    let mut build = Build::new(
        "sh -c 'trap \"\" INT TERM; : > \"$0/deaf\"; while :; do sleep 0.1; done' \"$1\" & trap 'exit 1' INT; while :; do wait; done",
        scratch.path(),
    );
    until("the shell that ignores them", || {
        scratch.path().join("deaf").exists()
    });
    build.family.look_now();
    let begun = Instant::now();
    build.family.end(begun);
    until("the build's end", || {
        build.child.try_wait().unwrap().is_some()
    });
    for _ in 0..20 {
        assert!(!build.family.ended(begun + ASKED));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(build.ends(begun, ASKED + GRACE));
    assert!(build.family.running().is_empty());
}

#[test]
fn leaving_asks_all_at_once() {
    let scratch = Scratch::new("family-leave");
    let mut build = Build::new("sleep 61 & sleep 62 & wait", scratch.path());
    build.knows(2);
    build.family.leave();
    until("the end", || {
        let _ = build.child.try_wait();
        build.family.running().is_empty()
    });
}

#[test]
fn it_is_looked_at_only_now_and_then() {
    let scratch = Scratch::new("family-often");
    let mut build = Build::new("sleep 61 & wait", scratch.path());
    let from = Instant::now();
    build.family.look(from);
    let first = build.family.looked;
    build.family.look(from + LOOK / 2);
    assert_eq!(build.family.looked, first);
    build.family.look(from + LOOK);
    assert_ne!(build.family.looked, first);
    assert!(!build.family.ended(from + PATIENCE), "nobody ended it");
}
