//! Tests of reading conflict markers and of what keeping a side writes (ADR 0335). Markers are
//! built at run time, so this file holds none at a line's start for the repository's marker
//! check to trip on.
//!
//! Must not depend on: `buffer` or `editor`; these see only text.

use super::*;

fn mark(c: char) -> String {
    c.to_string().repeat(MARK)
}

/// A text from lines in which `<`, `|`, `=` and `>` alone, or followed by a space and a label,
/// stand for markers.
fn text(lines: &[&str]) -> String {
    let mut out = String::new();
    for line in lines {
        let expanded = match line.split_once(' ') {
            Some((head @ ("<" | "|" | ">"), label)) => {
                format!("{} {label}", mark(head.chars().next().unwrap()))
            }
            None if matches!(*line, "<" | "|" | "=" | ">") => mark(line.chars().next().unwrap()),
            _ => (*line).to_owned(),
        };
        out.push_str(&expanded);
        out.push('\n');
    }
    out
}

fn read(text: &str) -> Vec<Conflict> {
    scan(&Rope::from(text))
}

/// The line starts of `lines` in `text`, by their index.
fn starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect()
}

#[test]
fn a_marker_is_seven_of_one_mark_then_its_end_or_a_label() {
    let m = |c: char, rest: &str| marker(format!("{}{rest}", mark(c)).as_bytes());
    assert_eq!(m('<', " HEAD"), Some(Marker::Upper));
    assert_eq!(m('<', ""), Some(Marker::Upper));
    assert_eq!(m('|', " 3f2c1a9"), Some(Marker::Base));
    assert_eq!(m('=', "\n"), Some(Marker::Middle));
    assert_eq!(m('=', "\r\n"), Some(Marker::Middle));
    assert_eq!(m('=', "\r"), Some(Marker::Middle));
    assert_eq!(m('>', " topic\n"), Some(Marker::Lower));
    // Eight marks, a middle with a label, a label with no space, and six marks are text.
    assert_eq!(m('<', "<"), None);
    assert_eq!(m('=', " x"), None);
    assert_eq!(m('>', "x"), None);
    assert_eq!(marker("<<<<<< x".as_bytes()), None);
    assert_eq!(marker(b"  "), None);
    assert_eq!(marker(b""), None);
}

#[test]
fn a_whole_conflict_is_found_with_its_markers_line_starts() {
    let two = text(&["a", "< HEAD", "ours", "=", "theirs", "> topic", "b"]);
    let at = starts(&two);
    assert_eq!(
        read(&two),
        vec![Conflict {
            upper: at[1],
            base: None,
            middle: at[3],
            lower: at[5],
        }]
    );
    let three = text(&["< HEAD", "ours", "| base", "was", "=", "theirs", "> topic"]);
    let at = starts(&three);
    assert_eq!(read(&three)[0].base, Some(at[2]));
    // Empty sides, and a lower marker on the last line with no break.
    let empty = format!("{}\n{}\n{}", mark('<'), mark('='), mark('>'));
    assert_eq!(read(&empty).len(), 1);
}

#[test]
fn markers_out_of_order_or_alone_make_no_conflict() {
    // A heading's underline, a lone marker, and markers with no middle.
    for lines in [
        &["Title", "=", "text"][..],
        &["< HEAD", "text"][..],
        &["text", "> topic"][..],
        &["< HEAD", "ours", "> topic"][..],
        &["=", "theirs", "> topic"][..],
    ] {
        assert_eq!(read(&text(lines)), Vec::new(), "{lines:?}");
    }
    // A second upper starts over; a second middle and a late base are text.
    let lines = text(&[
        "< a", "x", "< HEAD", "ours", "=", "theirs", "=", "| late", "> topic",
    ]);
    let at = starts(&lines);
    assert_eq!(
        read(&lines),
        vec![Conflict {
            upper: at[2],
            base: None,
            middle: at[4],
            lower: at[8],
        }]
    );
}

#[test]
fn pieces_split_anywhere_read_as_the_whole() {
    let whole = text(&[
        "fn f() {", "< HEAD", "    1", "| base", "    0", "=", "    2", "> topic", "}", "< HEAD",
        "=", "> topic",
    ]);
    let expected = read(&whole);
    assert_eq!(expected.len(), 2);
    for split in 0..whole.len() {
        for second in split..whole.len() {
            let mut reader = Reader::new();
            reader.push(&whole[..split]);
            reader.push(&whole[split..second]);
            reader.push(&whole[second..]);
            reader.finish();
            assert_eq!(reader.found(), expected, "split at {split} and {second}");
        }
    }
}

#[test]
fn a_long_line_is_read_only_at_its_head() {
    let long = format!("{}{}\n", mark('<'), "<".repeat(5000));
    let lines = format!("{long}{}\n{}\n", mark('='), mark('>'));
    assert_eq!(read(&lines), Vec::new());
}

