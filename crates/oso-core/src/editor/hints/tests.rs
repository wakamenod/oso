//! Tests of where inlay hints show (ADR 0369): the switches, the lines that hold a cursor and the
//! lines in view.
//!
//! Must not depend on: `command` or `keymap`.

use crate::buffer::{BufferId, Mode, Replacement};
use crate::display_map::Hint;
use crate::editor::edit_tests::{editor_with, set_at};
use crate::editor::{Editor, HintSettings};
use crate::frame::FrameSize;

/// Ten lines of `ab cd`, each with a hint of three cells after `ab`, and the cursor at the start.
fn hinted() -> (Editor, BufferId) {
    let (mut editor, id) = editor_with(&"ab cd\n".repeat(10));
    editor.show_hints_everywhere(true);
    let hints: Vec<Hint> = (0..10).map(|line| hint(line * 6 + 2)).collect();
    assert!(editor.set_hints_but_at_cursors(id, 0..11, &hints));
    (editor, id)
}

fn hint(offset: usize) -> Hint {
    Hint {
        offset,
        text: "123".to_owned(),
    }
}

/// The lines of `id` that show a hint.
fn hinted_lines(editor: &Editor, id: BufferId) -> Vec<usize> {
    let buffer = editor.buffer(id).unwrap();
    let (text, drawn) = (buffer.display(), buffer.drawn());
    (0..text.row_count())
        .filter(|&row| drawn.row_cells(row) > text.row_cells(row))
        .collect()
}

fn cursors(editor: &mut Editor, at: &[usize]) {
    editor.begin_command();
    editor.current_mut().0.selections = set_at(at);
    editor.end_command();
}

#[test]
fn a_line_that_holds_a_cursor_shows_none_and_shows_them_again_once_it_leaves() {
    let (mut editor, id) = hinted();
    assert_eq!(hinted_lines(&editor, id), (1..10).collect::<Vec<_>>());
    cursors(&mut editor, &[13, 25]);
    assert_eq!(hinted_lines(&editor, id), [0, 1, 3, 5, 6, 7, 8, 9]);
    let revision = editor.buffer(id).unwrap().drawn().hint_revision();
    cursors(&mut editor, &[14, 25]);
    let after = editor.buffer(id).unwrap().drawn().hint_revision();
    assert_eq!(after, revision, "the same lines");
    // An edit above moves the lines, and the hints kept with them.
    editor.begin_command();
    let edit = Replacement {
        range: 0..0,
        text: "\n",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    editor.end_command();
    assert_eq!(hinted_lines(&editor, id), [1, 2, 4, 6, 7, 8, 9, 10]);
    cursors(&mut editor, &[0]);
    assert_eq!(hinted_lines(&editor, id), (1..11).collect::<Vec<_>>());
}

#[test]
fn many_cursors_hide_and_show_their_lines_in_one_change() {
    let text = "ab cd\n".repeat(40);
    let (mut editor, id) = editor_with(&text);
    editor.show_hints_everywhere(true);
    let hints: Vec<Hint> = (0..40).map(|line| hint(line * 6 + 2)).collect();
    editor.set_hints_but_at_cursors(id, 0..41, &hints);
    let even: Vec<usize> = (0..20).map(|line| line * 12).collect();
    cursors(&mut editor, &even);
    let odd: Vec<usize> = (0..20).map(|line| line * 2 + 1).collect();
    assert_eq!(hinted_lines(&editor, id), odd);
    cursors(&mut editor, &[text.len()]);
    assert_eq!(hinted_lines(&editor, id).len(), 40);
}

#[test]
fn an_answer_that_says_what_is_there_changes_nothing() {
    let (mut editor, id) = hinted();
    let hints: Vec<Hint> = (0..10).map(|line| hint(line * 6 + 2)).collect();
    assert!(!editor.set_hints_but_at_cursors(id, 0..11, &hints));
}

#[test]
fn the_lines_kept_keep_theirs_and_the_rest_go() {
    let (mut editor, id) = hinted();
    assert!(editor.keep_hints_on(id, &[2..4, 7..8]));
    assert_eq!(hinted_lines(&editor, id), [2, 3, 7]);
    assert!(!editor.keep_hints_on(id, &[2..4, 7..8]));
    assert!(editor.keep_hints_on(id, &[]));
    assert!(!editor.buffer(id).unwrap().has_hints());
}

#[test]
fn the_switches_reach_every_buffer_or_one_and_off_lets_the_hints_go() {
    let (editor, id) = editor_with("ab cd\n");
    assert!(!editor.hints_on(id) && !editor.hints_anywhere());

    let (mut editor, id) = hinted();
    let mode = editor.buffer(id).unwrap().mode();
    assert!(editor.hints_on(id) && editor.buffer(id).unwrap().has_hints());
    editor.show_hints_in(id, false);
    assert!(!editor.hints_on(id) && editor.hints_everywhere());
    assert!(!editor.buffer(id).unwrap().has_hints(), "off lets them go");
    // For every buffer again, which ends the one's own switch.
    editor.show_hints_everywhere(true);
    assert!(editor.hints_on(id));

    // Only the setting's modes, but for a buffer switched on its own.
    let modes = Some(vec![Mode::Rust]);
    assert_ne!(mode, Mode::Rust);
    let settings = HintSettings { show: false, modes };
    assert!(editor.set_hint_settings(settings.clone()));
    assert!(editor.hints_everywhere(), "`show` did not change");
    assert!(!editor.hints_on(id));
    editor.show_hints_in(id, true);
    assert!(editor.hints_on(id));

    // The same settings again leave the switch alone, and a new `show` does not.
    editor.show_hints_everywhere(false);
    assert!(!editor.set_hint_settings(settings.clone()));
    assert!(!editor.hints_everywhere());
    assert!(editor.set_hint_settings(HintSettings {
        show: true,
        ..settings
    }));
    assert!(editor.hints_everywhere());
}

#[test]
fn the_views_are_the_lines_each_window_shows_and_a_screen_around() {
    let (mut editor, id) = editor_with(&"line\n".repeat(200));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    assert!(editor.hint_views().is_empty(), "off");
    editor.show_hints_everywhere(true);
    let rows = editor.window().size().rows;
    let views = editor.hint_views();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].0, id);
    assert_eq!(views[0].1[0].seen, 0..rows);
    assert_eq!(views[0].1[0].around, 0..2 * rows);
    editor.scroll_lines(100).unwrap();
    let views = editor.hint_views();
    assert_eq!(views[0].1[0].seen, 100..100 + rows);
    assert_eq!(views[0].1[0].around, 100 - rows..100 + 2 * rows);
    // A fold's lines are not in view, and those after it are.
    editor.fold(id, 5 * 101 + 4..5 * 151 + 4, " ▼");
    let views = editor.hint_views();
    assert_eq!(views[0].1[0].seen, 100..150 + rows);
}

