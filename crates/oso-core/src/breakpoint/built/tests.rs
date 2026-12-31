//! Tests of lines between the text a program was built from and the text now.
//!
//! Must not depend on: `buffer`, `editor` or `window`.

use proptest::prelude::*;

use super::*;
use crate::breakpoint::tests::{edited, edits, from_itself, marked, placed, text};

#[test]
fn of_two_lines_that_came_to_one_neither_is_known_to_be_it_in_the_text_built() {
    let (old, new) = ("a\nq\nq\nz\n", "b\nq\nz\n");
    let mut built = Built::new(Rope::from(old));
    let mut trail = Trail::new(old.len());
    trail.push(&[Splice {
        start: 0,
        old_len: 6,
        new_len: 4,
    }]);
    assert!(built.push(&trail));
    let now = Rope::from(new);
    assert_eq!(
        [1, 2].map(|row| built.lines_now(&[row], &now)[0].there),
        [false, false]
    );
    assert!(!built.lines_then(&[1], &now)[0].there);
    assert_eq!(
        built.lines_then(&[2], &now)[0],
        LineAt {
            row: 3,
            there: true
        }
    );
}

#[test]
fn past_the_limit_of_what_is_read_no_line_is_said_to_be_known() {
    let old: String = (0..30_000).map(|row| format!("line {row}\n")).collect();
    let now = Rope::from(&format!("new\n{old}")[..]);
    let mut built = Built::new(Rope::from(&old[..]));
    let mut trail = Trail::new(old.len());
    trail.push(&[Splice {
        start: 0,
        old_len: old.len(),
        new_len: now.len(),
    }]);
    assert!(built.push(&trail));
    let rows: Vec<usize> = (0..75).map(|index| index * 400 + 1).collect();
    let at = built.lines_then(&rows, &now);
    let known = at.iter().filter(|at| at.there).count();
    assert!((23..=25).contains(&known), "{known}");
    assert!(
        at[..known]
            .iter()
            .zip(&rows)
            .all(|(at, row)| at.there && at.row == row - 1)
    );
    assert!(
        built.lines_then(&rows[74..], &now)[0].there,
        "alone it is found"
    );
}

#[test]
#[ignore = "a timing to read, run by hand in release"]
#[expect(clippy::disallowed_macros, reason = "the measure prints its timings")]
fn a_thousand_lines_at_worst() {
    use std::time::Instant;
    // Texts of at most the 8 MiB that is kept: 4,095 edits apart, then one part replaced that holds
    // all the breakpoints.
    for (name, pad, gap) in [("near", 0, 1), ("apart", 0, 400), ("long", 900, 8)] {
        let pad = "x".repeat(pad);
        let head = "head\n".repeat(4095);
        let part: String = (0..1000 * gap + 1)
            .map(|row| format!("line {row} {pad}\n"))
            .collect();
        let old = format!("{head}{part}");
        let mut splices: Vec<Splice> = (0..4095)
            .map(|row| Splice {
                start: row * 5,
                old_len: 1,
                new_len: 1,
            })
            .collect();
        splices.push(Splice {
            start: head.len(),
            old_len: part.len(),
            new_len: part.len() + 4,
        });
        let now = Rope::from(&format!("{head}new\n{part}")[..]);
        let mut trail = Trail::new(old.len());
        trail.push(&splices);
        let mut built = Built::new(Rope::from(&old[..]));
        assert!(built.push(&trail) && built.trail.len() == 4096);
        let rows: Vec<usize> = (0..1000).map(|index| 4096 + index * gap).collect();
        let mut times: Vec<_> = (0..9)
            .map(|_| {
                let start = Instant::now();
                std::hint::black_box(built.lines_then(&rows, &now));
                start.elapsed()
            })
            .collect();
        times.sort();
        let known = built
            .lines_then(&rows, &now)
            .iter()
            .filter(|at| at.there)
            .count();
        let start = Instant::now();
        std::hint::black_box(built.lines_then(&rows[..1], &now));
        let one = start.elapsed();
        let mut points = crate::breakpoint::Breakpoints {
            rows: rows.clone(),
            ..Default::default()
        };
        let start = Instant::now();
        points.follow(&built.trail, &now, &built.text);
        let follow = start.elapsed();
        eprintln!(
            "{name}: median {:?}, worst {:?}, {known} known, one alone {one:?}, follow {follow:?}",
            times[4], times[8]
        );
    }
}

proptest! {
    /// Through many batches, a line no edit came near is found both ways, whatever the rest did,
    /// and any other stays within the text.
    #[test]
    fn a_line_left_alone_is_found_from_the_text_built_and_back(
        old in text(),
        batches in prop::collection::vec(edits(), 1..6),
    ) {
        let built_text = Rope::from(&old[..]);
        let mut built = Built::new(built_text.clone());
        let mut bytes = from_itself(&old);
        for edits in &batches {
            let now = String::from_utf8(bytes.iter().map(|(byte, _)| *byte).collect()).unwrap();
            let edits = placed(edits, now.len());
            let (after, splices) = edited(&now, &edits);
            let mut trail = Trail::new(now.len());
            trail.push(&splices);
            prop_assert!(built.push(&trail));
            bytes = marked(&bytes, &edits);
            prop_assert_eq!(bytes.len(), after.len());
        }
        let now_text = String::from_utf8(bytes.iter().map(|(byte, _)| *byte).collect()).unwrap();
        let now = Rope::from(&now_text[..]);
        let all: Vec<usize> = (0..now.line_count()).collect();
        let together = built.lines_then(&all, &now);
        for (row, at) in all.iter().zip(&together) {
            prop_assert!(at.row < built_text.line_count());
            prop_assert_eq!(built.lines_then(&[*row], &now)[0], *at, "asked for alone");
        }
        for row in 0..built_text.line_count() {
            let at = built.lines_now(&[row], &now)[0];
            prop_assert!(at.row < now.line_count());
            // With the bytes on both sides of it, so that nothing touches it.
            let start = built_text.line_start(row).saturating_sub(1);
            let end = (built_text.line_end(row) + 1).min(old.len());
            let Some(first) = bytes.iter().position(|(_, from)| *from == Some(start)) else { continue };
            let whole = (start..end).enumerate().all(|(index, from)| {
                bytes.get(first + index).is_some_and(|(_, at)| *at == Some(from))
            });
            // Nor put in after the last line, which may be known by its end.
            let at_the_end = end < old.len() || first + (end - start) == bytes.len();
            if !whole || !at_the_end || start == end {
                continue;
            }
            let breaks = now_text[..first].matches('\n').count();
            let there = breaks + usize::from(built_text.line_start(row) > start);
            prop_assert_eq!(at, LineAt { row: there, there: true });
            prop_assert_eq!(built.lines_then(&[there], &now)[0], LineAt { row, there: true });
        }
    }
}
