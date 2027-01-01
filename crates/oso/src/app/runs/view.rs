//! The text of the view of the tests that failed in a run (ADR 0361, step 4e).
//!
//! Must not depend on: the editor's state, threads or processes; these are rules over what was read.
//!
//! - It says the command, how the tests did, and of each that failed its name, its place and why, the
//!   first [`MAX_LINES`] lines of what it wrote. A test program that ended early is among them.
//! - A test's place is one that the run's output named too, so that `next-error` and the view go to
//!   the same line. One whose place is not among those has none to go to.

use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;

use oso_core::editor::{RunFailure, RunPlace, RunView};
use oso_core::syntax::Highlight;

use super::results::{Failure, Results, is_from_the_top};

/// The most lines shown of what a test wrote.
const MAX_LINES: usize = 8;
/// The most characters shown of one of them.
const MAX_WIDTH: usize = 400;
/// Its last line.
pub(super) const KEYS: &str = "n p next, RET go there, o whole output";

/// A view being written.
#[derive(Default)]
struct Text {
    text: String,
    marks: Vec<(Range<usize>, Highlight)>,
}

impl Text {
    fn add(&mut self, text: &str, face: Highlight) {
        let start = self.text.len();
        self.text.push_str(text);
        self.marks.push((start..self.text.len(), face));
    }
}

/// The view of a run of `command` that took `took`: `results`, and the places it named.
pub(super) fn view(
    command: &str,
    results: &Results,
    took: Duration,
    places: &[RunPlace],
) -> RunView {
    let mut out = Text::default();
    out.add(command.trim_end(), Highlight::GitDetail);
    out.text.push('\n');
    counts(&mut out, results);
    let seconds = took.as_secs();
    let took = format!("{}:{:02}", seconds / 60, seconds % 60);
    out.add(&took, Highlight::GitDetail);
    out.text.push('\n');

    let numbers = numbers(places);
    let mut failures = Vec::with_capacity(results.failures.len());
    for failure in &results.failures {
        out.text.push('\n');
        failures.push(RunFailure {
            start: out.text.len(),
            place: number(failure, &numbers),
            line: failure.line.clone(),
        });
        one(&mut out, failure);
    }
    let more = (results.failed + results.early).saturating_sub(failures.len());
    if !failures.is_empty() {
        out.text.push('\n');
        if more > 0 {
            let more = format!("{more} more are in the whole output");
            out.add(&more, Highlight::UsageWarning);
            out.text.push('\n');
        }
        out.add(KEYS, Highlight::GitDetail);
        out.text.push('\n');
    }
    RunView {
        text: out.text,
        marks: out.marks,
        failures,
    }
}

/// `✗ 2 failed  14 passed  1 ignored  `, without those of which there are none.
fn counts(out: &mut Text, results: &Results) {
    let bad = results.failed + results.early + results.unbuilt > 0;
    let untold = results.quiet && results.ignored == 0;
    if results.none_ran() && !bad && untold {
        out.add("✓ passed, with no counts told", Highlight::JejejeAc);
        out.text.push_str("  ");
    } else if results.none_ran() && !bad {
        out.add("No test ran", Highlight::UsageWarning);
        out.text.push_str("  ");
    } else if bad {
        out.add("✗ ", Highlight::SessionFailed);
    } else {
        out.add("✓ ", Highlight::JejejeAc);
    }
    let early = if results.early == 1 {
        "program ended early"
    } else {
        "programs ended early"
    };
    for (count, what, face) in [
        (results.failed, "failed", Highlight::SessionFailed),
        (results.early, early, Highlight::SessionFailed),
        (results.unbuilt, "not built", Highlight::SessionFailed),
        (results.passed, "passed", Highlight::JejejeAc),
        (results.ignored, "ignored", Highlight::GitDetail),
    ] {
        if count > 0 {
            out.add(&format!("{count} {what}"), face);
            out.text.push_str("  ");
        }
    }
    if results.files > 0 {
        out.add(
            &format!("{} files ran", results.files),
            Highlight::UsageWarning,
        );
        out.text.push_str("  ");
    }
}

/// `✗ a::adds  src/a.rs:5` and why it failed.
fn one(out: &mut Text, failure: &Failure) {
    out.add("✗ ", Highlight::SessionFailed);
    out.add(&failure.name, Highlight::Strong);
    if failure.early {
        out.text.push_str("  ");
        out.add("ended early", Highlight::UsageWarning);
    }
    if let Some((path, line, _)) = &failure.place {
        out.text.push_str("  ");
        out.add(&format!("{path}:{line}"), Highlight::RunPlace);
    } else if !failure.of.is_empty() {
        out.text.push_str("  ");
        out.add(&format!("in {}", failure.of), Highlight::GitDetail);
    }
    out.text.push('\n');
    // Go sets what a test wrote in from the left already.
    let indent = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let lines = || failure.message.lines();
    let least = lines().filter(|line| !line.trim().is_empty()).map(indent);
    let least = least.min().unwrap_or(0);
    let mut lines = lines().map(|line| line.get(least..).unwrap_or_default());
    for line in lines.by_ref().take(MAX_LINES) {
        if !line.is_empty() {
            out.text.push_str("    ");
            out.text.extend(line.chars().take(MAX_WIDTH));
        }
        out.text.push('\n');
    }
    let more = lines.count();
    if more > 0 {
        let lines = if more == 1 { "line" } else { "lines" };
        out.text.push_str("    ");
        let more = format!("\u{2026} {more} more {lines}: o");
        out.add(&more, Highlight::GitDetail);
        out.text.push('\n');
    }
}

/// The first of `places` at each path and line.
fn numbers(places: &[RunPlace]) -> HashMap<(String, usize), usize> {
    let mut numbers = HashMap::with_capacity(places.len());
    for (number, place) in places.iter().enumerate() {
        let path = match &place.directory {
            Some(directory) if !is_from_the_top(&place.path) => {
                format!("{directory}/{}", place.path)
            }
            _ => place.path.clone(),
        };
        numbers.entry((path, place.line)).or_insert(number);
    }
    numbers
}

fn number(failure: &Failure, numbers: &HashMap<(String, usize), usize>) -> Option<usize> {
    let (path, line, _) = failure.place.as_ref()?;
    let path = failure.written.as_ref().unwrap_or(path);
    numbers.get(&(path.clone(), *line)).copied()
}

#[cfg(test)]
mod tests;
