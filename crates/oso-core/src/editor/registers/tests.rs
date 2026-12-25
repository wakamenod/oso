//! Tests of registers: text copied, deleted, appended, prepended and inserted at one cursor
//! and several, places that follow edits, undos and reloads, jumps, a killed buffer, the
//! refusals for secrets and the agent, the bounds and the list.
//!
//! Must not depend on: the host or its commands; these drive the editor alone.

#![expect(
    clippy::single_range_in_vec_init,
    reason = "one cursor's range, in a list of the ranges at every cursor, is what most check"
)]

use std::path::PathBuf;

use super::*;
use crate::buffer::{Buffer, Mode, Replacement};
use crate::selection::{Selection, SelectionSet};

/// An editor with the buffers `a` and `b`, showing `a`.
fn two() -> (Editor, BufferId, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("a", "alpha beta gamma\n"));
    let a = editor.window().buffer();
    let b = editor.add_buffer(Buffer::from_text("b", "one two three\n"));
    (editor, a, b)
}

fn text(editor: &Editor, id: BufferId) -> String {
    editor.buffer(id).unwrap().text().to_string()
}

fn cursor(editor: &Editor) -> (BufferId, usize) {
    let window = editor.window();
    (window.buffer(), window.selections.primary().cursor)
}

/// Cursors at `cursors`, the first primary.
fn cursors_at(editor: &mut Editor, cursors: &[usize]) {
    let set = SelectionSet::from_parts(cursors.iter().map(|at| Selection::at(*at)).collect(), 0);
    editor.current_mut().0.selections = set.unwrap();
}

fn copy(editor: &mut Editor, name: char, ranges: &[Range<usize>]) -> Result<(), RegisterError> {
    editor.copy_to_register(name, ranges.iter().cloned(), None, false)
}

/// A buffer visiting `path`, judged, and shown.
fn visiting(editor: &mut Editor, path: &str, text: &str) -> BufferId {
    let mut buffer = Buffer::visiting(PathBuf::from(path));
    buffer.apply_load(crate::load::decode_all(
        text.as_bytes(),
        crate::display_map::TabWidth::default(),
    ));
    buffer.judge_secret(None);
    let id = editor.add_buffer(buffer);
    editor.show(id);
    id
}

#[test]
fn text_copied_is_inserted_with_the_mark_before_it_and_the_ring_untouched() {
    let (mut editor, a, _) = two();
    copy(&mut editor, 'a', &[0..5]).unwrap();
    assert_eq!(
        text(&editor, a),
        "alpha beta gamma\n",
        "a copy deletes nothing"
    );
    assert!(
        editor.kill_ring().is_empty(),
        "nothing goes to the kill ring"
    );
    cursors_at(&mut editor, &[17]);
    editor.insert_register('a', false).unwrap();
    assert_eq!(text(&editor, a), "alpha beta gamma\nalpha");
    let primary = *editor.window().selections.primary();
    assert_eq!((primary.mark, primary.cursor), (Some(17), 22));
    cursors_at(&mut editor, &[0]);
    editor.insert_register('a', true).unwrap();
    let primary = *editor.window().selections.primary();
    assert_eq!(
        (primary.cursor, primary.mark),
        (0, Some(5)),
        "the cursor before it"
    );
}

#[test]
fn a_copy_that_deletes_is_one_undo_step_and_hides_the_region() {
    let (mut editor, a, _) = two();
    editor.begin_undo_group();
    editor.copy_to_register('x', [6..11], None, true).unwrap();
    editor.end_undo_group();
    assert_eq!(text(&editor, a), "alpha gamma\n");
    assert!(!editor.window().selections.mark_active().is_active());
    editor.undo().unwrap();
    assert_eq!(text(&editor, a), "alpha beta gamma\n");
    editor.insert_register('x', false).unwrap();
    assert!(text(&editor, a).contains("beta "));
}

#[test]
fn several_cursors_keep_a_piece_each_or_get_them_joined() {
    let (mut editor, a, b) = two();
    copy(&mut editor, 'm', &[0..5, 6..10]).unwrap();
    editor.show(b);
    cursors_at(&mut editor, &[0, 4]);
    editor.insert_register('m', false).unwrap();
    assert_eq!(text(&editor, b), "alphaone betatwo three\n", "a piece each");
    cursors_at(&mut editor, &[0]);
    editor.insert_register('m', false).unwrap();
    assert!(text(&editor, b).starts_with("alpha\nbetaalpha"), "joined");
    assert_eq!(text(&editor, a), "alpha beta gamma\n");
}

