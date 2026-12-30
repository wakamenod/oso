//! Tests of the worker's schedule: dropped buffers first, as a buffer that turns secret is
//! dropped (ADR 0111); then the order, edits that wait for a slice, reports and failures.
//!
//! Must not depend on: threads; these drive the schedule by hand.

use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Splice;

use super::{Job, Outcome, Report, Scheduler};
use crate::document::{Failure, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

const LONG: Duration = Duration::from_secs(30);

fn job(buffer: u32, revision: u64, text: &str, edits: Option<Vec<Splice>>) -> Job<u32> {
    Job {
        buffer,
        language: Language::Rust,
        epoch: 1,
        revision,
        text: Rope::from(text),
        edits,
        shown: Vec::new(),
    }
}

fn shown(mut job: Job<u32>) -> Job<u32> {
    job.shown = std::iter::once(0..job.text.len()).collect();
    job
}

/// Runs slices of long length until nothing is left, and returns the reports.
fn drain(scheduler: &mut Scheduler<u32>, queries: &mut Queries) -> Vec<Report<u32>> {
    let mut reports = Vec::new();
    while let Some(mut checkout) = scheduler.take_next() {
        let outcome = checkout.run_for(queries, LONG, wall);
        reports.extend(scheduler.give_back(checkout, outcome));
    }
    reports
}

#[test]
fn a_job_for_a_buffer_dropped_before_it_ran_never_runs() {
    let mut scheduler = Scheduler::new();
    scheduler.submit(job(1, 1, "fn a() {}\n", None));
    // The buffer turned secret, or was killed, before a thread took the job.
    scheduler.drop_buffer(1);
    assert!(scheduler.take_next().is_none(), "the queued job ran");
    assert!(!scheduler.has(1));
}

#[test]
fn edits_that_came_for_a_buffer_dropped_while_a_slice_ran_never_run() {
    let mut scheduler = Scheduler::new();
    let mut queries = Queries::new();
    scheduler.submit(job(1, 1, "fn a() {}\n", None));
    let mut checkout = scheduler.take_next().unwrap();
    // More text comes, then the buffer turns secret, while the slice runs.
    let edit = Splice {
        start: 0,
        old_len: 0,
        new_len: 3,
    };
    scheduler.submit(job(1, 2, "// fn a() {}\n", Some(vec![edit])));
    scheduler.drop_buffer(1);
    let outcome = checkout.run(&mut queries, wall);
    assert!(
        scheduler.give_back(checkout, outcome).is_none(),
        "it reported"
    );
    assert!(scheduler.take_next().is_none(), "the edits that waited ran");
    assert!(!scheduler.has(1));
}

#[test]
fn a_buffer_dropped_and_sent_again_starts_over_and_its_old_slice_counts_for_nothing() {
    let mut scheduler = Scheduler::new();
    let mut queries = Queries::new();
    scheduler.submit(job(1, 1, "fn a() {}\n", None));
    let mut old = scheduler.take_next().unwrap();
    scheduler.drop_buffer(1);
    scheduler.submit(job(1, 5, "fn b() {}\n", None));
    let outcome = old.run(&mut queries, wall);
    assert!(scheduler.give_back(old, outcome).is_none());
    let reports = drain(&mut scheduler, &mut queries);
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].revision, 5);
}

#[test]
fn shown_buffers_go_first_and_one_thread_at_most_has_a_background_one() {
    let mut scheduler = Scheduler::new();
    scheduler.submit(job(1, 1, "fn a() {}\n", None));
    scheduler.submit(job(2, 1, "fn b() {}\n", None));
    scheduler.submit(shown(job(3, 1, "fn c() {}\n", None)));
    let first = scheduler.take_next().unwrap();
    assert_eq!(first.buffer, 3, "a shown buffer first");
    let second = scheduler.take_next().unwrap();
    assert_eq!(second.buffer, 1, "then the oldest of the others");
    assert!(
        scheduler.take_next().is_none(),
        "a second background buffer waits"
    );
    scheduler.submit(shown(job(4, 1, "fn d() {}\n", None)));
    let third = scheduler.take_next().unwrap();
    assert_eq!(
        third.buffer, 4,
        "a shown buffer does not wait for the background one"
    );
    scheduler.give_back(second, Highlighted::Paused);
    assert_eq!(
        scheduler.take_next().unwrap().buffer,
        2,
        "the background lane is free again"
    );
}

