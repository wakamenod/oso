//! The lines a list shows: every row reachable, the chosen one always on a line of its own, and
//! the hidden ones counted.
//!
//! Must not depend on: the app or CEF; counts in, lines out.

use super::Line::{Above, Below, Heading, Row};
use super::{Line, Screen};

/// The rows of `lines`.
fn rows(lines: &[Line]) -> Vec<usize> {
    lines.iter().filter_map(|line| line.row()).collect()
}

/// Groups of 3 rows.
fn threes(at: usize) -> bool {
    at.is_multiple_of(3)
}

#[test]
fn a_list_that_fits_has_no_more_lines() {
    assert_eq!(Screen::new(3, 4).lines(0), [Row(0), Row(1), Row(2)]);
    assert_eq!(Screen::new(4, 4).lines(0), [Row(0), Row(1), Row(2), Row(3)]);
    assert_eq!(Screen::new(0, 4).lines(0), []);
}

#[test]
fn hidden_rows_are_counted_on_the_first_and_the_last_line() {
    let screen = Screen::new(10, 5);
    assert_eq!(screen.lines(0), [Row(0), Row(1), Row(2), Row(3), Below(6)]);
    assert_eq!(
        screen.lines(3),
        [Above(3), Row(3), Row(4), Row(5), Below(4)]
    );
    assert_eq!(screen.lines(6), [Above(6), Row(6), Row(7), Row(8), Row(9)]);
    assert_eq!(Above(8).more().unwrap(), "↑ 8 more rows");
    assert_eq!(Below(1).more().unwrap(), "↓ 1 more row");
    assert_eq!(Row(1).more(), None);
}

#[test]
fn a_heading_comes_with_its_row_and_again_at_the_top() {
    let screen = Screen::new(9, 6).grouped(&threes);
    assert_eq!(
        screen.lines(0),
        [Heading(0), Row(0), Row(1), Row(2), Below(6)],
        "no heading with no row of its own after it"
    );
    assert_eq!(
        screen.lines(4),
        [Above(4), Heading(4), Row(4), Row(5), Below(3)]
    );
}

#[test]
fn a_short_float_shows_rows_alone() {
    let screen = Screen::new(9, 3).grouped(&threes);
    assert_eq!(screen.lines(2), [Row(2), Row(3), Row(4)]);
    assert_eq!(Screen::new(9, 0).lines(2), [Row(2)]);
}

#[test]
fn a_screen_forward_and_back_miss_no_row() {
    let screen = Screen::new(10, 5);
    assert_eq!(screen.turned(0, true), (4, 4));
    assert_eq!(rows(&screen.lines(4)), [4, 5, 6]);
    // The last rows fill the float, and the first row not seen yet is chosen.
    assert_eq!(screen.turned(4, true), (6, 7));
    assert_eq!(screen.turned(6, true), (6, 9), "at the end, the last row");
    assert_eq!(screen.turned(6, false), (3, 3));
    assert_eq!(rows(&screen.lines(3)), [3, 4, 5]);
    assert_eq!(screen.turned(3, false), (0, 0));
    assert_eq!(screen.turned(0, false), (0, 0));
}

/// Every size: whatever `top` was, the chosen row has a line, the lines fit, the rows are one
/// run, the "more" lines count the rest, and no line is free while a row could take it.
#[test]
fn the_chosen_row_always_shows_and_the_counts_add_up() {
    for count in 1..40 {
        for height in 1..12 {
            for grouped in [false, true] {
                let mut screen = Screen::new(count, height);
                if grouped {
                    screen = screen.grouped(&threes);
                }
                for top in 0..count {
                    for chosen in 0..count {
                        let at = (count, height, grouped, top, chosen);
                        let settled = screen.settled(top, chosen);
                        let lines = screen.lines(settled);
                        let shown = rows(&lines);
                        assert!(shown.contains(&chosen), "{at:?}: {lines:?}");
                        assert!(lines.len() <= height, "{at:?}: {lines:?}");
                        assert!(shown.windows(2).all(|two| two[1] == two[0] + 1));
                        let hidden: usize = (lines.iter())
                            .map(|line| match line {
                                Above(count) | Below(count) => *count,
                                _ => 0,
                            })
                            .sum();
                        if height >= super::LEAST {
                            assert_eq!(shown.len() + hidden, count, "{at:?}: {lines:?}");
                            assert!(!lines.contains(&Above(1)) || grouped, "{at:?}: {lines:?}");
                        }
                        // Settled once, it stays: nothing moves until a key does.
                        assert_eq!(screen.settled(settled, chosen), settled, "{at:?}");
                    }
                }
            }
        }
    }
}

/// `C-v` from the top to the end, and `M-v` back, each choose a row that shows, and between them
/// show every row.
#[test]
fn turning_from_one_end_to_the_other_shows_every_row() {
    for count in 1..60 {
        for height in 1..12 {
            let screen = Screen::new(count, height).grouped(&threes);
            for forward in [true, false] {
                let mut top = if forward {
                    0
                } else {
                    screen.settled(0, count - 1)
                };
                let mut seen = rows(&screen.lines(top));
                for _ in 0..=count {
                    let (to, chosen) = screen.turned(top, forward);
                    assert!(rows(&screen.lines(to)).contains(&chosen));
                    seen.extend(rows(&screen.lines(to)));
                    top = to;
                }
                seen.sort_unstable();
                seen.dedup();
                assert_eq!(seen.len(), count, "{count} rows in {height}, {forward}");
            }
        }
    }
}
