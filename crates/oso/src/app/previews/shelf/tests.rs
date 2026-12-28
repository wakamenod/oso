//! Tests in a scratch state directory.
//!
//! Must not depend on: oso's own state directory.

use std::path::PathBuf;
use std::time::Instant;

use super::*;
use crate::saver::tests::Scratch;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const SHELF: Shelf = Shelf {
    directory: "things",
    most: 3,
    kept: Some(DAY),
};

/// How long a lock that was just let go is asked for. A program that another test starts at that moment
/// has a copy of it until it runs.
const LET_GO: Duration = Duration::from_secs(10);

struct State {
    scratch: Scratch,
    path: PathBuf,
}

impl State {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(&format!("preview-shelf-{name}"));
        let path = scratch.path().join("state");
        PrivateDir::open(&path).unwrap();
        Self { scratch, path }
    }

    fn all(&self) -> PathBuf {
        self.path.join(SHELF.directory)
    }

    fn take(&self, number: usize) -> io::Result<Taken> {
        SHELF.take(&self.path, &name(number), LET_GO)
    }

    /// Makes that one, last used `ago` before `now`.
    fn used(&self, number: usize, now: SystemTime, ago: Duration) {
        self.take(number).unwrap();
        let used = File::open(self.all().join(name(number)).join(USED)).unwrap();
        used.set_modified(now - ago).unwrap();
    }

    /// Sweeps until only those of `left` are there, as a sweep that finds a lock held does nothing.
    fn swept(&self, now: SystemTime, left: &[usize]) {
        again_until(|| {
            SHELF.sweep(&self.path, now);
            self.left() == left
        });
        assert_eq!(self.left(), left);
    }

    /// The numbers of those that are there.
    fn left(&self) -> Vec<usize> {
        (0..20)
            .filter(|number| self.all().join(name(*number)).exists())
            .collect()
    }
}

/// Does `ask` until it says yes, for [`LET_GO`] at most: whether it did.
fn again_until(mut ask: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + LET_GO;
    loop {
        let done = ask();
        if done || Instant::now() > until {
            return done;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn name(number: usize) -> String {
    format!("{number:032x}")
}

#[test]
fn only_an_old_one_that_nobody_uses_goes() {
    let state = State::new("old");
    let now = SystemTime::now();
    state.used(1, now, DAY / 2);
    state.used(2, now, DAY * 2);
    state.used(3, now, DAY * 3);
    // Taken as a drawing that began long ago would have it.
    let _in_use = state.take(3).unwrap();
    let used = File::open(state.all().join(name(3)).join(USED)).unwrap();
    used.set_modified(now - DAY * 3).unwrap();
    state.swept(now, &[1, 3]);
}

#[test]
fn the_ones_unused_for_longest_go_when_there_are_too_many() {
    let state = State::new("many");
    let now = SystemTime::now();
    let minutes = |count: u32| Duration::from_secs(60) * count;
    for (number, ago) in [(1, 5), (2, 1), (3, 4), (4, 2), (5, 3)] {
        state.used(number, now, minutes(ago));
    }
    // The oldest is in use, so the next ones go in its place.
    let in_use = state.take(1).unwrap();
    let used = File::open(state.all().join(name(1)).join(USED)).unwrap();
    used.set_modified(now - minutes(5)).unwrap();
    state.swept(now, &[1, 2, 4]);
    SHELF.sweep(&state.path, now);
    assert_eq!(state.left(), [1, 2, 4]);
    drop(in_use);
    state.used(6, now, minutes(0));
    state.swept(now, &[2, 4, 6]);
}

#[test]
fn one_sweep_removes_only_some_and_two_do_not_go_at_once() {
    let state = State::new("some");
    let now = SystemTime::now();
    for number in 0..9 {
        state.used(number, now, DAY * 2 - Duration::from_secs(number as u64));
    }
    let all = PrivateDir::open(state.all()).unwrap();
    let other = lock_file(&all, SWEEPS, Duration::ZERO).unwrap();
    SHELF.sweep(&state.path, now);
    assert_eq!(state.left().len(), 9);
    drop(other);
    state.swept(now, &[4, 5, 6, 7, 8]);
}

#[test]
fn what_is_not_osos_stays() {
    let state = State::new("others");
    let now = SystemTime::now();
    let outside = state.scratch.path().join("outside");
    PrivateDir::open(&outside).unwrap();
    fs::write(outside.join(USED), "").unwrap();
    PrivateDir::open(state.all()).unwrap();
    // With a name of another kind, one with no time, and a link to one that is old.
    let mine = state.all().join("mine");
    fs::create_dir(&mine).unwrap();
    fs::write(mine.join(USED), "").unwrap();
    let bare = state.all().join(name(1));
    PrivateDir::open(&bare).unwrap();
    std::os::unix::fs::symlink(&outside, state.all().join(name(2))).unwrap();
    // None of them counts as one of the most there may be.
    for number in 3..6 {
        state.used(number, now, Duration::ZERO);
    }
    SHELF.sweep(&state.path, now);
    assert_eq!(state.left(), [1, 2, 3, 4, 5]);
    state.swept(now + DAY * 2, &[1, 2]);
    assert!(mine.join(USED).is_file() && outside.join(USED).is_file());
}

#[test]
fn one_used_since_it_was_found_stays() {
    let state = State::new("since");
    let now = SystemTime::now();
    state.used(1, now, DAY * 2);
    let all = PrivateDir::open(state.all()).unwrap();
    let name = OsString::from(name(1));
    let found = used_at(&all, &name);
    assert!(found.is_some());
    // Another oso takes it and lets it go before the lock is asked for.
    state.take(1).unwrap();
    assert!(!remove(&all, &name, found).unwrap());
    assert_eq!(state.left(), [1]);
    let used = used_at(&all, &name);
    assert!(again_until(|| remove(&all, &name, used).unwrap()));
    assert_eq!(state.left(), [0; 0]);
}

#[test]
fn one_that_is_removed_while_it_is_waited_for_is_made_anew() {
    let state = State::new("anew");
    let path = state.all().join(name(1));
    drop(state.take(1).unwrap());
    fs::write(path.join("data"), "old").unwrap();
    let lock = lock_file(&PrivateDir::open(&path).unwrap(), LOCK, LET_GO).unwrap();
    let going = state.all().join(format!("{GOING}{}", name(1)));
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| SHELF.take(&state.path, &name(1), Duration::from_secs(20)));
        std::thread::sleep(Duration::from_millis(300));
        fs::rename(&path, &going).unwrap();
        drop(lock);
        waits.join().unwrap().unwrap();
    });
    assert!(path.join(USED).is_file() && path.join(LOCK).is_file());
    assert!(!path.join("data").exists());
    // What an oso that ended left half removed goes, new as it is.
    assert!(again_until(|| {
        SHELF.sweep(&state.path, SystemTime::now());
        !going.exists()
    }));
    assert_eq!(state.left(), [1]);
}
