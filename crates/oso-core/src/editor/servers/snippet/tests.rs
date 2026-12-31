//! Tests of filling in a snippet (ADR 0379): the selection at each stop, what ends it, one inside
//! another, an edit elsewhere, another window, a reload and undo.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use proptest::prelude::*;

use crate::buffer::{Buffer, Replacement};
use crate::editor::Editor;
use crate::frame::{CellRect, FrameSize, Way};
use crate::selection::{MarkActive, SelectionSet};
use crate::window::Screen;

/// Starts the snippet that covers `whole`, with a place for each of `stops`.
fn start(editor: &mut Editor, whole: std::ops::Range<usize>, stops: &[std::ops::Range<usize>]) {
    let stops: Vec<_> = (stops.iter()).map(|stop| vec![stop.clone()]).collect();
    editor.start_snippet(&[(whole, &stops)]);
}

/// An editor whose text is `// x` and a line with `add(aa, bb)` in it, being filled in.
fn filling() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.c", "// x\n  add(aa, bb);\n"));
    editor.current_mut().0.selections = SelectionSet::new(18);
    start(&mut editor, 7..18, &[4..6, 8..10, 11..11]);
    editor
}

fn selected(editor: &Editor) -> Option<String> {
    let selections = &editor.window().selections;
    (selections.mark_active().is_active()).then(|| {
        let range = selections.primary().range();
        editor.current().1.text().to_string()[range].to_owned()
    })
}

fn cursor(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

fn put(editor: &mut Editor, range: std::ops::Range<usize>, text: &str) {
    let id = editor.window().buffer();
    editor
        .apply_edits(id, &[Replacement { range, text }])
        .unwrap();
}

fn move_to(editor: &mut Editor, at: usize) {
    editor.current_mut().0.selections = SelectionSet::new(at);
    editor.follow_snippet();
}

#[test]
fn each_stop_is_selected_in_turn_and_the_end_has_the_cursor_alone() {
    let mut editor = filling();
    assert_eq!(selected(&editor).as_deref(), Some("aa"));
    assert_eq!(cursor(&editor), 13, "at its end");
    assert!(editor.snippet_next());
    assert_eq!(selected(&editor).as_deref(), Some("bb"));
    assert!(editor.snippet_previous());
    assert_eq!(selected(&editor).as_deref(), Some("aa"));
    assert!(editor.snippet_next() && editor.snippet_next());
    assert_eq!((selected(&editor), cursor(&editor)), (None, 18));
    assert!(!editor.snippet_filling());
    assert!(!editor.snippet_next() && !editor.snippet_previous() && !editor.snippet_quit());
}

#[test]
fn an_end_inside_the_text_takes_the_cursor_and_leaves_nothing_to_fill_in() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.py", "f()"));
    editor.current_mut().0.selections = SelectionSet::new(3);
    start(&mut editor, 0..3, std::slice::from_ref(&(2..2)));
    assert_eq!(cursor(&editor), 2);
    assert!(!editor.snippet_filling());
}

#[test]
fn quitting_keeps_the_text_and_the_cursor() {
    let mut editor = filling();
    assert!(editor.snippet_quit());
    assert_eq!((selected(&editor), cursor(&editor)), (None, 13));
    assert!(!editor.snippet_filling());
}

#[test]
fn it_ends_once_the_cursor_is_out_of_its_text() {
    let mut editor = filling();
    // In the name, and before the closer.
    for inside in [7, 9, 17] {
        move_to(&mut editor, inside);
        assert!(editor.snippet_filling(), "{inside}");
    }
    editor.snippet_next();
    assert_eq!(selected(&editor).as_deref(), Some("bb"), "it goes on");
    for outside in [6, 18, 0] {
        let mut editor = filling();
        move_to(&mut editor, outside);
        move_to(&mut editor, 13);
        assert!(!editor.snippet_filling(), "{outside}: over for good");
    }
}

#[test]
fn an_edit_elsewhere_keeps_the_stop_selected() {
    let mut editor = filling();
    put(&mut editor, 0..0, "#include <a>\n");
    assert_eq!(selected(&editor).as_deref(), Some("aa"));
    editor.snippet_next();
    assert_eq!(selected(&editor).as_deref(), Some("bb"));
    // A region the person made or moved is not brought back.
    let mut editor = filling();
    editor
        .current_mut()
        .0
        .selections
        .set_mark_active(MarkActive::Inactive);
    editor.follow_snippet();
    put(&mut editor, 0..0, "// y\n");
    assert_eq!(selected(&editor), None);
}

