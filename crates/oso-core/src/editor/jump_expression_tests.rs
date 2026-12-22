//! Tests of the actions on the expression at a jump's target (ADR 0116, as amended): what `w`,
//! `k`, `y` and `t` do, with several cursors and in other windows, their undo steps, what they
//! put in the kill ring and on the clipboard, and what they refuse. The line versions' are in
//! `jump_actions_tests`.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use super::test_buffers::secret_buffer;
use super::{Chose, Editor, JumpActionError, Status, YankError};
use crate::buffer::{Buffer, BufferId, EditError, Mode, ReadOnly};
use crate::display_map::TabWidth;
use crate::frame::{FrameSize, Way};
use crate::jump::Kind;
use crate::load::decode_all;
use crate::selection::{MAX_CURSORS, MarkActive, Selection, SelectionSet};
use crate::sexp::ScanError;
use crate::window::WindowId;

const KEYS: [char; 4] = ['w', 'k', 'y', 't'];

fn editor(text: &str) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", text));
    editor.set_frame_size(FrameSize {
        rows: 16,
        columns: 40,
    });
    editor
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

fn text_of(editor: &Editor, id: BufferId) -> String {
    editor.buffer(id).unwrap().text().to_string()
}

fn cursors(editor: &Editor) -> Vec<usize> {
    let set = &editor.window().selections;
    set.iter().map(|selection| selection.cursor).collect()
}

fn newest(editor: &Editor) -> Option<String> {
    editor.kill_ring().get(0).map(|entry| entry.joined())
}