#[test]
fn edits_that_come_during_a_slice_follow_after_it() {
    let mut scheduler = Scheduler::new();
    let mut queries = Queries::new();
    scheduler.submit(shown(job(1, 1, "fn a() {}\n", None)));
    let mut checkout = scheduler.take_next().unwrap();
    let first = Splice {
        start: 0,
        old_len: 0,
        new_len: 1,
    };
    let second = Splice {
        start: 1,
        old_len: 0,
        new_len: 1,
    };
    scheduler.submit(shown(job(1, 2, "/fn a() {}\n", Some(vec![first]))));
    scheduler.submit(shown(job(1, 3, "//fn a() {}\n", Some(vec![second]))));
    assert!(
        scheduler.take_next().is_none(),
        "a checked-out buffer has one thread"
    );
    // A long slice, so that it ends, and reports, on a slow runner too.
    let outcome = checkout.run_for(&mut queries, LONG, wall);
    let report = scheduler.give_back(checkout, outcome).unwrap();
    assert_eq!(
        report.revision, 1,
        "the slice's report is for the text it had"
    );
    let reports = drain(&mut scheduler, &mut queries);
    let last = reports.last().unwrap();
    assert_eq!(last.revision, 3);
    let Outcome::Highlights(highlights) = &last.outcome else {
        panic!("{:?}", last.outcome);
    };
    assert_eq!(highlights.len(), "//fn a() {}\n".len());
    assert_eq!(
        highlights.at(0),
        Some(oso_core::syntax::Highlight::Comment),
        "the edits that waited were followed"
    );
}

#[test]
fn a_job_with_nothing_new_reports_nothing() {
    let mut scheduler = Scheduler::new();
    let mut queries = Queries::new();
    scheduler.submit(shown(job(1, 1, "fn a() {}\n", None)));
    assert_eq!(drain(&mut scheduler, &mut queries).len(), 1);
    // The window scrolled: the same revision, other shown ranges.
    scheduler.submit(shown(job(1, 1, "fn a() {}\n", Some(Vec::new()))));
    assert!(drain(&mut scheduler, &mut queries).is_empty());
}

#[test]
fn a_failed_document_reports_once_and_its_slot_goes() {
    let mut scheduler = Scheduler::new();
    let mut job = job(1, 1, "x", None);
    job.language = Language::MarkdownInline;
    job.text = Rope::from("x".repeat(crate::document::MAX_BYTES).as_str());
    scheduler.submit(job);
    let reports = drain(&mut scheduler, &mut Queries::new());
    assert_eq!(reports.len(), 1);
    assert!(matches!(
        reports[0].outcome,
        Outcome::Failed(Failure::TooLarge)
    ));
    assert!(!scheduler.has(1));
}

#[test]
fn a_slice_that_panicked_loses_only_its_buffer() {
    let mut scheduler = Scheduler::new();
    scheduler.submit(job(1, 1, "fn a() {}\n", None));
    scheduler.submit(shown(job(2, 1, "fn b() {}\n", None)));
    let panicked = scheduler.take_next().unwrap();
    assert_eq!(panicked.buffer, 2);
    let report = scheduler.lost(panicked).unwrap();
    assert!(matches!(report.outcome, Outcome::Lost));
    assert!(!scheduler.has(2));
    assert_eq!(
        drain(&mut scheduler, &mut Queries::new()).len(),
        1,
        "the other goes on"
    );
}

#[test]
fn a_new_language_starts_over() {
    let mut scheduler = Scheduler::new();
    let mut queries = Queries::new();
    scheduler.submit(job(1, 1, "a = 1\n", None));
    let checkout = scheduler.take_next().unwrap();
    let mut toml = job(1, 2, "a = 1\n", Some(Vec::new()));
    toml.language = Language::Toml;
    scheduler.submit(toml);
    assert!(scheduler.give_back(checkout, Highlighted::Paused).is_none());
    let reports = drain(&mut scheduler, &mut queries);
    assert_eq!(reports.last().unwrap().revision, 2);
}

#[test]
fn nothing_is_parsed_or_freed_where_jobs_and_drops_come_in() {
    let mut scheduler = Scheduler::new();
    let mut queries = Queries::new();
    scheduler.submit(shown(job(1, 1, "fn a() {}\n", None)));
    assert!(
        scheduler.slots[&1].document.is_none(),
        "submit made a document"
    );
    drain(&mut scheduler, &mut queries);
    assert!(scheduler.slots[&1].document.is_some());
    // A new start, and a drop: the documents wait for a thread to free them.
    scheduler.submit(shown(job(1, 2, "fn b() {}\n", None)));
    assert_eq!(scheduler.take_doomed().len(), 1, "the reset's old document");
    drain(&mut scheduler, &mut queries);
    scheduler.drop_buffer(1);
    assert_eq!(
        scheduler.take_doomed().len(),
        1,
        "the dropped buffer's document"
    );
    assert!(scheduler.take_doomed().is_empty());
}

#[test]
fn a_document_given_back_for_a_dropped_buffer_waits_to_be_freed() {
    let mut scheduler = Scheduler::new();
    let mut queries = Queries::new();
    scheduler.submit(job(1, 1, "fn a() {}\n", None));
    let mut checkout = scheduler.take_next().unwrap();
    scheduler.drop_buffer(1);
    let outcome = checkout.run_for(&mut queries, LONG, wall);
    assert!(scheduler.give_back(checkout, outcome).is_none());
    assert_eq!(scheduler.take_doomed().len(), 1);
}

