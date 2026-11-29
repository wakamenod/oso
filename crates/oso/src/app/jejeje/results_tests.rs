//! The tests of reading what `je test` writes (ADR 0191): lines, cleaning, paints and the
//! summary.
//!
//! Must not depend on: processes or the editor.

use super::{Chunk, Lines, MAX_SHOWN, Paint, Tally, without_colours};

/// The text of `chunk` cut by its runs, each with its paint.
fn runs(chunk: &Chunk) -> Vec<(&str, Option<Paint>)> {
    let mut at = 0;
    (chunk.runs.iter())
        .map(|&(len, paint)| {
            at += len;
            (&chunk.text[at - len..at], paint)
        })
        .collect()
}

#[test]
fn colours_go_and_other_escapes_are_written_out() {
    assert_eq!(without_colours("\u{1b}[32;1mAC\u{1b}[0m"), "AC");
    assert_eq!(without_colours("\u{1b}[mx\u{1b}[38:5:1my"), "xy");
    // Not an SGR: kept, for `printable` to write out.
    assert_eq!(without_colours("\u{1b}[2Jx\u{1b}"), "\u{1b}[2Jx\u{1b}");
    let mut lines = Lines::default();
    let chunk = lines.feed("\u{1b}[31mbad\u{1b}[2J\u{202e}\r\n".as_bytes());
    assert_eq!(chunk.text, "bad\\u{1b}[2J\\u{202e}\n");
}

#[test]
fn only_whole_lines_are_given_until_the_end() {
    let mut lines = Lines::default();
    assert!(lines.feed(b"sample-1: A").is_empty());
    let chunk = lines.feed(b"C (3ms)\nsample-2");
    assert_eq!(chunk.text, "sample-1: AC (3ms)\n");
    let chunk = lines.finish();
    assert_eq!(chunk.text, "sample-2\n");
    assert!(lines.finish().is_empty());
}

#[test]
fn verdicts_labels_and_summaries_are_painted() {
    let mut lines = Lines::default();
    let chunk = lines.feed(
        "sample-1: \u{1b}[32;1mAC\u{1b}[0m (3ms)\n\
         sample-2: WA (4ms)\n  Input :\n    1 2\n  Expected :\n  Actual :\n\
         sample-3: TLE (>2000ms)\nsample-4: RE (1ms)\nsample-5: SKIP (no .out file)\n\
         x: ACE\n\n1 / 5 passed\n"
            .as_bytes(),
    );
    assert_eq!(
        runs(&chunk),
        [
            ("sample-1: ", None),
            ("AC", Some(Paint::JejejeAc)),
            (" (3ms)\nsample-2: ", None),
            ("WA", Some(Paint::JejejeWa)),
            (" (4ms)\n  ", None),
            ("Input :", Some(Paint::JejejeDetail)),
            ("\n    1 2\n  ", None),
            ("Expected :", Some(Paint::JejejeDetail)),
            ("\n  ", None),
            ("Actual :", Some(Paint::JejejeDetail)),
            ("\nsample-3: ", None),
            ("TLE", Some(Paint::JejejeTle)),
            (" (>2000ms)\nsample-4: ", None),
            ("RE", Some(Paint::JejejeRe)),
            (" (1ms)\nsample-5: ", None),
            ("SKIP", Some(Paint::JejejeSkip)),
            (" (no .out file)\nx: ACE\n\n", None),
            ("1 / 5 passed", Some(Paint::JejejeWa)),
            ("\n", None),
        ]
    );
    assert_eq!(
        lines.tally(),
        Tally {
            accepted: 1,
            failed: 3,
            skipped: 1,
            said: Some((1, 5)),
        }
    );
    assert_eq!(lines.tally().summary(), "1 / 5 passed");
}

#[test]
fn the_summary_says_what_the_run_told() {
    let mut lines = Lines::default();
    let chunk = lines.feed(b"All 3 tests passed!\n");
    assert_eq!(
        runs(&chunk),
        [("All 3 tests passed!", Some(Paint::JejejeAc)), ("\n", None)]
    );
    assert_eq!(lines.tally().summary(), "✓ All 3 tests passed!");
    let mut lines = Lines::default();
    lines.feed(b"a: AC (1ms)\nb: RE (1ms)\n");
    assert_eq!(lines.tally().summary(), "1 AC, 1 failed, 0 skipped");
    assert_eq!(Lines::default().tally().summary(), "je test complete");
}

#[test]
fn a_long_line_is_cut_as_it_comes() {
    let mut lines = Lines::default();
    let long = vec![b'x'; 100_000];
    assert!(lines.feed(&long).is_empty());
    let chunk = lines.feed(b"yyy\nnext\n");
    let (first, rest) = chunk.text.split_once('\n').unwrap();
    assert!(first.ends_with('…'), "{}", first.len());
    assert!(first.chars().count() <= 2001);
    assert_eq!(rest, "next\n");
}

#[test]
fn past_a_mib_nothing_more_is_shown_but_the_summary_is_read() {
    let mut lines = Lines::default();
    let line = format!("{}\n", "z".repeat(1023));
    let mut shown = 0;
    let mut cut = 0;
    for _ in 0..(MAX_SHOWN / 1024 + 10) {
        let chunk = lines.feed(line.as_bytes());
        shown += chunk.text.len();
        cut += usize::from(chunk.text.contains("[output cut at 1 MiB]"));
    }
    let after = lines.feed(b"All 9 tests passed!\n");
    assert!(after.is_empty());
    assert!(shown <= MAX_SHOWN + 64, "{shown}");
    assert_eq!(cut, 1);
    assert!(lines.was_cut());
    assert_eq!(lines.tally().summary(), "✓ All 9 tests passed!");
}

#[test]
fn the_cap_counts_what_shows_escapes_written_out_included() {
    let mut lines = Lines::default();
    let line = format!("{}\n", "\u{1b}".repeat(333));
    let mut shown = 0;
    for _ in 0..(MAX_SHOWN / line.len() + 10) {
        shown += lines.feed(line.as_bytes()).text.len();
    }
    assert!(shown <= MAX_SHOWN + 64, "{shown}");
    // What is left of a run's room goes to its next lines.
    let mut next = Lines::new(lines.room());
    assert_eq!(next.room(), 0);
    assert!(next.feed(b"je test --command x\n").is_empty() || next.room() == 0);
}

#[test]
fn a_chunk_s_front_is_taken_at_a_line_break_with_its_runs() {
    let mut lines = Lines::default();
    let mut chunk = lines.feed(b"a: AC (1ms)\nb: WA (2ms)\nc: AC (3ms)\n");
    let front = chunk.split_front(20);
    assert_eq!(front.text, "a: AC (1ms)\n");
    assert_eq!(
        runs(&front),
        [
            ("a: ", None),
            ("AC", Some(Paint::JejejeAc)),
            (" (1ms)\n", None)
        ]
    );
    assert_eq!(chunk.text, "b: WA (2ms)\nc: AC (3ms)\n");
    assert_eq!(runs(&chunk)[1], ("WA", Some(Paint::JejejeWa)));
    let covered: usize = chunk.runs.iter().map(|(len, _)| len).sum();
    assert_eq!(covered, chunk.text.len());
    // With no line break in reach, at a character's start.
    let mut long = Lines::default().feed("éééé\n".as_bytes());
    let front = long.split_front(3);
    assert_eq!(front.text, "é");
    assert_eq!(long.text, "ééé\n");
    let all = long.split_front(100);
    assert_eq!(all.text, "ééé\n");
    assert!(long.is_empty());
}
