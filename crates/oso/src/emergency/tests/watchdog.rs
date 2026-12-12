//! The watchdog: copies on a hang, removed once the UI thread is back (ADR 0279).
//!
//! Must not depend on: `app` or winit; it drives the mark and the watchdog itself.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use super::super::watchdog::{HANG, hang_line};
use super::super::{Phase, Report, meta};
use super::{Scratch, names, published, scratch_editor, texts};

/// The `why` of each copy's metadata in `directory`, but for one removed meanwhile.
fn whys(directory: &Path) -> Vec<Option<&'static str>> {
    names(directory, "meta")
        .iter()
        .filter_map(|path| fs::read(path).ok())
        .map(|bytes| meta::parse(&bytes).unwrap().why)
        .collect()
}

/// Whether the watchdog has recorded a hang. Its copies are whole a little before.
fn recorded(emergency: &super::super::Emergency) -> bool {
    emergency.shared.hang.lock().unwrap().is_some()
}

/// Waits up to 10 s for `done`.
fn until(mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    done()
}

#[test]
fn an_event_is_a_hang_only_past_the_limit_and_only_while_it_runs() {
    let scratch = Scratch::new();
    let emergency = published(&scratch.copies(), &scratch_editor("text"));
    let busy = &emergency.shared.busy;
    assert_eq!(busy.hung(Instant::now() + HANG * 2, HANG), None);
    let scope = emergency.busy(Phase::Key);
    let since = busy.since();
    assert_eq!(busy.hung(Instant::now(), HANG), None);
    assert_eq!(busy.hung(Instant::now() + HANG, HANG), Some(since));
    drop(scope);
    assert_eq!(busy.hung(Instant::now() + HANG * 2, HANG), None);
}

#[test]
fn a_hang_writes_copies_that_go_once_the_ui_thread_is_back() {
    let scratch = Scratch::new();
    let directory = scratch.copies();
    let emergency = published(&directory, &scratch_editor("a draft"));
    emergency.start_watchdog(Duration::from_millis(100));
    let before = Instant::now();
    let scope = emergency.busy(Phase::Key);
    let within = Instant::now();
    emergency.shared.busy.ran("dev-stall");
    assert!(until(|| recorded(&emergency)));
    assert_eq!(whys(&directory), [Some("hang")]);
    assert_eq!(texts(&directory), ["a draft"]);
    // Still stuck: nothing to say yet, and the copies stay.
    assert_eq!(emergency.hang_ended(), None);
    drop(scope);
    let least = within.elapsed();
    let said = emergency.hang_ended().unwrap();
    let most = before.elapsed();
    // The time it was stuck, which a slow machine makes seconds: between what this thread saw
    // of it, give or take the millisecond the event's start is kept to.
    let rest = said.strip_prefix("oso was stuck for ").expect(&said);
    let (seconds, rest) = rest.split_once(' ').expect(&said);
    let seconds: u64 = seconds.parse().expect(&said);
    let slack = Duration::from_millis(2);
    assert!(
        (least.saturating_sub(slack).as_secs()..=(most + slack).as_secs()).contains(&seconds),
        "{said}: between {least:?} and {most:?}"
    );
    assert!(
        rest.starts_with("s in a key event, which ran dev-stall"),
        "{said}"
    );
    assert!(!said.contains("a draft"), "{said}");
    assert!(until(|| names(&directory, "txt").is_empty()));
    assert!(names(&directory, "meta").is_empty());
    assert_eq!(emergency.hang_ended(), None);
    emergency.shared.stand_down();
}

#[test]
fn a_hang_is_written_once_and_the_state_again_after_it() {
    let scratch = Scratch::new();
    let directory = scratch.copies();
    let emergency = published(&directory, &scratch_editor("text"));
    emergency.start_watchdog(Duration::from_millis(100));
    let scope = emergency.busy(Phase::Frame);
    assert!(until(|| recorded(&emergency)));
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(whys(&directory).len(), 1, "one hang, one copy");
    drop(scope);
    assert!(emergency.hang_ended().is_some());
    assert!(until(|| whys(&directory).is_empty()));
    // The state is not taken for written: a later hang writes it again.
    let scope = emergency.busy(Phase::Frame);
    assert!(until(|| recorded(&emergency)));
    assert_eq!(whys(&directory).len(), 1);
    drop(scope);
    assert!(emergency.hang_ended().is_some());
    assert!(until(|| whys(&directory).is_empty()));
    emergency.shared.stand_down();
}

#[test]
fn a_watchdog_that_stood_down_writes_nothing() {
    let scratch = Scratch::new();
    let directory = scratch.copies();
    let emergency = published(&directory, &scratch_editor("text"));
    emergency.shared.stand_down();
    emergency.start_watchdog(Duration::from_millis(100));
    let scope = emergency.busy(Phase::Key);
    std::thread::sleep(Duration::from_millis(500));
    assert!(whys(&directory).is_empty());
    drop(scope);
    assert_eq!(emergency.hang_ended(), None);
}

#[test]
fn the_hang_line_names_the_event_and_the_copies_and_no_text() {
    let report = Report {
        wrote: 2,
        directory: Some("/copies".into()),
        ..Report::default()
    };
    let line = hang_line(6, "a key event, which ran dev-stall", &report);
    assert!(
        line.starts_with(
            "oso: the UI thread has been stuck for 6 s in a key event, which ran dev-stall\n"
        ),
        "{line}"
    );
    assert!(line.contains("/copies"), "{line}");
    assert!(
        line.ends_with("\noso removes them if it comes back"),
        "{line}"
    );
    assert_eq!(
        hang_line(6, "a frame", &Report::default()),
        "oso: the UI thread has been stuck for 6 s in a frame"
    );
}

#[test]
fn a_hang_leaves_a_record_that_says_when_it_ended() {
    let scratch = Scratch::new();
    let records = scratch.0.join("crashes");
    let emergency =
        super::super::Emergency::keeping_records(Some(scratch.copies()), Some(records.clone()));
    emergency.publisher().publish(&scratch_editor("text"));
    emergency.start_watchdog(Duration::from_millis(100));
    let scope = emergency.busy(Phase::Key);
    assert!(until(|| recorded(&emergency)));
    let found: Vec<_> = fs::read_dir(&records).unwrap().collect();
    assert_eq!(found.len(), 1);
    drop(scope);
    let said = emergency.hang_ended().unwrap();
    let seen = said
        .split_once(" Record: ")
        .map(|(_, path)| path.to_owned());
    let seen = Path::new(seen.as_deref().unwrap()).to_owned();
    assert!(seen.to_str().unwrap().ends_with("-hang.seen.txt"), "{said}");
    assert!(until(
        || fs::read_to_string(&seen).is_ok_and(|text| text.contains("\nended "))
    ));
    emergency.shared.stand_down();
}