#[test]
fn append_and_prepend_go_piece_to_piece_or_join_and_an_empty_one_is_set() {
    let (mut editor, _, _) = two();
    editor
        .copy_to_register('t', [6..10], Some(Direction::Forward), false)
        .unwrap();
    editor
        .copy_to_register('t', [10..16], Some(Direction::Forward), false)
        .unwrap();
    editor
        .copy_to_register('t', [0..6], Some(Direction::Backward), false)
        .unwrap();
    cursors_at(&mut editor, &[17]);
    editor.insert_register('t', false).unwrap();
    assert!(text(&editor, editor.window().buffer()).ends_with("\nalpha beta gamma"));
    copy(&mut editor, 'p', &[0..1, 6..7]).unwrap();
    editor
        .copy_to_register('p', [11..12], Some(Direction::Forward), false)
        .unwrap();
    cursors_at(&mut editor, &[0]);
    let id = editor.window().buffer();
    editor.insert_register('p', false).unwrap();
    assert!(text(&editor, id).starts_with("a\nbg"), "joined, then added");
}

#[test]
fn adding_to_a_place_or_inserting_one_or_jumping_to_text_says_so() {
    let (mut editor, a, _) = two();
    assert_eq!(
        editor.insert_register('q', false),
        Err(RegisterError::Empty('q'))
    );
    assert_eq!(editor.jump_to_register('q'), Err(RegisterError::Empty('q')));
    editor.point_to_register('q').unwrap();
    assert_eq!(
        editor.copy_to_register('q', [0..1], Some(Direction::Forward), false),
        Err(RegisterError::NotText('q'))
    );
    assert_eq!(
        editor.insert_register('q', false),
        Err(RegisterError::NotText('q'))
    );
    copy(&mut editor, 'q', &[0..1]).unwrap();
    assert_eq!(
        editor.jump_to_register('q'),
        Err(RegisterError::NotPlace('q'))
    );
    assert_eq!(text(&editor, a), "alpha beta gamma\n");
    assert_eq!(
        RegisterError::NotPlace('q').to_string(),
        "Register q does not hold a place"
    );
}

#[test]
fn a_place_follows_edits_undo_and_a_reload_and_a_jump_goes_there() {
    let (mut editor, a, b) = two();
    cursors_at(&mut editor, &[6]);
    editor.point_to_register('p').unwrap();
    let before = Replacement {
        range: 0..0,
        text: "my ",
    };
    editor.begin_undo_group();
    editor.apply_edits(a, &[before]).unwrap();
    editor.end_undo_group();
    let at_it = Replacement {
        range: 9..9,
        text: "new ",
    };
    editor.begin_undo_group();
    editor.apply_edits(a, &[at_it]).unwrap();
    editor.end_undo_group();
    editor.undo().unwrap();
    cursors_at(&mut editor, &[0, 4]);
    editor.show(b);
    editor.jump_to_register('p').unwrap();
    assert_eq!(
        cursor(&editor),
        (a, 9),
        "after `my `, before what was put at it"
    );
    assert_eq!(editor.window().selections.len(), 1);
    assert_eq!(
        editor.window().selections.primary().mark,
        Some(0),
        "the mark pushed where the cursor was in that buffer"
    );
    editor.registers.map(a, |offset| offset + 1);
    editor.jump_to_register('p').unwrap();
    assert_eq!(cursor(&editor), (a, 10), "a reload moves it");
}

#[test]
fn a_place_past_the_text_is_clipped_and_a_killed_buffer_s_says_so() {
    let (mut editor, a, b) = two();
    editor.show(b);
    cursors_at(&mut editor, &[13]);
    editor.point_to_register('b').unwrap();
    editor.show(a);
    cursors_at(&mut editor, &[16]);
    editor.point_to_register('a').unwrap();
    editor
        .apply_edits(
            a,
            &[Replacement {
                range: 0..17,
                text: "",
            }],
        )
        .unwrap();
    editor.jump_to_register('a').unwrap();
    assert_eq!(cursor(&editor), (a, 0));
    editor.kill_buffer(b);
    assert_eq!(editor.jump_to_register('b'), Err(RegisterError::BufferGone));
    assert_eq!(
        RegisterError::BufferGone.to_string(),
        "That register's buffer no longer exists"
    );
}

#[test]
fn a_file_still_loading_says_so_and_is_not_copied() {
    let mut editor = Editor::with_buffer(Buffer::visiting("/p/notes.md".into()));
    let refused = editor.copy_to_register('s', [0..0], None, false);
    assert_eq!(refused, Err(RegisterError::Loading));
    assert_eq!(
        RegisterError::Loading.to_string(),
        "The file is still loading"
    );
}

#[test]
fn text_is_never_copied_from_a_buffer_that_may_hold_secrets() {
    let (mut editor, a, _) = two();
    let secret = visiting(&mut editor, "/p/.env", "KEY=value\n");
    assert_eq!(
        editor.copy_to_register('s', [0..9], None, true),
        Err(RegisterError::Secret)
    );
    assert_eq!(text(&editor, secret), "KEY=value\n", "nothing deleted");
    assert_eq!(
        editor.insert_register('s', false),
        Err(RegisterError::Empty('s'))
    );
    // A place there is kept, and the person may go to it.
    cursors_at(&mut editor, &[4]);
    editor.point_to_register('s').unwrap();
    editor.show(a);
    assert_eq!(
        editor.for_agent(|editor| editor.jump_to_register('s')),
        Err(RegisterError::NotForAgent)
    );
    assert_eq!(cursor(&editor).0, a);
    editor.jump_to_register('s').unwrap();
    assert_eq!(cursor(&editor), (secret, 4));
}