#[test]
fn past_the_most_the_list_stops_and_says_there_are_more() {
    let one = text(&["<", "=", ">"]);
    let mut reader = Reader::new();
    for _ in 0..=MOST {
        reader.push(&one);
    }
    reader.finish();
    assert_eq!(reader.found().len(), MOST);
    assert!(reader.more());
}

#[test]
fn a_conflict_holds_until_an_edit_takes_a_marker_away() {
    let lines = text(&["a", "< HEAD", "ours", "=", "theirs", "> topic"]);
    let conflict = read(&lines)[0];
    assert!(holds(&Rope::from(lines.as_str()), &conflict));
    let edited = lines.replacen(&mark('='), "==", 1);
    assert!(!holds(&Rope::from(edited.as_str()), &conflict));
    // A marker no longer at a line's start.
    let shifted = format!("x{lines}");
    assert!(!holds(&Rope::from(shifted.as_str()), &conflict));
}

#[test]
fn each_keep_writes_its_sides_lines() {
    let lines = text(&[
        "a", "< HEAD", "ours", "| base", "was", "=", "theirs", "more", "> topic", "b",
    ]);
    let rope = Rope::from(lines.as_str());
    let conflict = read(&lines)[0];
    assert_eq!(kept(&rope, &conflict, Keep::Upper).unwrap(), "ours\n");
    assert_eq!(kept(&rope, &conflict, Keep::Base).unwrap(), "was\n");
    assert_eq!(
        kept(&rope, &conflict, Keep::Lower).unwrap(),
        "theirs\nmore\n"
    );
    assert_eq!(
        kept(&rope, &conflict, Keep::All).unwrap(),
        "ours\nwas\ntheirs\nmore\n"
    );
    let whole = sides(&rope, &conflict).whole;
    assert_eq!(&lines[whole.end..], "b\n");
    assert_eq!(&lines[..whole.start], "a\n");
    // No base in a two-way conflict.
    let two = text(&["<", "x", "=", "y", ">"]);
    let conflict = read(&two)[0];
    assert_eq!(kept(&Rope::from(two.as_str()), &conflict, Keep::Base), None);
}

#[test]
fn the_side_at_a_place_is_none_on_a_marker() {
    let lines = text(&["< HEAD", "ours", "| base", "was", "=", "theirs", "> topic"]);
    let rope = Rope::from(lines.as_str());
    let conflict = read(&lines)[0];
    let at = starts(&lines);
    assert_eq!(side_at(&rope, &conflict, at[0]), None);
    assert_eq!(side_at(&rope, &conflict, at[1] + 2), Some(Keep::Upper));
    assert_eq!(side_at(&rope, &conflict, at[3]), Some(Keep::Base));
    assert_eq!(side_at(&rope, &conflict, at[4]), None);
    assert_eq!(side_at(&rope, &conflict, at[5]), Some(Keep::Lower));
    assert_eq!(side_at(&rope, &conflict, at[6]), None);
}

#[test]
fn two_conflicts_combine_with_the_lines_between_in_each_side() {
    let lines = text(&[
        "< HEAD", "a", "=", "b", "> topic", "mid", "< HEAD", "c", "=", "d", "> topic",
    ]);
    let rope = Rope::from(lines.as_str());
    let found = read(&lines);
    let joined = combined(&rope, &found[0], &found[1]).unwrap();
    assert_eq!(
        joined,
        text(&["< HEAD", "a", "mid", "c", "=", "b", "mid", "d", "> topic"])
    );
    // One with a base and one without do not combine.
    let mixed = text(&["<", "a", "|", "o", "=", "b", ">", "<", "c", "=", "d", ">"]);
    let found = read(&mixed);
    assert_eq!(
        combined(&Rope::from(mixed.as_str()), &found[0], &found[1]),
        None
    );
}

#[test]
fn the_conflict_at_a_place_runs_from_its_upper_line_to_its_lower_lines_end() {
    let lines = text(&["a", "< HEAD", "x", "=", "y", "> topic", "b"]);
    let rope = Rope::from(lines.as_str());
    let list = read(&lines);
    let at_line = starts(&lines);
    assert_eq!(at(&rope, &list, at_line[0]), None);
    assert_eq!(at(&rope, &list, at_line[1]), Some(0));
    assert_eq!(at(&rope, &list, at_line[5] + 3), Some(0));
    assert_eq!(at(&rope, &list, at_line[6]), None);
}

#[test]
fn steps_go_by_conflicts_that_hold_and_say_when_they_run_out() {
    let lines = text(&["< 1", "=", "> 1", "x", "< 2", "=", "> 2"]);
    let rope = Rope::from(lines.as_str());
    let list = read(&lines);
    let at = starts(&lines);
    assert_eq!(step(&rope, &list, 0, 1), (Some(at[4]), true));
    assert_eq!(step(&rope, &list, 0, 2), (Some(at[4]), false));
    assert_eq!(step(&rope, &list, at[5], -1), (Some(at[4]), true));
    assert_eq!(step(&rope, &list, at[4], -1), (Some(0), true));
    assert_eq!(step(&rope, &list, 0, -1), (None, false));
}
