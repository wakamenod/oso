//! Tests of the commands that squeeze blanks (ADR 0115): each text as Emacs 32 leaves it, then
//! what is oso's own: several cursors, folds, fields, marks on a blank, undo and the bounds.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::super::tests::{LIMIT, command, editor_in, marked};
use super::READ;
use crate::buffer::{Buffer, EditError, Fields, Mode, ReadOnly};
use crate::editor::{Editor, IndentError};
use crate::selection::MarkActive;

/// `start`, with cursors at its `|`, once `act` ran on it.
fn after(start: &str, act: impl FnOnce(&mut Editor) -> Result<(), IndentError>) -> String {
    let (mut editor, id) = editor_in(Mode::Fundamental, start);
    command(&mut editor, act).unwrap();
    marked(&editor, id)
}

fn one_space(start: &str, count: isize) -> String {
    after(start, |editor| editor.just_one_space(count, LIMIT))
}

fn cycle(editor: &mut Editor, repeated: bool) {
    command(editor, |editor| editor.cycle_spacing(None, repeated, LIMIT)).unwrap();
}

#[test]
fn just_one_space_leaves_one_or_as_many_as_asked() {
    let cases = [
        ("a  |  b", 1, "a |b"),
        ("a|b", 1, "a |b"),
        ("a |b", 1, "a |b"),
        ("a| b", 1, "a |b"),
        ("|  b", 1, " |b"),
        ("a  |  ", 1, "a |"),
        ("a\t|\tb", 1, "a |b"),
        ("   |   ", 1, " |"),
        ("|", 1, " |"),
        ("a\n  |  \n b", 1, "a\n |\n b"),
        ("a  \n|  b", 1, "a  \n |b"),
        ("a  |  b", 3, "a   |b"),
        ("a  |  b", 0, "a|b"),
        // Negative: the line breaks too.
        ("a  |  \nb", -1, "a |b"),
        ("a \n\n | \n b", -3, "a   |b"),
        ("a \r\n | \r\n b", -1, "a |b"),
        // A lone `\r` is text.
        ("a\r |\nb", -1, "a\r |b"),
        // A full-width space is text.
        ("a\u{3000}|\u{3000}b", 1, "a\u{3000} |\u{3000}b"),
    ];
    for (start, count, expected) in cases {
        assert_eq!(one_space(start, count), expected, "{start:?} {count}");
    }
}

#[test]
fn delete_horizontal_space_takes_both_sides_or_those_before() {
    let cases = [
        ("a  |  b", "a|b", "a|  b"),
        ("a\t|\tb", "a|b", "a|\tb"),
        ("a|b", "a|b", "a|b"),
        ("a\n  |  \n b", "a\n|\n b", "a\n|  \n b"),
        ("a  \n|  b", "a  \n|b", "a  \n|  b"),
        ("   |", "|", "|"),
        (
            "a\u{3000} | \u{3000}b",
            "a\u{3000}|\u{3000}b",
            "a\u{3000}| \u{3000}b",
        ),
        // Several cursors, two of them in one run.
        ("a | | b  |c", "a|b|c", "a| b|c"),
    ];
    for (start, both, before) in cases {
        let of = |only| after(start, |editor| editor.delete_horizontal_space(only));
        assert_eq!(of(false), both, "{start:?}");
        assert_eq!(of(true), before, "{start:?} before");
    }
}

#[test]
fn delete_blank_lines_leaves_one_none_or_those_before() {
    let cases = [
        // On one of several: the others go, and the cursor is at its line's start.
        ("a\n\n|\n\nb", "a\n|\nb"),
        ("a\n|\n\n\nb", "a\n|\nb"),
        ("a\n\n\n|\nb", "a\n|\nb"),
        ("a\n  \n \t| \n  \nb", "a\n| \t \nb"),
        ("|\n\na", "|\na"),
        // A lone one goes.
        ("a\n|\nb", "a\n|b"),
        ("a\n  |  \nb", "a\n|b"),
        ("|\na", "|a"),
        ("  |  ", "|"),
        // On another line: those after it.
        ("a|\n\n\nb", "a|\nb"),
        ("|a\n\n\nb", "|a\nb"),
        ("a|\n  \n \n  b", "a|\n  b"),
        ("a|\nb", "a|\nb"),
        // At the buffer's end.
        ("a|", "a|"),
        ("a|\n", "a|\n"),
        ("a|\n\n\n", "a|\n"),
        ("a|\n\n  ", "a|\n"),
        ("a\n\n|", "a\n|"),
        ("a\n|\n\n", "a\n|"),
        ("a\n  |", "a\n|"),
        ("a\n\n  |", "a\n|  "),
        ("\n|\n", "|"),
        ("|", "|"),
        // A line with a full-width space is not blank.
        ("a\n\u{3000}|\n\nb", "a\n\u{3000}|\nb"),
        ("a\r\n\r\n|\r\nb", "a\r\n|\r\nb"),
        ("a|\r\n\r\n\r\nb", "a|\r\nb"),
        // Several cursors: the first at a run of blank lines decides.
        ("a|\n\n\nb\n\n|\nc", "a|\nb\n|\nc"),
        ("a\n|\n\n|\nb", "a\n|\nb"),
        ("a|\n\n|\nb", "a|\n|b"),
        ("|a|\n\n\nb", "|a|\nb"),
    ];
    for (start, expected) in cases {
        let done = after(start, Editor::delete_blank_lines);
        assert_eq!(done, expected, "{start:?}");
    }
}

