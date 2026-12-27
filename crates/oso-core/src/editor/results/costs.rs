//! Measures of a list of results (ADR 0368), ignored by default, for the ADR's limits: what the
//! host's thread spends building a page, and what the UI thread spends taking it in, moving over
//! it and searching again. Run in a release build on an idle machine:
//! `cargo test -p oso-core --release --lib results::costs -- --ignored --nocapture`.
//!
//! Must not depend on: `command` or `keymap`, threads or files; these run on the editor alone.

#![expect(clippy::disallowed_macros, reason = "the measures print their timings")]

use std::time::Instant;

use super::tests::{asked, page, search_for, searching};
use super::*;
use crate::editor::edit_tests::edit;
use crate::window::ViewSize;

fn ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

/// Lists `count` lines of `bytes` bytes, 20 a file, and prints what each part took.
fn measure(count: usize, bytes: usize) {
    let mut editor = searching("needle");
    editor.set_view_size(ViewSize::new(50, 200));
    editor.list_search_results().unwrap();
    let search = asked(&mut editor);
    let text = "let needle = 1; ".repeat(bytes.div_ceil(16));
    let text = &text.as_bytes()[..bytes];
    let lines = || {
        (0..count)
            .map(|index| {
                let path = format!("src/module_{}/file.rs", index / 20);
                ResultLine::new(path.into(), index % 20 + 1, text, 4..10, false)
            })
            .collect()
    };
    let (first, second, third) = (lines(), lines(), lines());
    let started = Instant::now();
    let built = page(&search, first);
    let build = ms(started);
    let started = Instant::now();
    editor.results_found(search.buffer, search.generation, built);
    let take = ms(started);
    let started = Instant::now();
    editor.move_by_result_files(1).unwrap();
    let step = ms(started);
    editor.search_results_again().unwrap();
    let again = asked(&mut editor);
    let built = page(&again, second);
    let started = Instant::now();
    editor.results_found(again.buffer, again.generation, built);
    let retake = ms(started);
    // `M-s o` again, over the full list.
    search_for(&mut editor, "needle");
    let started = Instant::now();
    editor.list_search_results().unwrap();
    let relist = ms(started);
    let last = asked(&mut editor);
    let built = page(&last, third);
    editor.results_found(last.buffer, last.generation, built);
    // Its lines edited: begun, each line changed by one edit of them all, one more letter typed, and
    // all given back.
    let started = Instant::now();
    editor.edit_results().unwrap();
    let begin = ms(started);
    let (_, buffer) = editor.current();
    let ends: Vec<usize> = (0..=buffer.text().max_point().row)
        .filter(|line| buffer.text().line_len(*line) >= bytes)
        .map(|line| buffer.text().line_start(line) + buffer.text().line_len(line))
        .collect();
    let edits: Vec<_> = ends.iter().map(|&end| edit(end..end, "x")).collect();
    let started = Instant::now();
    editor.apply_edits(last.buffer, &edits).unwrap();
    let all = ms(started);
    let started = Instant::now();
    editor
        .apply_edits(last.buffer, &[edit(ends[0]..ends[0], "y")])
        .unwrap();
    let typed = ms(started);
    let started = Instant::now();
    assert_eq!(editor.give_back_results(GiveBack::All), Ok(count));
    let given = ms(started);
    editor.undo().unwrap();
    let started = Instant::now();
    editor.leave_results_editing().unwrap();
    let left = ms(started);
    eprintln!(
        "  edited: begin {begin:.3} ms, change all {all:.3} ms, a letter {typed:.3} ms, give all back {given:.3} ms, \
         leave {left:.3} ms"
    );
    eprintln!(
        "{count} lines of {bytes} B: build {build:.1} ms; UI: take in {take:.3} ms, \
         next file {step:.3} ms, take in again {retake:.3} ms, \
         list again {relist:.3} ms"
    );
}

#[test]
#[ignore = "a measure, not a check"]
fn results_costs() {
    measure(1_000, 80);
    measure(10_000, 80);
    // The most text a list holds, in the longest lines shown whole.
    measure(MAX_RESULTS_TEXT / MAX_RESULT_LINE, MAX_RESULT_LINE);
}