#[test]
fn it_waits_while_another_window_is_in_front() {
    let mut editor = filling();
    let first = editor.window().id();
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.split_window(Way::Down, false).unwrap();
    editor.other_window(1);
    assert_ne!(editor.window().id(), first);
    editor.follow_snippet();
    assert!(!editor.snippet_filling(), "its keys are off");
    editor.other_window(1);
    editor.follow_snippet();
    assert!(editor.snippet_filling(), "and on again");
}

#[test]
fn another_takes_its_place() {
    let mut editor = filling();
    start(&mut editor, 0..4, &[3..4, 4..4]);
    assert_eq!(selected(&editor).as_deref(), Some("x"));
    assert!(editor.snippet_next());
    assert_eq!(cursor(&editor), 4);
    assert!(!editor.snippet_filling());
}

/// The cells of the stops not yet reached, in the selected window.
fn framed(editor: &Editor) -> Vec<CellRect> {
    let id = editor.window().id();
    let (mut screen, mut out) = (Screen::default(), Vec::new());
    editor.screen_of(id, &mut screen);
    let area = editor.window_in_tree(id).unwrap().2.text;
    editor.snippet_cells(id, &screen, &mut out);
    (out.iter())
        .map(|cells| CellRect {
            row: cells.row - area.row,
            column: cells.column - area.column,
            ..*cells
        })
        .collect()
}

#[test]
fn the_stops_not_yet_reached_have_cells_and_the_others_none() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.c", "// x\n  add(aa, 日, );\n"));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.current_mut().0.selections = SelectionSet::new(22);
    // `add(aa, 日, )`, with an empty stop before the closer.
    start(&mut editor, 7..21, &[4..6, 8..11, 13..13, 14..14]);
    let cells = |column, columns| CellRect {
        row: 1,
        column,
        rows: 1,
        columns,
    };
    assert_eq!(framed(&editor), [cells(10, 2), cells(14, 0)]);
    // Each moves with what is typed before it.
    put(&mut editor, 11..13, "1");
    assert_eq!(framed(&editor), [cells(9, 2), cells(13, 0)]);
    editor.snippet_next();
    assert_eq!(framed(&editor), [cells(13, 0)]);
    editor.snippet_quit();
    assert!(framed(&editor).is_empty());
}

/// The line stays empty, but the frame is where the cursor will be.
#[test]
fn an_empty_stop_alone_on_a_line_has_its_frame_where_the_line_will_be_indented_to() {
    let text = "int f() {\n  while (a) {\n\n  }\n}\n";
    let mut editor = Editor::with_buffer(Buffer::from_text("a.c", text));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.current_mut().0.selections = SelectionSet::new(27);
    let id = editor.window().buffer();
    editor.set_buffer_mode(id, crate::buffer::Mode::C);
    // With no command after it, as where an answer puts one in.
    start(&mut editor, 12..28, &[7..8, 12..12]);
    let there = framed(&editor);
    assert_eq!(there[0].column, 4);
    assert_eq!((there[0].row, there[0].columns), (2, 0));
    assert_eq!(
        editor.current().1.text().to_string(),
        text,
        "nothing is put in"
    );
    // It follows what is typed above it, and is where the cursor then comes.
    put(&mut editor, 19..20, "count");
    editor.follow_snippet();
    let there = framed(&editor);
    editor.snippet_next();
    let (window, buffer) = editor.current();
    let at = buffer
        .text()
        .offset_to_point(window.selections.primary().cursor);
    assert_eq!((at.row, at.column), (2, there[0].column));
    assert!(there[0].column > 0);
}

#[test]
fn only_the_snippet_s_own_window_frames_them() {
    let mut editor = filling();
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    assert_eq!(framed(&editor).len(), 1);
    let first = editor.window().id();
    editor.split_window(Way::Down, false).unwrap();
    editor.other_window(1);
    assert_ne!(editor.window().id(), first);
    assert!(framed(&editor).is_empty(), "the same buffer beside it");
    editor.other_window(1);
    assert_eq!(framed(&editor).len(), 1);
}

#[test]
fn its_debug_says_nothing_of_its_text() {
    let editor = filling();
    let said = format!("{:?}", editor.servers.filling.last().unwrap());
    assert_eq!(said, "Filling { .. }");
}

