//! The panic hook, what it does when writing or printing cannot get anywhere, and a panic
//! while publishing (ADR 0062). The hook itself is never installed here.
//!
//! Must not depend on: `app` or winit.

use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{Scratch, file_buffer, published, scratch_editor, texts};
use crate::emergency::hook::{Place, on_panic, place_of, say_to};
use crate::emergency::{Limits, Why};

/// The stall limit of a test in which a stall's length must pass with nothing given up. The
/// writer's start, opening the private directory and starting the thread, has [`START`], so
/// this need only cover the gaps between its ticks, a twentieth of it each. Each test takes
/// [`PAST_STALL`], and the whole test run with it, so this is no longer than it must be. A
/// test that only needs a writer to be given up on has no use for this: `before_sync` starts
/// a short limit once the writer has got there, which a late start cannot use up.
const STALL: Duration = Duration::from_secs(1);

/// How long the tests that use [`STALL`] go on for.
const PAST_STALL: Duration = Duration::from_millis(1250);

/// The limit before a writer's first word, in a test that does not wait for it to pass: far
/// past any start on a busy runner.
const START: Duration = Duration::from_secs(600);

/// What a test that must not hang allows. Far past any pause on a runner, which must not
/// fail it.
const NO_HANG: Duration = Duration::from_secs(300);

/// A writer that blocks until the test drops the sender it returns.
fn stuck() -> (
    std::sync::mpsc::Sender<()>,
    Mutex<std::sync::mpsc::Receiver<()>>,
) {
    let (release, stuck) = std::sync::mpsc::channel();
    (release, Mutex::new(stuck))
}

#[test]
fn a_write_that_stops_getting_anywhere_is_given_up_on() {
    let scratch = Scratch::new();
    let emergency = published(&scratch.copies(), &scratch_editor("stuck"));
    let started = Instant::now();
    let (release, stuck) = stuck();
    // Short, as this writer never says a word: whether it has started by the time the limit
    // passes makes no difference to what is waiting for it.
    let limits = Limits {
        first: Duration::from_millis(50),
        stall: Duration::from_millis(50),
        sync: Duration::from_secs(600),
    };
    let report = emergency.shared.write_copies_with(limits, move |_, _, _| {
        let _ = stuck.lock().unwrap().recv();
        Ok(String::new())
    });
    assert!(started.elapsed() < NO_HANG);
    assert_eq!((report.wrote, report.failed), (0, 1));
    assert!(report.to_string().contains("stopped getting anywhere"));
    drop(release);
}

#[test]
fn a_slow_write_that_ticks_is_not_given_up_on() {
    let scratch = Scratch::new();
    let emergency = published(&scratch.copies(), &scratch_editor("slow"));
    // Longer than the limit in all, with far less than it between ticks.
    let limits = Limits {
        first: START,
        stall: STALL,
        sync: Duration::from_secs(600),
    };
    let report = emergency.shared.write_copies_with(limits, |_, _, ticks| {
        let started = Instant::now();
        while started.elapsed() < PAST_STALL {
            std::thread::sleep(STALL / 20);
            ticks.progress();
        }
        Ok(String::new())
    });
    assert_eq!(report.wrote, 1);
}

#[test]
fn the_smallest_go_first_so_that_a_huge_buffer_stuck_on_a_slow_disk_costs_only_itself() {
    let scratch = Scratch::new();
    let mut editor = scratch_editor(&"huge".repeat(100));
    file_buffer(&mut editor, "/p/small.txt", Some(&[]), "s");
    file_buffer(&mut editor, "/p/medium.txt", Some(&[]), "medium");
    let emergency = published(&scratch.copies(), &editor);
    let (release, stuck) = stuck();
    let order = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&order);
    let limits = Limits {
        first: START,
        stall: Duration::from_secs(600),
        sync: Duration::from_millis(50),
    };
    let report = emergency
        .shared
        .write_copies_with(limits, move |_, entry, ticks| {
            seen.lock().unwrap().push(entry.identity.name.clone());
            if entry.identity.name == "*scratch*" {
                ticks.before_sync();
                let _ = stuck.lock().unwrap().recv();
            }
            Ok(String::new())
        });
    assert_eq!(
        *order.lock().unwrap(),
        ["small.txt", "medium.txt", "*scratch*"],
        "by the length of the text and not the order of the buffers"
    );
    assert_eq!((report.wrote, report.failed), (2, 1));
    drop(release);
}

#[test]
fn a_long_sync_has_its_own_allowance_and_a_stuck_one_still_ends() {
    let scratch = Scratch::new();
    let emergency = published(&scratch.copies(), &scratch_editor("syncing"));
    let limits = Limits {
        first: START,
        stall: STALL,
        sync: Duration::from_secs(600),
    };
    let report = emergency.shared.write_copies_with(limits, |_, _, ticks| {
        ticks.before_sync();
        std::thread::sleep(PAST_STALL);
        ticks.progress();
        Ok(String::new())
    });
    assert_eq!(
        report.wrote, 1,
        "past the stall limit, as a sync says nothing"
    );

    let emergency = published(&scratch.copies(), &scratch_editor("stuck syncing"));
    let (release, stuck) = stuck();
    let limits = Limits {
        first: START,
        stall: Duration::from_secs(600),
        sync: Duration::from_millis(50),
    };
    let report = emergency
        .shared
        .write_copies_with(limits, move |_, _, ticks| {
            ticks.before_sync();
            let _ = stuck.lock().unwrap().recv();
            Ok(String::new())
        });
    assert_eq!(
        (report.wrote, report.failed),
        (0, 1),
        "a stuck sync does not hang"
    );
    drop(release);
}

