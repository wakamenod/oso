//! The thread: reads, writes at once, and tries again what another instance held up.
//!
//! Must not depend on: the window.

use std::sync::mpsc;

use super::entries::tests::{chosen, package};
use super::file::tests::Scratch;
use super::*;

/// Runs the thread's loop over `jobs`, and gives what it reported.
fn ran(directory: &Path, jobs: Vec<Job>) -> Vec<KeptEvent> {
    let (sender, waiting) = mpsc::channel();
    for job in jobs {
        sender.send(job).unwrap();
    }
    drop(sender);
    let events = std::cell::RefCell::new(Vec::new());
    run(directory, &waiting, |event| events.borrow_mut().push(event));
    events.into_inner()
}

fn write(entries: &Entries, clears: Clears) -> Job {
    Job::Write {
        entries: entries.clone(),
        clears,
    }
}

#[test]
fn a_write_is_there_once_a_flush_is_answered() {
    let scratch = Scratch::new();
    let mut entries = Entries::default();
    entries.choose(&package("a"), chosen("macos"), 1);
    let (done, answer) = mpsc::sync_channel(1);
    let events = ran(
        &scratch.directory(),
        vec![
            Job::Read,
            write(&entries, Clears::Nothing),
            Job::Flush(done),
        ],
    );
    assert_eq!(answer.recv(), Ok(true));
    let [KeptEvent::Known(empty), KeptEvent::Known(known)] = &events[..] else {
        panic!("{events:?}");
    };
    assert!(empty.device(&package("a")).is_none());
    assert_eq!(known.device(&package("a")), Some(&chosen("macos")));
}

#[test]
fn a_failed_write_says_whether_it_was_a_clear() {
    let scratch = Scratch::new();
    scratch.put(b"{\"version\":2}\n");
    let entries = Entries::default();
    let events = ran(
        &scratch.directory(),
        vec![
            Job::Read,
            write(&entries, Clears::Nothing),
            write(&entries, Clears::Everything),
        ],
    );
    assert!(
        matches!(
            &events[..],
            [
                KeptEvent::NotRead(_),
                KeptEvent::NotWritten(_),
                KeptEvent::NotCleared(_)
            ]
        ),
        "{events:?}"
    );
}
