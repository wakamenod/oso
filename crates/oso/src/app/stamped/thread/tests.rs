//! The thread's order of work: what waits, a flush, and a clear against both.
//!
//! Must not depend on: the clock. What is asked for is in the channel before the thread's loop
//! starts, and the channel's end or a flush writes what waits, so no test waits [`QUIET`] out.

use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use super::*;
use crate::app::agent::sites::Names;
use crate::app::stamped::{MAX_STAMP, Store};

/// An entry of a history that only these tests have.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Line(String, String, u64);

impl Entry for Line {
    const STORE: Store = Store {
        called: "tests' history",
        names: &Names {
            directory: "tests",
            file: "lines",
            part: "lines.part",
        },
        lock: "lines.lock",
        thread: "oso-tests-history",
        version: 1,
        keys: ("group", "text"),
        repeats: false,
        bounds: (3, 2),
        max_bytes: 4096,
    };

    fn new(group: &str, text: &str, at: u64) -> Self {
        Self(group.to_owned(), text.to_owned(), at)
    }

    fn group(&self) -> &str {
        &self.0
    }

    fn text(&self) -> &str {
        &self.1
    }

    fn at(&self) -> u64 {
        self.2
    }

    fn kept(&self) -> bool {
        self.2 <= MAX_STAMP
    }
}

/// A fresh private directory for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let test = thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-stamped-{}-{test}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        Self(path)
    }

    /// Runs the thread's loop over `jobs` until they end: what it reported, by name.
    fn run(&self, jobs: Vec<Job<Line>>) -> Vec<&'static str> {
        let (sender, waiting) = mpsc::channel();
        for job in jobs {
            sender.send(job).unwrap();
        }
        drop(sender);
        let said = RefCell::new(Vec::new());
        run(&self.0, &waiting, |event| {
            said.borrow_mut().push(match event {
                Event::Known(_) => "known",
                Event::Cleared(_) => "cleared",
                Event::NotRead(_) => "not read",
                Event::NotWritten(_) => "not written",
                Event::NotCleared(_) => "not cleared",
            });
        });
        said.into_inner()
    }

    /// The texts in the file.
    fn texts(&self) -> Vec<String> {
        let history: History<Line> = file::read(&self.0).unwrap();
        history.entries.into_iter().map(|line| line.1).collect()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn history(texts: &[&str]) -> History<Line> {
    let mut history = History::default();
    for (at, text) in (1..).zip(texts) {
        history.note("g", text, at);
    }
    history
}

fn write(history: &History<Line>, clears: bool) -> Job<Line> {
    let history = history.clone();
    Job::Write { history, clears }
}

#[test]
fn a_run_of_choices_writes_once_the_newest() {
    let scratch = Scratch::new();
    let jobs = vec![
        Job::Read,
        write(&history(&["a"]), false),
        write(&history(&["a", "b"]), false),
    ];
    assert_eq!(scratch.run(jobs), ["known", "known"], "a read and a write");
    assert_eq!(scratch.texts(), ["b", "a"]);
}

#[test]
fn a_flush_writes_what_waits_before_it_answers() {
    let scratch = Scratch::new();
    let (done, answer) = mpsc::sync_channel(1);
    let jobs = vec![write(&history(&["a"]), false), Job::Flush(done)];
    assert_eq!(scratch.run(jobs), ["known"]);
    assert_eq!(answer.recv(), Ok(true));
    assert_eq!(scratch.texts(), ["a"]);
}

#[test]
fn a_clear_beats_a_write_that_waits_and_one_that_comes_late() {
    let scratch = Scratch::new();
    let before = history(&["old", "older"]);
    scratch.run(vec![write(&before, false)]);
    let mut cleared = before.clone();
    cleared.clear(10);
    // One waits as the clear comes, as does one of an instance that has not heard of it after.
    let jobs = vec![
        write(&before, false),
        write(&cleared, true),
        write(&before, false),
    ];
    assert_eq!(scratch.run(jobs), ["cleared", "known"]);
    assert!(scratch.texts().is_empty(), "{:?}", scratch.texts());
    // What is chosen after it stays.
    cleared.note("g", "new", 11);
    scratch.run(vec![write(&cleared, false)]);
    assert_eq!(scratch.texts(), ["new"]);
}