fn line(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

fn at(editor: &mut Editor, offsets: &[usize]) {
    let parts = offsets.iter().map(|&at| Selection::at(at)).collect();
    editor.current_mut().0.selections = SelectionSet::from_parts(parts, 0).unwrap();
}

/// Shows a region from `mark` to `cursor` in the selected window.
fn region(editor: &mut Editor, mark: usize, cursor: usize) {
    let part = Selection {
        cursor,
        mark: Some(mark),
        goal: None,
    };
    let selections = &mut editor.current_mut().0.selections;
    *selections = SelectionSet::from_parts(vec![part], 0).unwrap();
    selections.set_mark_active(MarkActive::Active);
}

/// Types the label of the candidate at `start`, in `window` or the selected one, and gives
/// what its last key did.
fn choose(
    editor: &mut Editor,
    start: usize,
    window: Option<WindowId>,
) -> Result<Chose, JumpActionError> {
    let window = window.unwrap_or_else(|| editor.window().id());
    let jump = editor.jump().unwrap();
    let at = jump
        .candidates
        .iter()
        .position(|c| c.range.start == start && c.window == window)
        .unwrap_or_else(|| panic!("no candidate at {start}"));
    let label: Vec<char> = jump
        .labels
        .get(at)
        .unwrap()
        .iter()
        .map(|&key| char::from(jump.keys.byte(key)))
        .collect();
    let mut chose = Ok(Chose::NoSuch);
    for key in label {
        chose = editor.jump_choose(key);
    }
    chose
}

/// Jumps to `string`, arms `action`, and types the label of the match at `start`, in `window`
/// or the selected one.
fn act(
    editor: &mut Editor,
    action: char,
    (string, start): (&str, usize),
    window: Option<WindowId>,
) -> Result<Chose, JumpActionError> {
    assert!(editor.jump_begin(Kind::Char, false));
    editor.jump_add(string);
    editor.jump_show_labels();
    assert_eq!(editor.jump_choose(action), Ok(Chose::Armed));
    choose(editor, start, window)
}

/// `work` in one undo group, as the dispatcher runs a command.
fn as_command<T>(editor: &mut Editor, work: impl FnOnce(&mut Editor) -> T) -> T {
    editor.begin_undo_group();
    let done = work(editor);
    editor.end_undo_group();
    editor.note_command_ended(false);
    done
}

/// An editor of two windows, the selected one over "here\n" and the other, below, over
/// `there`, with the other's id and its buffer's.
fn two(there: Buffer) -> (Editor, WindowId, BufferId) {
    let mut editor = editor("here\n");
    let other = editor.split_window(Way::Down, false).unwrap();
    let first = editor.window().id();
    let id = editor.add_buffer(there);
    editor.select_window(other);
    editor.show(id);
    editor.select_window(first);
    (editor, other, id)
}

#[test]
fn w_copies_a_word_to_the_ring_and_the_clipboard_and_stays() {
    let mut editor = editor("one two three\n");
    assert!(editor.jump_begin(Kind::Char, false));
    editor.jump_add("tw");
    editor.jump_show_labels();
    assert_eq!(editor.jump_choose('w'), Ok(Chose::Armed));
    assert_eq!(line(&editor), "Jump: tw  [copy expression]");
    assert_eq!(choose(&mut editor, 4, None), Ok(Chose::Jumped));
    assert!(editor.jump().is_none());
    assert_eq!(text(&editor), "one two three\n");
    assert_eq!(cursors(&editor), [0]);
    let primary = editor.window().selections.primary();
    assert_eq!(primary.mark, None, "no mark pushed");
    assert_eq!(newest(&editor).as_deref(), Some("two"));
    let write = editor.take_clipboard_write().unwrap();
    assert_eq!((write.text(), write.secret), ("two".to_owned(), false));
}

#[test]
fn each_key_says_what_it_does_while_it_is_armed() {
    let mut editor = editor("one\n");
    assert!(editor.jump_begin(Kind::LineStart, false));
    for (key, name) in KEYS.into_iter().zip(["copy", "kill", "yank", "move"]) {
        assert_eq!(editor.jump_choose(key), Ok(Chose::Armed));
        assert_eq!(
            line(&editor),
            format!("Jump to a line  [{name} expression]")
        );
    }
}

#[test]
fn the_expression_is_a_symbol_a_bracketed_group_or_a_string_of_the_buffers_mode() {
    let code = "f(a_b, [c\n d]) \"x y\" z\n";
    for (string, start, expected) in [
        ("a_", 2, "a_b"),
        ("(", 1, "(a_b, [c\n d])"),
        ("[", 7, "[c\n d]"),
        ("\"x", 15, "\"x y\""),
        ("_b", 3, "_b"),
    ] {
        let mut buffer = Buffer::from_text("a.rs", code);
        assert!(buffer.set_mode(Mode::Rust));
        let mut editor = Editor::with_buffer(buffer);
        editor.set_frame_size(FrameSize {
            rows: 16,
            columns: 40,
        });
        assert_eq!(
            act(&mut editor, 'w', (string, start), None),
            Ok(Chose::Jumped)
        );
        assert_eq!(newest(&editor).as_deref(), Some(expected), "{string}");
    }
}

#[test]
fn k_kills_the_expression_in_one_undo_step_and_the_cursor_follows() {
    let mut editor = editor("one two three\n");
    at(&mut editor, &[9]);
    let chose = as_command(&mut editor, |editor| act(editor, 'k', ("two", 4), None));
    assert_eq!(chose, Ok(Chose::Jumped));
    assert_eq!(text(&editor), "one  three\n", "the spaces around it stay");
    assert_eq!(cursors(&editor), [6]);
    assert_eq!(newest(&editor).as_deref(), Some("two"));
    editor.undo().unwrap();
    assert_eq!(text(&editor), "one two three\n");
}

#[test]
fn an_actions_kill_is_an_entry_of_its_own() {
    let mut editor = editor("one two\n");
    as_command(&mut editor, |editor| {
        editor.kill(std::iter::once(0..1), crate::kill::Direction::Forward, true)
    })
    .unwrap();
    act(&mut editor, 'w', ("two", 4), None).unwrap();
    assert_eq!(newest(&editor).as_deref(), Some("two"));
    assert_eq!(editor.kill_ring().len(), 2);
}

#[test]
fn y_yanks_the_expression_at_every_cursor_as_c_u_c_y() {
    let mut editor = editor("a b\nc\n");
    at(&mut editor, &[0, 4]);
    assert_eq!(act(&mut editor, 'y', ("b", 2), None), Ok(Chose::Jumped));
    assert_eq!(text(&editor), "ba b\nbc\n");
    assert_eq!(cursors(&editor), [0, 5], "before what each yanked");
    let marks: Vec<_> = editor.window().selections.iter().map(|s| s.mark).collect();
    assert_eq!(marks, [Some(1), Some(6)]);
    assert!(!editor.window().selections.mark_active().is_active());
}

#[test]
fn t_moves_the_expression_to_the_cursor_in_one_undo_step() {
    let mut editor = editor("a (b c) d\n");
    let chose = as_command(&mut editor, |editor| act(editor, 't', ("(", 2), None));
    assert_eq!(chose, Ok(Chose::Jumped));
    assert_eq!(text(&editor), "(b c)a  d\n");
    assert_eq!(cursors(&editor), [0]);
    editor.undo().unwrap();
    assert_eq!(text(&editor), "a (b c) d\n", "the kill and the yank as one");
}

#[test]
fn y_and_t_replace_a_region_shown() {
    for (key, expected) in [('y', "two two\n"), ('t', "two \n")] {
        let mut editor = editor("one two\n");
        region(&mut editor, 0, 3);
        assert_eq!(act(&mut editor, key, ("two", 4), None), Ok(Chose::Jumped));
        assert_eq!(text(&editor), expected, "{key}");
    }
}

#[test]
fn an_indented_lines_start_gives_its_first_expression_without_the_indent() {
    let mut editor = editor("a\n    let x\n");
    assert!(editor.jump_begin(Kind::LineStart, false));
    editor.jump_choose('k').unwrap();
    assert_eq!(choose(&mut editor, 2, None), Ok(Chose::Jumped));
    assert_eq!(text(&editor), "a\n     x\n");
    assert_eq!(newest(&editor).as_deref(), Some("let"));
}

#[test]
fn with_no_expression_at_the_target_nothing_changes_and_it_says_why() {
    let content = "(a) b;\n\nnext\n";
    let ends = Err(JumpActionError::Expression(ScanError::EndsPrematurely));
    for key in KEYS {
        let mut editor = editor(content);
        // An older entry, which no yank may put in.
        act(&mut editor, 'w', ("next", 8), None).unwrap();
        editor.take_clipboard_write().unwrap();
        for (string, start, refused) in
            [(")", 2, ends), (";", 5, Err(JumpActionError::NoExpression))]
        {
            assert_eq!(act(&mut editor, key, (string, start), None), refused);
        }
        for start in [6, 7] {
            assert!(editor.jump_begin(Kind::LineEnd, false));
            editor.jump_choose(key).unwrap();
            assert_eq!(
                choose(&mut editor, start, None),
                Err(JumpActionError::NoExpression),
                "{key} at a line's end, not the next line's expression"
            );
        }
        assert!(editor.jump().is_none());
        assert_eq!(text(&editor), content, "{key}");
        assert_eq!(cursors(&editor), [0]);
        assert_eq!(editor.kill_ring().len(), 1, "{key}");
        assert!(editor.take_clipboard_write().is_none(), "{key}");
    }
    assert_eq!(
        JumpActionError::NoExpression.to_string(),
        "No expression there"
    );
    assert_eq!(
        JumpActionError::Expression(ScanError::EndsPrematurely).to_string(),
        "Containing expression ends prematurely"
    );
}

#[test]
fn a_key_of_the_other_case_takes_the_armed_ones_place() {
    let mut editor = editor("one two\n");
    assert!(editor.jump_begin(Kind::LineStart, false));
    editor.jump_choose('K').unwrap();
    editor.jump_choose('w').unwrap();
    assert_eq!(choose(&mut editor, 0, None), Ok(Chose::Jumped));
    assert_eq!(text(&editor), "one two\n", "copied, not killed");
    assert_eq!(newest(&editor).as_deref(), Some("one"));
}

#[test]
fn an_action_in_avy_isearch_ends_the_search_then_acts() {
    for (key, expected) in [
        ('w', "foo\nbar foo\n"),
        ('k', "foo\nbar \n"),
        ('t', "foofoo\nbar \n"),
    ] {
        let mut editor = editor("foo\nbar foo\n");
        editor.isearch_begin(false, false);
        editor.isearch_add("foo");
        let left = cursors(&editor);
        assert_eq!(left, [3]);
        assert!(editor.jump_begin(Kind::Isearch, false));
        assert_eq!(editor.jump_choose(key), Ok(Chose::Armed));
        assert_eq!(choose(&mut editor, 8, None), Ok(Chose::Jumped), "{key}");
        assert!(editor.isearch().is_none(), "{key}");
        assert_eq!(text(&editor), expected, "{key}");
        assert_eq!(cursors(&editor), left, "{key}: where the search left it");
        assert_eq!(newest(&editor).as_deref(), Some("foo"), "{key}");
    }
}

#[test]
fn k_and_y_reach_another_window_and_the_selected_one_stays() {
    let (mut editor, other, id) = two(Buffer::from_text("b", "x y\n"));
    let first = editor.window().id();
    act(&mut editor, 'k', ("y", 2), Some(other)).unwrap();
    assert_eq!(editor.window().id(), first);
    assert_eq!(text_of(&editor, id), "x \n");
    act(&mut editor, 'y', ("x", 0), Some(other)).unwrap();
    assert_eq!(text(&editor), "xhere\n");
    assert_eq!(text_of(&editor, id), "x \n");
}

#[test]
fn t_across_two_buffers_is_one_undo_step_in_each() {
    let (mut editor, other, id) = two(Buffer::from_text("b", "x y\n"));
    as_command(&mut editor, |editor| {
        act(editor, 't', ("y", 2), Some(other))
    })
    .unwrap();
    assert_eq!(
        (text(&editor), text_of(&editor, id)),
        ("yhere\n".into(), "x \n".into())
    );
    editor.undo().unwrap();
    assert_eq!(text(&editor), "here\n");
    editor.select_window(other);
    editor.undo().unwrap();
    assert_eq!(text(&editor), "x y\n");
}

#[test]
fn a_read_only_buffer_refuses_k_t_and_y_with_nothing_changed() {
    let mut editor = editor("x\n");
    let id = editor.add_internal_buffer("*Report*", Mode::Fundamental);
    editor.set_internal_text(id, "one two\n");
    editor.show(id);
    let refused = Err(JumpActionError::Edit(EditError::ReadOnly(
        ReadOnly::Internal,
    )));
    for key in ['k', 't', 'y'] {
        assert_eq!(act(&mut editor, key, ("two", 4), None), refused, "{key}");
        assert!(editor.jump().is_none());
        assert_eq!(text(&editor), "one two\n");
        assert!(editor.kill_ring().is_empty(), "{key}");
    }
    act(&mut editor, 'w', ("two", 4), None).unwrap();
    assert_eq!(
        newest(&editor).as_deref(),
        Some("two"),
        "a copy is no change"
    );
}

#[test]
fn t_into_a_read_only_buffer_kills_nothing_in_the_other_window() {
    let (mut editor, other, id) = two(Buffer::from_text("b", "x y\n"));
    let report = editor.add_internal_buffer("*Report*", Mode::Fundamental);
    editor.set_internal_text(report, "r\n");
    editor.show(report);
    assert_eq!(
        act(&mut editor, 't', ("y", 2), Some(other)),
        Err(JumpActionError::Edit(EditError::ReadOnly(
            ReadOnly::Internal
        )))
    );
    assert_eq!(text_of(&editor, id), "x y\n", "the source kept it");
    assert!(editor.kill_ring().is_empty());
    assert!(editor.take_clipboard_write().is_none());
}

#[test]
fn k_in_a_buffer_still_loading_is_refused() {
    let mut loading = Buffer::visiting(std::path::PathBuf::from("/nowhere/notes.txt"));
    assert!(loading.loading().is_some());
    loading.judge_secret(Some(&[std::path::PathBuf::from("/nowhere/notes.txt")]));
    let (mut editor, other, _) = two(loading);
    assert!(editor.jump_begin(Kind::LineStart, false));
    editor.jump_choose('k').unwrap();
    assert_eq!(
        choose(&mut editor, 0, Some(other)),
        Err(JumpActionError::Edit(EditError::ReadOnly(
            ReadOnly::Loading
        )))
    );
    assert!(editor.kill_ring().is_empty());
}

#[test]
fn an_expression_from_a_buffer_that_may_hold_secrets_is_secret_and_marks_where_it_goes() {
    for (key, left) in [('w', "token=x\n"), ('y', "token=x\n"), ('t', "token=\n")] {
        let mut secret = secret_buffer();
        secret.apply_load(decode_all(b"token=x\n", TabWidth::default()));
        let (mut editor, other, id) = two(secret);
        act(&mut editor, key, ("x", 6), Some(other)).unwrap();
        assert!(editor.kill_ring().get(0).unwrap().is_secret(), "{key}");
        assert!(
            editor.take_clipboard_write().unwrap().secret,
            "{key}: marked concealed"
        );
        assert_eq!(text_of(&editor, id), left, "{key}");
        let yanked = key != 'w';
        assert_eq!(text(&editor), if yanked { "xhere\n" } else { "here\n" });
        assert_eq!(editor.current().1.is_secret(), yanked, "{key}");
    }
}

#[test]
fn y_and_t_past_what_a_yank_may_insert_at_every_cursor_change_nothing() {
    use crate::kill::MAX_YANK;
    // A word that fills a yank at every cursor exactly, then one byte more.
    let fits = MAX_YANK / MAX_CURSORS;
    for (word, refused) in [(fits + 1, true), (fits, false)] {
        let start = word + 1;
        let text = format!("{}\n{}\n", "x".repeat(word), "y".repeat(MAX_CURSORS));
        let mut editor = editor(&text);
        let many: Vec<usize> = (start..start + MAX_CURSORS).collect();
        at(&mut editor, &many);
        for key in ['t', 'y'] {
            assert!(editor.jump_begin(Kind::LineStart, false));
            editor.jump_choose(key).unwrap();
            let chose = choose(&mut editor, 0, None);
            if !refused {
                assert_eq!(chose, Ok(Chose::Jumped), "{key} at the limit");
                break;
            }
            assert_eq!(
                chose,
                Err(JumpActionError::Yank(YankError::TooMuch)),
                "{key}"
            );
            assert_eq!(text_of(&editor, editor.window().buffer()), text, "{key}");
            assert!(editor.kill_ring().is_empty(), "{key}");
        }
    }
}
