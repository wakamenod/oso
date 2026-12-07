//! Tests of where a PDF search's matches are (ADR 0231, step 6b): matches by the regex a find
//! in a page compiles to, their areas one a line, characters drawn nowhere left out, and the
//! nearest match either way.
//!
//! Must not depend on: the host or the viewer; the page's text and boxes are made here.

use oso_core::editor::PageFind;
use oso_view::message::{CharBox, PageText};

use super::{Found, from_match, matches, nearest};

/// A page whose text is `lines`, each line's characters 1/100 of the page wide and 1/20 high,
/// the line `n` at a height of `n / 10`, with a line break drawn nowhere between lines.
fn page(lines: &[&str]) -> PageText {
    let mut page = PageText::default();
    for (row, line) in lines.iter().enumerate() {
        if row > 0 {
            page.text.push('\n');
            page.boxes.push(CharBox::default());
        }
        let top = row as f64 / 10.0;
        for (column, c) in line.chars().enumerate() {
            let left = column as f64 / 100.0;
            page.text.push(c);
            page.boxes
                .push(CharBox::from_fractions(left, top, left + 0.01, top + 0.05));
        }
    }
    page
}

fn regex(string: &str) -> regex::Regex {
    PageFind {
        strings: vec![string.into()],
        ignore_case: true,
    }
    .regex()
    .unwrap()
}

/// Each match's first area's left and top, to two places, in hundredths.
fn starts(found: &[Found]) -> Vec<(u32, u32)> {
    let hundredths = |fraction: f32| (fraction * 100.0).round() as u32;
    found
        .iter()
        .map(|found| (hundredths(found.start()[0]), hundredths(found.start()[1])))
        .collect()
}

#[test]
fn a_match_covers_its_characters_one_area_a_line() {
    let page = page(&["the word and", "a long word", "words"]);
    let found = matches(&regex("word"), &page);
    assert_eq!(starts(&found), [(4, 0), (7, 10), (0, 20)]);
    let area = found[0].areas[0];
    assert!((area[2] - 0.08).abs() < 1e-3 && (area[3] - 0.05).abs() < 1e-3);
    // Across a line break, drawn nowhere: two areas, one a line.
    let across = matches(&regex("and a"), &page);
    assert_eq!(across.len(), 1);
    assert_eq!(across[0].areas.len(), 2);
    assert_eq!(starts(&across), [(9, 0)]);
    assert!(
        (across[0].areas[1][0]).abs() < 1e-3,
        "the second line from its start"
    );
}

#[test]
fn a_match_of_only_what_is_drawn_nowhere_is_left_out() {
    let page = page(&["one", "two"]);
    let regex = regex::Regex::new("\n").unwrap();
    assert!(matches(&regex, &page).is_empty());
}

#[test]
fn the_nearest_is_the_first_at_or_after_a_point_or_the_last_at_or_before_it() {
    let page = page(&["ab ab", "ab", "ab"]);
    let found = matches(&regex("ab"), &page);
    assert_eq!(found.len(), 4);
    // From the top left: the first; from the view's top a little down: the second line's.
    assert_eq!(nearest(&found, (0.0, 0.0), false), Some(0));
    assert_eq!(nearest(&found, (0.0, 0.07), false), Some(2));
    // On the first line, right of the first match: the second.
    assert_eq!(nearest(&found, (0.02, 0.0), false), Some(1));
    // From the bottom right: the last; from above the last line: the second line's.
    assert_eq!(nearest(&found, (1.0, 1.0), true), Some(3));
    assert_eq!(nearest(&found, (1.0, 0.18), true), Some(2));
    assert_eq!(nearest(&found, (0.0, 0.0), true), None);
    assert_eq!(nearest(&found, (0.0, 0.5), false), None);
    // From a match, either way, the same match.
    for (at, each) in found.iter().enumerate() {
        assert_eq!(nearest(&found, from_match(each, false), false), Some(at));
        assert_eq!(nearest(&found, from_match(each, true), true), Some(at));
    }
}
