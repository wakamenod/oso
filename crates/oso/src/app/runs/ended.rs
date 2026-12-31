//! What the echo area says as a run ends (ADR 0361): how its tests did, or how many errors it named;
//! and which of its places are one error.
//!
//! Must not depend on: the editor's state, threads or processes; these are rules over what was read.
//!
//! - **How the program ended comes first,** as a test can write what looks like a result: tests
//!   passed only if it ended with 0 and none was read as failed. A test program that ended early is
//!   said also then: `cargo` takes one whose test calls `exit(0)` as passed. A run in which no test ran is said
//!   as such, and one that failed with no failure read is said as any command's.

use oso_core::editor::{RunPlace, RunSeverity};

use super::End;
use super::results::Results;

/// The most characters of a test's name that are said.
const MAX_NAME_SAID: usize = 60;

/// How the tests of a run that ended as `end` did, or `None` where what was read does not tell it.
pub(super) fn tested(results: &Results, end: &End) -> Option<String> {
    let only = results.only.as_deref().map(cut);
    let failed = results.failed > 0 || results.early > 0;
    let bad_end = matches!(end, End::Code(code) if *code != 0) || matches!(end, End::Signal(_));
    if let (Some(other), End::Code(_)) = (&results.instead, end) {
        return Some(format!(
            "Not the test asked for: {} ran in its place",
            cut(other)
        ));
    }
    match end {
        End::Code(code) if results.none == Some(*code) && results.none_ran() => {
            Some("No test ran".to_owned())
        }
        _ if failed && (bad_end || is_no_good(results, end)) => {
            Some(match (only, results.failures.as_slice()) {
                (Some(only), _) if results.early + results.unbuilt == 0 => format!("{only} failed"),
                (None, [program]) if results.failed + results.passed + results.unbuilt == 0 => {
                    format!("{} ended early", cut(&program.name))
                }
                _ => counts(results),
            })
        }
        End::Code(0) if failed || results.unbuilt > 0 => None,
        End::Code(0) if results.none_ran() => Some(match results.ignored {
            0 if results.quiet => "The tests passed, and told no counts".to_owned(),
            0 => "No test ran".to_owned(),
            ignored => format!("No test ran: {ignored} ignored"),
        }),
        End::Code(0) => Some(match only {
            Some(only) => format!("{only} passed"),
            None => counts(results),
        }),
        _ => None,
    }
}

/// Whether a run that ended with 0 is no good one: a test program in it ended early, or the tool itself says
/// so, as `flutter` does when it is asked to end.
pub(super) fn is_no_good(results: &Results, end: &End) -> bool {
    matches!(end, End::Code(0)) && (results.early > 0 || results.no_good)
}

/// `2 failed, 1 program ended early, 14 passed, 1 ignored`, without those of which there are none.
fn counts(results: &Results) -> String {
    let early = if results.early == 1 {
        "program ended early"
    } else {
        "programs ended early"
    };
    let of = [
        (results.failed, "failed"),
        (results.early, early),
        (results.unbuilt, "not built"),
        (results.passed, "passed"),
        (results.ignored, "ignored"),
    ];
    let said: Vec<String> = (of.iter())
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
    said.join(", ") + &files_ran(results)
}

/// `; 3 files ran`, where one was asked for: the counts are not that one's alone.
pub(super) fn files_ran(results: &Results) -> String {
    match results.files {
        0 => String::new(),
        files => format!("; {files} files ran"),
    }
}

/// `name`, or its end where it is long: that is the test's own name, after its modules.
fn cut(name: &str) -> String {
    let count = name.chars().count();
    if count <= MAX_NAME_SAID {
        return name.to_owned();
    }
    let end: String = name.chars().skip(count - MAX_NAME_SAID + 1).collect();
    format!("\u{2026}{end}")
}

/// The errors among `places`, by their numbers there, each the places it may be gone to at, the
/// best first: the calls that led to one failure, from the one that failed.
pub(super) fn failures(places: &[RunPlace]) -> Vec<Vec<usize>> {
    let mut failures: Vec<Vec<usize>> = Vec::new();
    let mut of = None;
    for (index, place) in places.iter().enumerate() {
        if place.severity != RunSeverity::Error {
            continue;
        }
        match failures.last_mut() {
            Some(calls) if place.trace.is_some() && place.trace == of => {
                if place.trace.is_some_and(|trace| trace.last) {
                    calls.insert(0, index);
                } else {
                    calls.push(index);
                }
            }
            _ => failures.push(vec![index]),
        }
        of = place.trace;
    }
    failures
}

/// How many errors and warnings a run named, as the echo area says after how it ended.
pub(super) fn counted(places: &[RunPlace]) -> String {
    let of = |severity, one: &str| {
        let count = match severity {
            RunSeverity::Error => failures(places).len(),
            _ => places.iter().filter(|p| p.severity == severity).count(),
        };
        match count {
            0 => None,
            1 => Some(format!("1 {one}")),
            count => Some(format!("{count} {one}s")),
        }
    };
    let said = [
        of(RunSeverity::Error, "error"),
        of(RunSeverity::Warning, "warning"),
    ];
    let said: Vec<String> = said.into_iter().flatten().collect();
    if said.is_empty() {
        return String::new();
    }
    format!(" {}", said.join(", "))
}

/// Whether the line that says `end` may go by itself, as a notice: one that says no failure, or
/// one that a header keeps in view. A run that could not start or be read is in no header.
pub(super) fn is_notice(end: &End) -> bool {
    match end {
        End::Code(_) | End::Signal(_) | End::Stopped => true,
        End::Cut | End::Failed(_) => false,
    }
}

#[cfg(test)]
mod tests;