#[test]
fn each_way_hints_go_off_lets_them_go_and_is_counted_though_they_are_on_again() {
    let (mut editor, id) = hinted();
    let modes = |mode| HintSettings {
        show: false,
        modes: Some(vec![mode]),
    };
    let mode = editor.buffer(id).unwrap().mode();
    assert_ne!(mode, Mode::Rust);
    let hint_again = |editor: &mut Editor| {
        assert!(editor.hints_on(id) && !editor.buffer(id).unwrap().has_hints());
        assert!(editor.set_hints_but_at_cursors(id, 0..11, &[hint(8)]));
    };
    let count = editor.hints_went_off(id);

    editor.show_hints_everywhere(false);
    editor.show_hints_everywhere(true);
    assert_eq!(editor.hints_went_off(id), count + 1);
    hint_again(&mut editor);

    // The setting's modes, changed and changed back.
    editor.set_hint_settings(modes(Mode::Rust));
    editor.set_hint_settings(modes(mode));
    assert_eq!(editor.hints_went_off(id), count + 2);
    hint_again(&mut editor);

    // The buffer's own mode, as the command that changed it ends.
    editor.begin_command();
    assert!(editor.set_buffer_mode(id, Mode::Rust));
    editor.end_command();
    assert!(!editor.buffer(id).unwrap().has_hints());
    assert_eq!(editor.hints_went_off(id), count + 3);
    editor.set_buffer_mode(id, mode);
    hint_again(&mut editor);

    // On and on again, and another buffer's switch, take nothing.
    editor.show_hints_everywhere(true);
    assert_eq!(editor.hints_went_off(id), count + 3);
    assert!(editor.buffer(id).unwrap().has_hints());
}

/// As a library's class is (ADR 0356).
#[test]
fn the_switches_reach_an_internal_buffer_too() {
    let (mut editor, _) = editor_with("");
    let id = editor.add_side_buffer("List.class", Mode::Java);
    editor.set_internal_text(id, &"ab cd\n".repeat(10));
    let give = |editor: &mut Editor| {
        assert!(editor.hints_on(id));
        assert!(editor.set_hints_but_at_cursors(id, 0..11, &[hint(8)]));
    };
    let has = |editor: &Editor| editor.buffer(id).unwrap().has_hints();

    // Its own switch holds, though no command ends after it.
    editor.show_hints_in(id, true);
    give(&mut editor);
    editor.show_hints_in(id, false);
    assert!(!editor.hints_on(id) && !has(&editor));
    assert_eq!(editor.hints_went_off(id), 1);

    // The one for every buffer, and the setting's modes.
    editor.show_hints_everywhere(true);
    give(&mut editor);
    editor.show_hints_everywhere(false);
    assert!(!has(&editor));
    editor.show_hints_everywhere(true);
    give(&mut editor);
    editor.set_hint_settings(HintSettings {
        show: false,
        modes: Some(vec![Mode::Rust]),
    });
    assert!(!editor.hints_on(id) && !has(&editor));
    assert_eq!(editor.hints_went_off(id), 3);

    // Its switch goes with it.
    editor.show_hints_in(id, true);
    editor.remove_internal_buffer(id).unwrap();
    editor.show_hints_in(editor.window().buffer(), false);
    assert!(!editor.hints.here.contains_key(&id));
    assert_eq!(editor.hints_went_off(id), 0);
}