#[test]
fn a_panic_while_publishing_neither_hangs_the_hook_nor_loses_what_it_can_still_use() {
    let scratch = Scratch::new();
    let emergency = published(&scratch.copies(), &scratch_editor("published"));

    // Held on this thread, as if the panic came with the lock taken. It cannot be read.
    let held = emergency.shared.state.lock().unwrap();
    let report = emergency.shared.write_copies(Why::Panic);
    assert_eq!(report.wrote, 0);
    assert!(
        report
            .to_string()
            .contains("while the text was being recorded")
    );
    drop(held);

    // A lock poisoned by that panic is as good as any: only moves happen under it.
    let shared = Arc::clone(&emergency.shared);
    let poisoned = std::thread::spawn(move || {
        let _held = shared.state.lock().unwrap();
        panic!("deliberate panic in a test, while publishing");
    })
    .join();
    assert!(poisoned.is_err());
    let report = emergency.shared.write_copies(Why::Panic);
    assert_eq!(report.wrote, 1, "the last published state");
    assert_eq!(texts(&scratch.copies()), ["published"]);
}

#[test]
fn the_hook_saves_only_outside_a_command_on_the_ui_thread() {
    let scratch = Scratch::new();
    let emergency = published(&scratch.copies(), &scratch_editor("text"));
    let shared = &emergency.shared;
    assert_eq!(place_of(shared), Place::OutsideCommand);

    let publisher = emergency.publisher();
    let boundary = publisher.enter_command("test");
    assert_eq!(place_of(shared), Place::InCommand);
    on_panic(shared, "here:1:1".to_owned(), io::sink());
    assert!(texts(&scratch.copies()).is_empty(), "the editor runs on");
    drop(boundary);
    assert_eq!(place_of(shared), Place::OutsideCommand);

    let other = Arc::clone(shared);
    std::thread::spawn(move || {
        assert_eq!(place_of(&other), Place::OtherThread);
        on_panic(&other, "here:1:1".to_owned(), io::sink());
    })
    .join()
    .unwrap();
    assert!(texts(&scratch.copies()).is_empty(), "it catches its own");

    on_panic(shared, "here:1:1".to_owned(), io::sink());
    assert_eq!(
        texts(&scratch.copies()),
        ["text"],
        "written before unwinding"
    );
}

/// A stderr nobody reads: a write never returns.
struct Blocked(Mutex<std::sync::mpsc::Receiver<()>>);

impl Write for Blocked {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        let _ = self.0.lock().unwrap().recv();
        Err(io::Error::other("the test is over"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A stderr that has gone: every write fails.
struct Gone;

impl Write for Gone {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("the terminal has gone"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_blocked_or_a_gone_stderr_holds_nothing_up() {
    let (release, blocked) = std::sync::mpsc::channel();
    let started = Instant::now();
    say_to(
        Blocked(Mutex::new(blocked)),
        || "words".to_owned(),
        Duration::from_millis(50),
    );
    assert!(started.elapsed() < NO_HANG, "it gave up");
    drop(release);
    say_to(Gone, || "words".to_owned(), Duration::from_secs(10));
}

#[test]
fn a_second_panic_under_one_command_writes_the_copies_as_the_process_is_going() {
    let scratch = Scratch::new();
    let emergency = published(&scratch.copies(), &scratch_editor("text"));
    let shared = &emergency.shared;
    let publisher = emergency.publisher();

    let boundary = publisher.enter_command("test");
    on_panic(shared, "here:1:1".to_owned(), io::sink());
    assert!(texts(&scratch.copies()).is_empty(), "caught");
    on_panic(shared, "here:2:2".to_owned(), io::sink());
    assert_eq!(
        texts(&scratch.copies()),
        ["text"],
        "a Drop during unwinding"
    );
    drop(boundary);

    // The next command starts afresh.
    let boundary = publisher.enter_command("test");
    assert_eq!(place_of(shared), Place::InCommand);
    assert!(
        !shared
            .panicked_in_command
            .load(std::sync::atomic::Ordering::Relaxed)
    );
    drop(boundary);
}

#[test]
fn only_a_panic_that_ends_the_process_leaves_a_record_and_it_quotes_no_text() {
    let scratch = Scratch::new();
    let records = scratch.0.join("crashes");
    let emergency =
        crate::emergency::Emergency::keeping_records(Some(scratch.copies()), Some(records.clone()));
    emergency
        .publisher()
        .publish(&scratch_editor("a secret draft"));
    let shared = &emergency.shared;

    let publisher = emergency.publisher();
    let boundary = publisher.enter_command("test");
    on_panic(shared, "here:1:1".to_owned(), io::sink());
    drop(boundary);
    let other = Arc::clone(shared);
    std::thread::spawn(move || on_panic(&other, "here:1:1".to_owned(), io::sink()))
        .join()
        .unwrap();
    assert!(
        !records.exists(),
        "a caught panic and another thread's leave none"
    );

    on_panic(shared, "here:2:2".to_owned(), io::sink());
    let found: Vec<_> = std::fs::read_dir(&records)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    let record = std::fs::read_to_string(&found[0]).unwrap();
    assert!(record.contains("\nwhat panic\n"), "{record}");
    assert!(record.contains("\nat here:2:2\n"), "{record}");
    assert!(!record.contains("a secret draft"), "{record}");
}