/// [`filling`] with `tw(x, y)` put in over its first argument: `  add(tw(x, y), bb);`.
fn nested() -> Editor {
    let mut editor = filling();
    put(&mut editor, 11..13, "tw(x, y)");
    start(&mut editor, 11..19, &[3..4, 6..7, 8..8]);
    editor
}

#[test]
fn one_inside_another_is_filled_in_first_and_then_the_other_goes_on() {
    let mut editor = nested();
    let mut went = vec![selected(&editor)];
    for _ in 0..3 {
        assert!(editor.snippet_next());
        went.push(selected(&editor));
    }
    let shown = |text: &str| Some(text.to_owned());
    assert_eq!(went, [shown("x"), shown("y"), None, shown("bb")]);
    // Back to the argument that holds the call.
    assert!(editor.snippet_previous());
    assert_eq!(selected(&editor).as_deref(), Some("tw(x, y)"));
    // From the call's first stop to before the call, and then as with one alone.
    let mut editor = nested();
    assert!(editor.snippet_previous());
    assert_eq!((selected(&editor), cursor(&editor)), (None, 11));
    assert!(editor.snippet_previous());
    assert_eq!(selected(&editor).as_deref(), Some("tw(x, y)"));
}

#[test]
fn each_ends_where_the_cursor_leaves_it_and_c_g_ends_both() {
    // Past the call's closer, and in the other argument: only the inner one ends.
    for at in [19, 22] {
        let mut editor = nested();
        move_to(&mut editor, at);
        assert!(editor.snippet_filling(), "{at}");
        editor.snippet_next();
        assert_eq!(selected(&editor).as_deref(), Some("bb"), "{at}");
    }
    let mut editor = nested();
    move_to(&mut editor, 0);
    assert!(!editor.snippet_filling());
    let mut editor = nested();
    assert!(editor.snippet_quit());
    assert!(!editor.snippet_filling() && !editor.snippet_next());
}

#[test]
fn one_that_goes_in_elsewhere_takes_the_place_of_them_all() {
    let mut editor = nested();
    // Over the second argument, which is not where the cursor is.
    start(&mut editor, 21..23, &[0..1, 2..2]);
    assert_eq!(selected(&editor).as_deref(), Some("b"));
    editor.snippet_next();
    assert!(!editor.snippet_filling());
}

#[test]
fn the_stops_ahead_of_both_have_cells() {
    let mut editor = nested();
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    let cells = framed(&editor);
    let places: Vec<_> = (cells.iter())
        .map(|cell| (cell.column - cells[0].column, cell.columns))
        .collect();
    assert_eq!(places, [(0, 1), (4, 2)], "`y` and `bb`");
}

proptest! {
    /// Edits anywhere leave the inner one in the outer one's stop, each where it goes by itself, and
    /// one that ends the outer one ends both.
    #[test]
    fn edits_move_each_as_if_it_were_alone(
        edits in prop::collection::vec((0usize..30, 0usize..6, 0usize..4), 1..12),
    ) {
        let mut editor = nested();
        for (start, taken, put_in) in edits {
            let mut alone: Vec<_> = (editor.servers.filling.iter())
                .map(|filling| Some(filling.copies[0].clone()))
                .collect();
            let len = editor.current().1.text().len();
            let start = start.min(len);
            let range = start..(start + taken).min(len);
            let edit = crate::selection::OffsetEdit {
                start,
                old_len: range.len(),
                new_len: put_in,
            };
            for stops in &mut alone {
                *stops = stops.take().and_then(|mut stops| {
                    stops.follow(&super::stops::Moves::new(&[edit])).map(|_| stops)
                });
            }
            let text = "z".repeat(put_in);
            if editor.current().1.text().to_string()[range.clone()] == text {
                continue;
            }
            put(&mut editor, range, &text);
            let left: Vec<_> = alone.into_iter().map_while(|stops| stops).collect();
            let kept: Vec<_> = (editor.servers.filling.iter())
                .map(|filling| filling.copies[0].clone())
                .collect();
            prop_assert_eq!(&kept, &left);
            if let [outer, inner] = &kept[..] {
                let (stop, first) = (outer.current().next().unwrap(), inner.current().next().unwrap());
                prop_assert!(stop.start <= inner.whole().start && first.end <= stop.end);
            }
        }
    }
}
