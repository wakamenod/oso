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

/// Applies a change in each of `per` lines of each of `files` files of 2,000 lines, and prints
/// what each part took.
fn measure_applying(files: usize, per: usize) {
    let every = 2_000 / per;
    let text: String = (0..2_000)
        .map(|row| {
            let word = if row % every == 0 { "needle" } else { "other" };
            format!("    let {word} = {row};\n")
        })
        .collect();
    let paths: Vec<String> = (0..files)
        .map(|file| format!("src/f{file:03}.rs"))
        .collect();
    let all: Vec<(&str, &str)> = paths.iter().map(|path| (&**path, &*text)).collect();
    let (mut editor, ids) = super::applying::tests::listed(&all);
    let (list, buffer) = (editor.window().buffer(), editor.current().1);
    let rope = buffer.text();
    let edits: Vec<_> = (rope.lines().enumerate())
        .filter(|(_, text)| text.contains("let needle"))
        .map(|(line, _)| rope.line_start(line) + rope.line_len(line))
        .map(|end| edit(end..end, "x"))
        .collect();
    assert_eq!(edits.len(), files * per);
    editor.apply_edits(list, &edits).unwrap();

    let started = Instant::now();
    let apply = editor.results_to_apply().unwrap().unwrap();
    let ask = ms(started);
    let targets: Vec<ResultsTarget> = (apply.files().iter())
        .map(|file| {
            let buffer = editor.buffer(ids[file.file]).unwrap();
            ResultsTarget {
                buffer: ids[file.file],
                revision: buffer.revision(),
                text: buffer.text().clone(),
                stamp: None,
                files: vec![file.file],
            }
        })
        .collect();
    let started = Instant::now();
    let placed: Vec<PlacedFile> = targets.iter().map(|target| apply.place(target)).collect();
    let place = ms(started);
    assert!(editor.hold_results(&apply));
    let (mut most, mut sum) = (0.0_f64, 0.0);
    let (mut outcomes, mut changed) = (Vec::new(), Vec::new());
    for mut placed in placed {
        let started = Instant::now();
        let after = editor.apply_results_to(&mut placed);
        let took = ms(started);
        most = most.max(took);
        sum += took;
        outcomes.extend(placed.outcomes.iter().copied());
        let (revision, text) = after.unwrap();
        changed.push(ResultsChanged {
            placed,
            revision,
            text,
            unsaved: None,
        });
    }
    let started = Instant::now();
    let applied = apply.finish(&outcomes, &changed);
    let finish = ms(started);
    let started = Instant::now();
    editor.results_applied(&apply, applied);
    let taken = ms(started);
    eprintln!(
        "{files} files, {per} lines of each: UI: ask {ask:.3} ms, change one file {most:.3} ms at most, \
         all {sum:.1} ms, take in {taken:.3} ms; off it: place {place:.1} ms, finish {finish:.1} ms"
    );
    measure_taking_back(&mut editor);
}

/// Takes back what the list's apply changed, and prints what each part took.
fn measure_taking_back(editor: &mut Editor) {
    let list = editor.window().buffer();
    let started = Instant::now();
    let back = editor.results_to_take_back(list).unwrap();
    let placed = editor.judge_taking_back(&back);
    assert!(editor.hold_results_to_take_back(&back));
    let judge = ms(started);
    let (mut most, mut sum) = (0.0_f64, 0.0);
    let (mut outcomes, mut changed) = (Vec::new(), Vec::new());
    for mut placed in placed {
        let started = Instant::now();
        let after = editor.apply_results_to(&mut placed);
        let took = ms(started);
        most = most.max(took);
        sum += took;
        outcomes.extend(placed.outcomes.iter().copied());
        let (revision, text) = after.unwrap();
        changed.push(ResultsChanged {
            placed,
            revision,
            text,
            unsaved: None,
        });
    }
    let started = Instant::now();
    let applied = back.finish(&outcomes, &changed);
    let finish = ms(started);
    let started = Instant::now();
    editor.results_taken_back(&back, applied);
    let taken = ms(started);
    eprintln!(
        "  taken back: UI: judge {judge:.3} ms, one file {most:.3} ms at most, all {sum:.1} ms, \
         take in {taken:.3} ms; off it: finish {finish:.1} ms"
    );
}

#[test]
#[ignore = "a measure, not a check"]
fn applying_costs() {
    measure_applying(200, 1);
    measure_applying(200, 50);
    measure_applying(5, 2_000);
}

#[test]
#[ignore = "a measure, not a check"]
fn results_costs() {
    measure(1_000, 80);
    measure(10_000, 80);
    // The most text a list holds, in the longest lines shown whole.
    measure(MAX_RESULTS_TEXT / MAX_RESULT_LINE, MAX_RESULT_LINE);
}