#[test]
fn a_shown_buffer_whose_window_went_counts_as_background() {
    let mut scheduler = Scheduler::new();
    scheduler.submit(shown(job(1, 1, "fn a() {}\n", None)));
    scheduler.submit(job(2, 1, "fn b() {}\n", None));
    let first = scheduler.take_next().unwrap();
    assert_eq!(first.buffer, 1);
    // Its window shows another buffer now.
    scheduler.submit(job(1, 1, "fn a() {}\n", Some(Vec::new())));
    assert!(
        scheduler.take_next().is_none(),
        "a second thread on a buffer no window shows"
    );
}

#[test]
fn reports_carry_the_epoch_of_their_start_and_stamps_in_order() {
    let mut scheduler = Scheduler::new();
    let mut queries = Queries::new();
    scheduler.submit(shown(job(1, 1, "fn a() {}\n", None)));
    let first = drain(&mut scheduler, &mut queries);
    let mut again = shown(job(1, 2, "fn b() {}\n", None));
    again.epoch = 2;
    scheduler.submit(again);
    let second = drain(&mut scheduler, &mut queries);
    assert_eq!(first[0].epoch, 1);
    assert_eq!(second[0].epoch, 2);
    assert!(second[0].stamp > first[0].stamp);
}

#[test]
fn a_buffer_says_it_is_done_once_for_each_revision_highlighted_whole() {
    let mut scheduler = Scheduler::new();
    let mut queries = Queries::new();
    scheduler.submit(shown(job(2, 1, "fn a() {}\n", None)));
    let reports = drain(&mut scheduler, &mut queries);
    assert_eq!(reports.last().map(|report| report.done), Some(true));
    assert_eq!(reports.iter().filter(|report| report.done).count(), 1);
    // Shown elsewhere at the same revision: not said again.
    scheduler.submit(job(2, 1, "fn a() {}\n", Some(Vec::new())));
    let reports = drain(&mut scheduler, &mut queries);
    assert!(reports.iter().all(|report| !report.done), "{reports:?}");
    // A new revision is done once more.
    scheduler.submit(shown(job(2, 2, "fn a() {}\n", Some(Vec::new()))));
    let reports = drain(&mut scheduler, &mut queries);
    assert_eq!(reports.iter().filter(|report| report.done).count(), 1);
}

#[test]
fn only_a_done_report_carries_defuns_and_only_where_its_language_has_them() {
    let mut scheduler = Scheduler::new();
    let mut queries = Queries::new();
    scheduler.submit(shown(job(3, 1, "fn a() {}\nfn b() {}\n", None)));
    let reports = drain(&mut scheduler, &mut queries);
    for report in &reports {
        assert_eq!(report.done, report.defuns.is_some(), "{report:?}");
    }
    let defuns = reports.iter().find_map(|report| report.defuns.as_ref());
    assert_eq!(defuns.map(|defuns| defuns.iter().count()), Some(2));
    // OCaml's are found with no query.
    for (id, language) in [(5, Language::Ocaml), (6, Language::OcamlInterface)] {
        let mut ocaml = job(id, 1, "type t = A\nexception B\n", None);
        ocaml.language = language;
        scheduler.submit(shown(ocaml));
        let reports = drain(&mut scheduler, &mut queries);
        let defuns = reports.iter().find_map(|report| report.defuns.as_ref());
        assert_eq!(defuns.map(|defuns| defuns.iter().count()), Some(2));
    }
    // TOML has no definitions query: its done report has none.
    let mut toml = job(4, 1, "a = 1\n", None);
    toml.language = Language::Toml;
    scheduler.submit(shown(toml));
    let reports = drain(&mut scheduler, &mut queries);
    assert!(reports.iter().any(|report| report.done));
    assert!(reports.iter().all(|report| report.defuns.is_none()));
}

#[test]
fn a_first_screen_from_a_small_parse_is_reported_before_the_whole_parse_ends() {
    let mut scheduler = Scheduler::new();
    let mut queries = Queries::new();
    let text = "fn f(a: u32) -> u32 {\n    a + 1\n}\n\n".repeat(30_000);
    let mut first = job(5, 1, &text, None);
    first.shown = std::iter::once(0..2000).collect();
    scheduler.submit(first);
    // Slices of 15 ms: the whole parse of about 1 MiB has 5 ms of each, and the small parse
    // the rest (ADR 0278).
    let report = loop {
        let mut checkout = scheduler.take_next().expect("work was left");
        let outcome = checkout.run_for(&mut queries, Duration::from_millis(15), wall);
        assert_eq!(outcome, Highlighted::Paused, "the whole parse ended first");
        if let Some(report) = scheduler.give_back(checkout, outcome) {
            break report;
        }
    };
    assert!(!report.done);
    let Outcome::Highlights(highlights) = &report.outcome else {
        panic!("{report:?}");
    };
    assert!(highlights.runs(0..2000).any(|(_, run)| run.is_some()));
    let slot = &scheduler.slots[&5];
    assert!(slot.document.as_ref().unwrap().shows_first_screen());
}
