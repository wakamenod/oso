//! Tests of fields: what takes typing while a buffer has them.
//!
//! Must not depend on: `editor`, `window` or `command`; a field is text and lines.

use super::{Changed, Fields};
use crate::rope::Rope;

const TEXT: &str = "  /d:\n  -rw  notes.md\n  lrw  link -> there\n  lrw  odd -> x\n";

fn fields() -> (Rope, Fields) {
    let text = Rope::from(TEXT);
    // `notes.md` on line 1, `link` and its target on line 2, and on line 3 `odd`, whose target
    // is no field, from column 7.
    let fields = Fields::new(&text, 7, [(1, 8, None), (2, 4, Some(5)), (3, 3, None)]);
    (text, fields)
}

#[test]
fn an_edit_inside_one_name_is_held_and_one_outside_or_across_is_not() {
    let (text, fields) = fields();
    let notes = TEXT.find("notes").unwrap();
    assert!(fields.holds(&text, &(notes..notes + 5), "plans"));
    assert!(
        fields.holds(&text, &(notes + 8..notes + 8), "x"),
        "at the name's end"
    );
    assert!(!fields.holds(&text, &(notes - 1..notes), ""), "a detail");
    assert!(
        !fields.holds(&text, &(notes..notes + 9), ""),
        "past the line's end"
    );
    assert!(
        !fields.holds(&text, &(notes..notes), "a\nb"),
        "a line break"
    );
    assert!(!fields.holds(&text, &(0..1), ""), "the header");
    let odd = TEXT.find("odd").unwrap();
    assert!(fields.holds(&text, &(odd..odd + 3), "o"));
    assert!(
        !fields.holds(&text, &(odd + 7..odd + 8), "y"),
        "a target that is no field"
    );
}

#[test]
fn a_links_name_and_target_are_two_fields_and_its_arrow_is_neither() {
    let (text, fields) = fields();
    let link = TEXT.find("link").unwrap();
    let there = TEXT.find("there").unwrap();
    assert!(fields.holds(&text, &(link..link + 4), "l"));
    assert!(fields.holds(&text, &(there..there + 5), ""), "emptied");
    assert!(fields.holds(&text, &(there + 5..there + 5), "/x"));
    assert!(!fields.holds(&text, &(link + 4..link + 5), ""), "the arrow");
    assert!(
        !fields.holds(&text, &(link + 2..there + 1), ""),
        "across the arrow"
    );
    // A second arrow, in the name or the target, would move where the name ends.
    assert!(!fields.holds(&text, &(link + 4..link + 4), " -> y"));
    assert!(!fields.holds(&text, &(there..there), "a -> "));
    assert!(fields.holds(&text, &(there..there), "a ->b"));
    // Nor may two edits together make one, though each alone does not.
    let first = (there..there, "x -");
    let second = (there..there + 1, "> t");
    assert!(fields.hold(&text, std::slice::from_ref(&first)));
    assert!(fields.hold(&text, std::slice::from_ref(&second)));
    assert!(!fields.hold(&text, &[second, first]));
}

#[test]
fn what_changed_is_told_and_given_back_field_by_field() {
    let (mut text, fields) = fields();
    let notes = TEXT.find("notes").unwrap();
    text.replace(notes..notes + 5, "plans");
    let there = TEXT.find("there").unwrap();
    text.replace(there..there + 5, "/elsewhere");
    let link = TEXT.find("link").unwrap();
    text.replace(link..link + 4, "lnk");
    assert_eq!(
        fields.changed(&text),
        vec![
            Changed {
                line: 1,
                name: Some("plans.md".to_owned()),
                target: None,
            },
            Changed {
                line: 2,
                name: Some("lnk".to_owned()),
                target: Some("/elsewhere".to_owned()),
            },
        ]
    );
    let mut restoring = fields.restoring(&text);
    for (range, with) in &mut restoring {
        text.replace(range.clone(), with);
    }
    assert_eq!(text.to_string(), TEXT);
}

#[test]
fn a_line_too_short_for_its_field_has_none() {
    let text = Rope::from(TEXT);
    let fields = Fields::new(&text, 7, [(0, 3, None), (9, 1, None), (1, 8, Some(1))]);
    assert!(fields.changed(&text).is_empty());
    assert!(!fields.holds(&text, &(0..0), "x"));
    // A target with no arrow before it is no field; the name alone is.
    let notes = TEXT.find("notes").unwrap();
    assert!(fields.holds(&text, &(notes..notes + 8), "x"));
}

#[test]
fn a_range_s_parts_are_what_of_it_is_in_a_field() {
    let (text, fields) = fields();
    let at = |word: &str| TEXT.find(word).unwrap();
    let odd = at("odd")..at("odd") + 3;
    let whole = 0..TEXT.len();
    assert_eq!(
        fields.parts_of(&text, &[whole]),
        [
            at("notes")..at("notes") + 8,
            at("link")..at("link") + 4,
            at("there")..at("there") + 5,
            odd.clone(),
        ]
    );
    // Two ranges in one field, and one from outside into the last.
    let notes = at("notes");
    assert_eq!(
        fields.parts_of(
            &text,
            &[
                notes..notes + 2,
                notes + 4..notes + 5,
                odd.start - 3..odd.end
            ]
        ),
        [notes..notes + 2, notes + 4..notes + 5, odd]
    );
    let header = 0..3;
    assert!(fields.parts_of(&text, &[header]).is_empty());
}

#[test]
fn the_nearest_place_is_in_the_name_or_in_the_target() {
    let (text, fields) = fields();
    let (link, there) = (TEXT.find("link").unwrap(), TEXT.find("there").unwrap());
    for (offset, nearest) in [
        (link - 5, link),
        (link + 2, link + 2),
        (link + 6, link + 4),
        (there + 1, there + 1),
        (there + 5, there + 5),
    ] {
        assert_eq!(fields.nearest(&text, offset), Some(nearest), "{offset}");
    }
    assert_eq!(fields.nearest(&text, 0), None);
}

#[test]
fn each_line_s_field_starts_at_its_own_column_and_some_are_given_back_alone() {
    let mut text = Rope::from("a:1:one\nlong:22:two\n");
    let fields = Fields::at_columns(&text, [(4, (0, 3, None)), (8, (1, 3, None))]);
    assert!(fields.holds(&text, &(4..7), "x"));
    assert!(!fields.holds(&text, &(3..4), ""));
    assert!(fields.holds(&text, &(16..19), "x"));
    assert!(!fields.holds(&text, &(15..16), ""));
    text.replace(16..19, "2");
    text.replace(4..7, "1");
    assert!(fields.line_differs(&text, 1));
    let differences = fields.differences(&text);
    assert_eq!(differences.len(), 2);
    assert_eq!(differences[0].back, [(4..5, "one".to_owned())]);
}

#[test]
fn only_what_differs_is_given_back() {
    use super::differing;
    assert_eq!(differing(5, "aé1漢z", "aé22漢z"), (8..9, "22".into()));
    assert_eq!(differing(0, "aa", "aaa"), (2..2, "a".into()));
    assert_eq!(differing(0, "aaa", "aa"), (2..3, String::new()));
    assert_eq!(differing(0, "", "漢"), (0..0, "漢".into()));
    // Two characters whose last bytes are alike.
    assert_eq!(differing(0, "é", "ũ"), (0..2, "ũ".into()));
}
