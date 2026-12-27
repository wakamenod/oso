//! Tests of a run's thread, whose output is read for places (ADR 0361), with the system's
//! `/bin/sh`, and of what the echo area says as it ends.
//!
//! Must not depend on: the UI thread; they run real commands with `/bin/sh`.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;

use oso_core::editor::{Editor, RunPlace, RunSeverity};

use super::{counted, is_notice};

use crate::app::shell_command::run::{MAX_PIECE, Shared, ShellEvent, Start, What, run};
use crate::app::shell_command::text::End;
use crate::terminal::shell;

/// Runs `command` as `compile` does, and puts what it wrote in a run's buffer, as it comes.
fn ran(command: &str) -> (Editor, oso_core::buffer::BufferId, End) {
    let directory = std::env::temp_dir().canonicalize().unwrap();
    let mut editor = Editor::default();
    let id = editor.begin_run(&directory, &directory, command, false);
    let start = Start {
        run: 1,
        what: What::Shell(command.to_owned()),
        directory,
        project: None,
        settings: shell::Settings {
            shell: Some(PathBuf::from("/bin/sh")),
            ..shell::Settings::default()
        },
        streamed: true,
        read: true,
    };
    let (sent, events) = mpsc::channel();
    let (_controls, taken) = mpsc::channel();
    let shared = Shared::default();
    let end = std::thread::scope(|scope| {
        let (shared, start) = (&shared, &start);
        scope.spawn(move || run(start, &taken, shared, &|event| sent.send(event).is_ok()));
        loop {
            match events
                .recv_timeout(Duration::from_secs(30))
                .expect("an event")
            {
                ShellEvent::Output { text, .. } => {
                    shared.in_flight.fetch_sub(1, Ordering::SeqCst);
                    assert!(text.text.len() <= MAX_PIECE);
                    assert!(text.text.ends_with('\n'), "a piece is whole lines");
                    editor.append_run_text(id, text);
                }
                ShellEvent::Ended { end, text, .. } => {
                    editor.append_run_text(id, text);
                    break end;
                }
                ShellEvent::Tick { .. } => {}
            }
        }
    });
    (editor, id, end)
}

#[test]
fn places_come_with_the_output_and_lie_on_their_text() {
    let (editor, id, end) = ran(
        "echo 'x.c:1:24: error: no'; sleep 0.1; echo 'x.c:2:5: warning: w' >&2; \
         printf 'y.c:3'; exit 2",
    );
    assert_eq!(end, End::Code(2));
    let text = editor.buffer(id).unwrap().text();
    let places: Vec<(String, RunSeverity)> = (editor.run_places(id).iter())
        .map(|p| (text.slice(p.range.clone().unwrap()).to_string(), p.severity))
        .collect();
    assert_eq!(
        places,
        [
            ("x.c:1:24".to_owned(), RunSeverity::Error),
            ("x.c:2:5".to_owned(), RunSeverity::Warning),
            ("y.c:3".to_owned(), RunSeverity::Error),
        ]
    );
    assert_eq!(counted(editor.run_places(id)), " 2 errors, 1 warning");
}

/// A build's whole output, some 12 MiB of tests that pass between two errors: more than the
/// buffer keeps.
#[test]
fn the_first_error_of_a_long_output_stays_and_the_last_is_found() {
    let (editor, id, end) = ran("echo 'thread main panicked at src/first.rs:6:17:'; \
         yes 'test buffer::tests::a_test_with_a_name_as_long_as_most ... ok' | head -n 190000; \
         echo '  --> src/last.rs:9:1'");
    assert_eq!(end, End::Code(0));
    assert!(editor.buffer(id).unwrap().text().len() <= 8 * 1024 * 1024);
    let places = editor.run_places(id);
    let paths: Vec<(&str, bool)> = (places.iter())
        .map(|place| (place.path.as_str(), place.range.is_some()))
        .collect();
    assert_eq!(paths, [("src/first.rs", false), ("src/last.rs", true)]);
}

#[test]
fn the_end_counts_errors_and_warnings_and_no_notes() {
    let of = |severity| RunPlace {
        range: None,
        severity,
        path: "a".into(),
        directory: None,
        trace: None,
        line: 1,
        column: None,
    };
    assert_eq!(counted(&[]), "");
    assert_eq!(counted(&[of(RunSeverity::Note)]), "");
    assert_eq!(counted(&[of(RunSeverity::Error)]), " 1 error");
    let warnings = [of(RunSeverity::Warning), of(RunSeverity::Warning)];
    assert_eq!(counted(&warnings), " 2 warnings");
}

#[test]
fn a_failure_s_calls_are_one_error_the_one_that_failed_first() {
    use super::failures;
    use oso_core::editor::RunTrace;
    let of = |number: usize, last, severity| RunPlace {
        range: None,
        severity,
        path: "a".into(),
        directory: None,
        trace: (number > 0).then_some(RunTrace { number, last }),
        line: 1,
        column: None,
    };
    let places = [
        of(0, false, RunSeverity::Error),
        of(1, true, RunSeverity::Error),
        of(1, true, RunSeverity::Error),
        of(0, false, RunSeverity::Note),
        of(2, false, RunSeverity::Error),
        of(2, false, RunSeverity::Error),
        of(0, false, RunSeverity::Error),
        of(0, false, RunSeverity::Error),
    ];
    assert_eq!(
        failures(&places),
        [vec![0], vec![2, 1], vec![4, 5], vec![6], vec![7]]
    );
    assert_eq!(counted(&places), " 5 errors");
}

#[test]
fn the_end_of_a_run_that_no_header_keeps_does_not_go_by_itself() {
    for end in [End::Code(0), End::Code(2), End::Stopped] {
        assert!(is_notice(&end), "{end:?}");
    }
    assert!(is_notice(&End::Signal("SIGSEGV".to_owned())));
    assert!(!is_notice(&End::Failed("no shell".to_owned())));
}
