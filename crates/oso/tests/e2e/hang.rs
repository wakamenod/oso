//! A stuck UI thread: the watchdog writes the copies, and they go once it is back (ADR 0279).
//!
//! Must not depend on: the app's internals, or logic a lower layer can test.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use super::crash_record::assert_private_record;
use super::harness::{App, FAKE_SECRET, Scratch, emergency_dir};
use super::{FAKE_TEXT, assert_no_secret, copy_with, read_copies, typing};

/// How long the flow waits for the copies to come, or to go.
const WAIT: Duration = Duration::from_secs(10);

/// Whether a copy whose metadata is whole is in `directory`. A copy's metadata is renamed in
/// last, so then its text is whole too.
fn has_a_copy(directory: &Path) -> bool {
    std::fs::read_dir(directory).is_ok_and(|mut entries| {
        entries.any(|entry| {
            entry.is_ok_and(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|found| found == "meta")
            })
        })
    })
}

/// Whether nothing is left in `directory`, or it is gone. Unlike [`read_copies`], it takes a text
/// alone as not yet gone: a copy's metadata is removed first, then its text.
fn nothing_left(directory: &Path) -> bool {
    match std::fs::read_dir(directory) {
        Ok(mut entries) => entries.next().is_none(),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Waits up to [`WAIT`] for `done`.
fn until(done: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < WAIT {
        if done() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    done()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_hang_writes_copies_that_go_once_the_ui_thread_is_back() {
    let scratch = Scratch::new("hang");
    let secret = scratch.write(".env", FAKE_SECRET.as_bytes());
    let mut app = App::start_with_hang_after(scratch.path(), Duration::from_millis(500));
    let state = app.wait_until_ready();
    let scratch_id = state["buffers"]
        .as_array()
        .and_then(|buffers| buffers.iter().find(|buffer| buffer["name"] == "*scratch*"))
        .expect("a *scratch* buffer")["id"]
        .clone();
    app.open_file(&secret);
    app.wait_until_ready();
    app.send_keys(&typing(FAKE_TEXT));
    assert_eq!(app.state()["buffer"]["secret"], true);
    app.show_buffer(&scratch_id);
    app.send_keys(&typing(FAKE_TEXT));

    // The reply comes once the UI thread is back, so another thread watches the directory.
    let directory = emergency_dir(scratch.path());
    let watching = directory.clone();
    let watcher =
        thread::spawn(move || until(|| has_a_copy(&watching)).then(|| read_copies(&watching)));
    app.run_command("dev-stall", Some(3000))
        .expect("the stall ends");
    let copies = watcher
        .join()
        .expect("the watcher")
        .expect("no copy while the UI thread was stuck");

    assert_eq!(copies.len(), 1, "*scratch*, and not the secret");
    assert_eq!(copy_with(&copies, "name *scratch*"), FAKE_TEXT.as_bytes());
    copy_with(&copies, "why hang");
    for (meta, text) in &copies {
        assert!(
            !meta.contains(FAKE_SECRET) && !String::from_utf8_lossy(text).contains(FAKE_SECRET),
            "a copy holds the secret"
        );
    }

    let state = app.wait_for("the notice", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with("oso was stuck for"))
    });
    let echo = state["echo"].as_str().unwrap_or_default();
    let (said, record) = (echo.split_once(" s in "))
        .and_then(|(_, what)| what.split_once(" Record: "))
        .expect("the notice names what hung and its record");
    assert_eq!(
        said,
        "an event from a thread, which ran dev-stall. Please report it."
    );
    assert!(
        until(|| nothing_left(&directory)),
        "the copies of a hang that ended stay"
    );

    // Its record stays, says when the hang ended, and is not announced again (ADR 0279).
    let records = scratch.path().join("state").join("crashes");
    let record = Path::new(record);
    assert_eq!(record.parent(), Some(records.as_path()));
    assert!(
        until(|| std::fs::read_to_string(record).is_ok_and(|text| text.contains("\nended "))),
        "the record says when the hang ended"
    );
    assert_private_record(record);

    let log = app.stop_and_read_log();
    assert_no_secret(&log, "the log");
    assert!(!log.contains(FAKE_TEXT), "the log quotes the text");
    assert!(
        log.contains("oso: the UI thread has been stuck for"),
        "the watchdog says so"
    );
    assert!(log.contains("which ran dev-stall"), "and what ran");
    assert!(
        log.contains("oso wrote 1 emergency copy in"),
        "and how many"
    );
    assert!(
        log.contains("oso wrote no copy of 1 unsaved buffer that may hold secrets"),
        "and what it left out"
    );
}