#[test]
fn the_agent_copies_nothing_from_a_buffer_withheld_from_it() {
    let (mut editor, a, _) = two();
    editor.buffer_mut(a).unwrap().withhold_from_agents();
    assert_eq!(
        editor.for_agent(|editor| editor.copy_to_register('w', [0..5], None, false)),
        Err(RegisterError::Secret)
    );
    copy(&mut editor, 'w', &[0..5]).unwrap();
}

#[test]
fn a_read_only_buffer_keeps_the_copy_refuses_the_deletion_and_the_insertion() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a", "text\n"));
    let id = editor.add_internal_buffer("*Help*", Mode::Help);
    editor.set_internal_text(id, "read only\n");
    editor.show(id);
    let deleted = editor.copy_to_register('r', [0..4], None, true);
    assert!(matches!(deleted, Err(RegisterError::Edit(_))));
    assert_eq!(text(&editor, id), "read only\n");
    assert!(matches!(
        editor.insert_register('r', false),
        Err(RegisterError::Edit(_))
    ));
    let first = editor.window().buffer();
    assert_eq!(first, id);
    editor.registers.held.get(&'r').expect("the copy was kept");
}

#[test]
fn the_bounds_refuse_one_register_too_many_and_too_much_text() {
    let (mut editor, _, _) = two();
    for n in 0..MAX_REGISTERS {
        let name = char::from_u32(0x4e00 + u32::try_from(n).unwrap()).unwrap();
        editor.point_to_register(name).unwrap();
    }
    assert_eq!(editor.point_to_register('z'), Err(RegisterError::Full));
    editor.point_to_register('\u{4e00}').unwrap();
    let (mut editor, a, _) = two();
    let big = "x".repeat(kill::MAX_BYTES / 2 + 1);
    editor
        .apply_edits(
            a,
            &[Replacement {
                range: 0..0,
                text: &big,
            }],
        )
        .unwrap();
    copy(&mut editor, '1', &[0..big.len()]).unwrap();
    assert_eq!(
        copy(&mut editor, '2', &[0..big.len()]),
        Err(RegisterError::TooLarge)
    );
    copy(&mut editor, '1', &[0..big.len()]).unwrap();
    assert_eq!(
        editor.copy_to_register('1', [0..big.len()], Some(Direction::Forward), false),
        Err(RegisterError::TooLarge)
    );
    let held = editor.registers.held.get(&'1');
    assert!(
        matches!(held, Some(Held::Text(pieces)) if pieces[0].len() == big.len()),
        "a refused append leaves the register as it was"
    );
}

#[test]
fn the_list_shows_text_s_first_line_places_and_hides_a_secret_buffer_s_position() {
    let (mut editor, a, b) = two();
    assert_eq!(editor.registers_listing(), "No registers are set.\n");
    let long = format!("{}\nsecond\n", "y".repeat(70));
    editor
        .apply_edits(
            a,
            &[Replacement {
                range: 0..0,
                text: &long,
            }],
        )
        .unwrap();
    copy(&mut editor, 'l', &[0..long.len()]).unwrap();
    copy(&mut editor, ' ', &[71..77]).unwrap();
    cursors_at(&mut editor, &[78]);
    editor.point_to_register('p').unwrap();
    editor.show(b);
    editor.point_to_register('g').unwrap();
    let secret = visiting(&mut editor, "/p/.env", "KEY=value\nMORE=x\n");
    cursors_at(&mut editor, &[12]);
    editor.point_to_register('s').unwrap();
    editor.kill_buffer(b);
    let _ = secret;
    let listing = editor.registers_listing();
    let lines: Vec<&str> = listing.lines().collect();
    assert_eq!(
        lines,
        [
            "SPC: text: second",
            "g: a place in a buffer that no longer exists",
            &format!("l: text: {}\u{2026}", "y".repeat(60)),
            "p: a place in a:3",
            "s: a place in .env (not shown: it may hold secrets)",
        ]
    );
}

#[test]
fn debug_shows_only_how_many_registers() {
    let (mut editor, _, _) = two();
    copy(&mut editor, 'a', &[0..5]).unwrap();
    assert_eq!(
        format!("{:?}", editor.registers),
        "Registers { held: 1, .. }"
    );
}

#[test]
fn a_jump_to_a_place_out_of_view_centers_it() {
    let text: String = (0..100).map(|line| format!("line {line}\n")).collect();
    let mut editor = Editor::with_buffer(Buffer::from_text("a", &text));
    editor.set_view_size(crate::window::ViewSize::new(10, 40));
    let sixty = editor.current().1.text().line_start(60);
    cursors_at(&mut editor, &[sixty]);
    editor.point_to_register('r').unwrap();
    cursors_at(&mut editor, &[0]);
    editor.follow_cursor();
    assert_eq!(editor.top_row(), 0);
    editor.jump_to_register('r').unwrap();
    assert_eq!(editor.top_row(), 55);
}
