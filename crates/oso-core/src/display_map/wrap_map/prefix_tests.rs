//! The tests of rows laid out after their lines' prefixes, Org's virtual indentation
//! (ADR 0237): a line's first row holds its width less its first prefix, each row it goes on in
//! its width less its rest prefix, neither more than half a row; and an edit of a heading's
//! stars lays out every line up to the next heading again.
//!
//! Must not depend on: windows or the renderer.

use proptest::prelude::*;

use super::WrapSnapshot;
use crate::display_map::{DisplayMap, DisplayPoint, DisplaySnapshot, PrefixRule, TabWidth};
use crate::rope::Rope;
use crate::sum_tree::Bias;

fn org_map(rope: &Rope) -> DisplayMap {
    let mut map = DisplayMap::new(rope, TabWidth::new(8));
    map.set_prefix_rule(rope, PrefixRule::Org);
    map
}

/// The cells before row `index`'s text: its line's first prefix on its first row, its rest
/// prefix on the others.
fn prefix_of(wrap: &WrapSnapshot, display: &DisplaySnapshot, index: usize) -> usize {
    let row = wrap.row(display, index);
    let prefix = wrap.prefix(display, row.line);
    match row.column {
        0 => prefix.first,
        _ => prefix.rest,
    }
}

/// Each row of `text`, a window `columns` wide drawing it: its prefix, then its text.
fn drawn(text: &str, columns: usize) -> Vec<String> {
    let rope = Rope::from(text);
    let display = org_map(&rope).snapshot();
    let wrap = WrapSnapshot::new(&display, columns);
    (0..wrap.row_count())
        .map(|index| {
            let row = wrap.row(&display, index);
            let shown = text[row.start..row.end].trim_end_matches('\n');
            format!("{}{shown}", " ".repeat(prefix_of(&wrap, &display, index)))
        })
        .collect()
}

/// Where each row starts.
fn starts(wrap: &WrapSnapshot, display: &DisplaySnapshot) -> Vec<usize> {
    (0..wrap.row_count())
        .map(|row| wrap.row(display, row).start)
        .collect()
}

#[test]
fn rows_wrap_after_their_lines_prefixes() {
    let text = "* one two three four\nbody of one goes on\n** sub heading words\n- item text wraps here\nplain\n";
    assert_eq!(
        drawn(text, 17),
        [
            "* one two three ",
            "  four",
            "  body of one ",
            "  goes on",
            " ** sub heading ",
            "    words",
            "    - item text ",
            "      wraps here",
            "    plain",
            "",
        ]
    );
}

#[test]
fn a_prefix_takes_at_most_half_a_row() {
    let text = format!("{} deep\n{}\n", "*".repeat(30), "word ".repeat(20));
    let rope = Rope::from(text.as_str());
    let display = org_map(&rope).snapshot();
    let wrap = WrapSnapshot::new(&display, 21);
    for index in 0..wrap.row_count() {
        assert!(prefix_of(&wrap, &display, index) <= 10, "row {index}");
    }
}

#[test]
fn a_heading_whose_stars_change_lays_out_its_section_again() {
    let body = "word and more ".repeat(6);
    let text = format!("* head\n{body}\n- {body}\n** next\n{body}\n");
    for (start, end, insert) in [(0, 0, "*"), (0, 1, ""), (0, 2, ""), (7, 7, "* x\n")] {
        let mut rope = Rope::from(text.as_str());
        let mut map = org_map(&rope);
        let before = map.snapshot();
        let wrap = WrapSnapshot::new(&before, 30);
        let edit = rope.replace(start..end, insert);
        map.sync(&rope, &edit);
        let after = map.snapshot();
        let edited = wrap.edited(&before, &after, &edit);
        let fresh = WrapSnapshot::new(&after, 30);
        assert_eq!(
            starts(&edited, &after),
            starts(&fresh, &after),
            "{insert:?}"
        );
    }
}

proptest! {
    /// A row fits in the width after its prefix, a space that hangs aside, and starts where its
    /// column says.
    #[test]
    fn prop_rows_fit_after_their_prefixes(
        text in "[ *a-c+1.\\-あ\t\n]{0,160}",
        columns in 12_usize..40,
    ) {
        let rope = Rope::from(text.as_str());
        let display = org_map(&rope).snapshot();
        let wrap = WrapSnapshot::new(&display, columns);
        prop_assume!(wrap.wraps());
        for index in 0..wrap.row_count() {
            let row = wrap.row(&display, index);
            let prefix = prefix_of(&wrap, &display, index);
            prop_assert!(prefix <= wrap.width() / 2);
            let end = match row.continues {
                true => display.offset_to_display_point(row.end).column,
                false => display.row_cells(row.line),
            };
            let cells = end - row.column + prefix;
            prop_assert!(cells <= wrap.width() + 1, "{} cells at {}", cells, columns);
            let start = display
                .display_point_to_offset(DisplayPoint::new(row.line, row.column), Bias::Left);
            prop_assert_eq!(start, row.start);
        }
    }

    /// After any edit, the rows are those of a fresh wrap: headings' stars, bullets and blanks
    /// that change move the rows of the lines they lead.
    #[test]
    fn prop_edited_rows_are_fresh_rows(
        text in "[ *ab\\-1.\n]{0,160}",
        edits in proptest::collection::vec((0_usize..200, 0_usize..6, "[ *ab\\-\n]{0,4}"), 1..4),
        columns in 8_usize..30,
    ) {
        let mut rope = Rope::from(text.as_str());
        let mut map = org_map(&rope);
        let mut display = map.snapshot();
        let mut wrap = WrapSnapshot::new(&display, columns);
        for (at, len, insert) in edits {
            let start = at.min(rope.len());
            let end = (start + len).min(rope.len());
            let edit = rope.replace(start..end, &insert);
            map.sync(&rope, &edit);
            let after = map.snapshot();
            wrap = wrap.edited(&display, &after, &edit);
            display = after;
            let fresh = WrapSnapshot::new(&display, columns);
            prop_assert_eq!(starts(&wrap, &display), starts(&fresh, &display));
        }
    }
}
