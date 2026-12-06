//! Tests of fields: what takes typing while a buffer has them.
//!
//! Must not depend on: `editor`, `window` or `command`; a field is text and lines.

use super::Fields;
use crate::rope::Rope;

const TEXT: &str = "  /d:\n  -rw  notes.md\n  lrw  link -> there\n";

fn fields() -> (Rope, Fields) {
    let text = Rope::from(TEXT);
    // `notes.md` on line 1 and `link` on line 2, from column 7.
    let fields = Fields::new(&text, 7, [(1, 8), (2, 4)]);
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
    let link = TEXT.find("link").unwrap();
    assert!(fields.holds(&text, &(link..link + 4), "l"));
    assert!(
        !fields.holds(&text, &(link + 4..link + 5), ""),
        "the link's target"
    );
    assert!(!fields.holds(&text, &(0..1), ""), "the header");
}

#[test]
fn what_changed_is_told_and_given_back_field_by_field() {
    let (mut text, fields) = fields();
    let notes = TEXT.find("notes").unwrap();
    text.replace(notes..notes + 5, "plans");
    assert_eq!(fields.changed(&text), vec![(1, "plans.md".to_owned())]);
    let restoring = fields.restoring(&text);
    assert_eq!(restoring, vec![(notes..notes + 8, "notes.md".to_owned())]);
}

#[test]
fn a_line_too_short_for_its_field_has_none() {
    let text = Rope::from(TEXT);
    let fields = Fields::new(&text, 7, [(0, 3), (9, 1)]);
    assert!(fields.changed(&text).is_empty());
    assert!(!fields.holds(&text, &(0..0), "x"));
}