#[test]
fn cycle_spacing_goes_to_one_to_none_and_back() {
    // The second case's blanks are one space already, before the cursor's place.
    for (start, one, none) in [
        ("a \t| b", "a |b", "a|b"),
        ("a| b", "a |b", "a|b"),
        ("a|b", "a |b", "a|b"),
        // All cursors go together, two in one run as one until they are put back.
        ("a | | b  |c|", "a |b |c |", "a|b|c|"),
    ] {
        let (mut editor, id) = editor_in(Mode::Fundamental, start);
        cycle(&mut editor, false);
        for expected in [none, start, one, none, start] {
            assert!([one, none, start].contains(&marked(&editor, id).as_str()));
            cycle(&mut editor, true);
            assert_eq!(marked(&editor, id), expected, "{start:?}");
        }
    }
}

#[test]
fn a_cycle_starts_again_when_it_is_not_repeated_or_something_changed() {
    let start = "a  |  b";
    let begun = || {
        let (mut editor, id) = editor_in(Mode::Fundamental, start);
        cycle(&mut editor, false);
        assert_eq!(marked(&editor, id), "a |b");
        (editor, id)
    };
    // Another command came between.
    let (mut editor, id) = begun();
    cycle(&mut editor, false);
    assert_eq!(marked(&editor, id), "a |b");
    // A count.
    let (mut editor, id) = begun();
    command(&mut editor, |e| e.cycle_spacing(Some(3), true, LIMIT)).unwrap();
    assert_eq!(marked(&editor, id), "a   |b");
    cycle(&mut editor, true);
    cycle(&mut editor, true);
    assert_eq!(marked(&editor, id), "a |b", "what the count found");
    // The cursor moved, as by a click.
    let (mut editor, id) = begun();
    editor.windows[0].selections.move_primary(0);
    cycle(&mut editor, true);
    assert_eq!(marked(&editor, id), " |a b");
    // The text changed, as by an agent, though the cursor stands.
    let (mut editor, id) = begun();
    let edit = crate::buffer::Replacement {
        range: 3..3,
        text: "c",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    cycle(&mut editor, true);
    assert_eq!(marked(&editor, id), "a |bc");
}

#[test]
fn each_key_of_a_cycle_undoes_alone() {
    let (mut editor, id) = editor_in(Mode::Fundamental, "a  |  b");
    let states = ["a  |  b", "a |b", "a|b", "a  |  b"];
    for repeated in [false, true, true] {
        cycle(&mut editor, repeated);
    }
    for expected in states.iter().rev() {
        assert_eq!(marked(&editor, id), *expected);
        let _ = editor.undo();
    }
    assert_eq!(editor.undo(), Err(EditError::NoUndo));
}

#[test]
fn a_cycle_put_back_shows_no_region() {
    let (mut editor, id) = editor_in(Mode::Fundamental, "a  |  b");
    editor.windows[0].selections.push_marks();
    editor.windows[0]
        .selections
        .set_mark_active(MarkActive::Active);
    for repeated in [false, true, true] {
        cycle(&mut editor, repeated);
    }
    assert_eq!(marked(&editor, id), "a  |  b");
    assert!(!editor.window().selections.mark_active().is_active());
}

#[test]
fn a_blank_with_a_mark_on_it_stays() {
    assert_eq!(one_space("a | \u{301}b", 0), "a| \u{301}b");
    let blank = "a|\n\n \u{301}\n\nb";
    let done = after(blank, Editor::delete_blank_lines);
    assert_eq!(done, "a|\n \u{301}\n\nb");
}

#[test]
fn what_a_fold_hides_stays() {
    // The text, what is folded, and what each command leaves.
    type Act = fn(&mut Editor) -> Result<(), IndentError>;
    let horizontal: Act = |editor| editor.delete_horizontal_space(false);
    let joined: Act = |editor| editor.just_one_space(-1, LIMIT);
    let cases = [
        ("a |  b", 2..4, horizontal, "a|  b"),
        ("a  | b", 1..3, horizontal, "a  |b"),
        ("a |\n\nb", 2..5, joined, "a |\n\nb"),
        // A folded heading: the blank lines under it are hidden.
        (
            "* h|\n\n\nb\n",
            3..7,
            Editor::delete_blank_lines,
            "* h|\n\n\nb\n",
        ),
        // A blank line after a fold that ends in blank lines.
        ("h\n\n\n|\nb", 1..3, Editor::delete_blank_lines, "h\n\n\n|b"),
    ];
    for (start, fold, act, expected) in cases {
        let (mut editor, id) = editor_in(Mode::Fundamental, start);
        assert!(editor.fold(id, fold, "..."));
        command(&mut editor, act).unwrap();
        assert_eq!(marked(&editor, id), expected, "{start:?}");
    }
}

#[test]
fn blanks_that_touch_protected_text_change_nothing() {
    // Each line's text from column 2 on can be edited, as in an edited list of results.
    let field = |start: &str| {
        let (mut editor, id) = editor_in(Mode::Fundamental, start);
        let buffer = editor.buffer_mut(id).unwrap();
        let lines = [(0, buffer.text().line_len(0) - 2, None), (1, 0, None)];
        let fields = Fields::new(buffer.text(), 2, lines);
        buffer.set_fields(Some(fields));
        (editor, id)
    };
    let refused = Err(IndentError::Edit(EditError::ReadOnly(ReadOnly::Field)));
    let (mut editor, id) = field("1 a  | b\n  ");
    command(&mut editor, |e| e.delete_horizontal_space(false)).unwrap();
    assert_eq!(marked(&editor, id), "1 a|b\n  ");
    for start in ["1 | a\n  ", "1  a| \n  "] {
        let (mut editor, id) = field(start);
        let done = command(&mut editor, |e| e.just_one_space(-1, LIMIT));
        assert_eq!(done, refused, "{start:?}");
        assert_eq!(marked(&editor, id), start);
        let done = command(&mut editor, |e| e.cycle_spacing(Some(-1), false, LIMIT));
        assert_eq!(done, refused, "{start:?}");
        assert_eq!(marked(&editor, id), start);
    }
    let (mut editor, id) = field("1 a|\n  ");
    let done = command(&mut editor, Editor::delete_blank_lines);
    assert_eq!(done, refused);
    assert_eq!(marked(&editor, id), "1 a|\n  ");
}

#[test]
fn a_read_only_buffer_refuses_even_with_nothing_to_change() {
    // Invalid UTF-8 keeps a buffer read-only.
    let mut editor = Editor::with_buffer(Buffer::from_bytes("t", b"a b\n\xff"));
    let before = editor.current().1.revision();
    let refused = |done: Result<(), IndentError>| {
        assert!(matches!(
            done,
            Err(IndentError::Edit(EditError::ReadOnly(_)))
        ));
    };
    refused(editor.just_one_space(1, LIMIT));
    refused(editor.cycle_spacing(None, false, LIMIT));
    refused(editor.delete_horizontal_space(true));
    refused(editor.delete_blank_lines());
    assert_eq!(editor.current().1.revision(), before);
}

#[test]
fn a_long_run_goes_whole_and_one_past_the_bound_stays() {
    let run = " \n".repeat(20_000);
    assert_eq!(one_space(&format!("a{run}|{run}b"), -1), "a |b");
    let blank = format!("a\n{run}|\n{run}b");
    assert_eq!(after(&blank, Editor::delete_blank_lines), "a\n|\nb");
    let text = " ".repeat(READ + 1);
    let (mut editor, id) = editor_in(Mode::Fundamental, &format!("a|{text}b"));
    let done = command(&mut editor, |e| e.delete_horizontal_space(false));
    assert_eq!(done, Err(IndentError::TooManyBlanks));
    assert_eq!(command(&mut editor, Editor::delete_blank_lines), Ok(()));
    assert_eq!(editor.buffer(id).unwrap().text().len(), text.len() + 2);
    let too_much = command(&mut editor, |e| e.just_one_space(isize::MIN, LIMIT));
    assert_eq!(too_much, Err(IndentError::TooManyBlanks));
    let (mut editor, _) = editor_in(Mode::Fundamental, "a|b|");
    let too_much = command(&mut editor, |e| e.just_one_space(isize::MIN, LIMIT));
    assert_eq!(too_much, Err(IndentError::TooMuchText));
}
