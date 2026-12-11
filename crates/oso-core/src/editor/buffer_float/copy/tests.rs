//! Tests of the floating terminal's copy in the float (ADR 0268, step 1): it takes the
//! terminal's place and gives it back, keeps the float's window and the one beneath, moves, and
//! is a window keys act in, with its region, isearch's matches and a jump's labels; leaving it
//! by another window closes it.
//!
//! Must not depend on: threads or the file system.

use super::super::tests::{RESULTS, editor_with};
use crate::buffer::{BufferId, Mode};
use crate::editor::{Editor, FloatRefused, JumpCells, MatchCells, Quit};
use crate::frame::{Bound, FloatPlace, Percent};
use crate::jump::Kind as JumpKind;
use crate::minibuffer::Kind;
use crate::selection::{MarkActive, Selection, SelectionSet};
use crate::window::{Screen, Scroll, WindowId};

/// The copy's text: twelve numbered lines.
const TEXT: &str = "zero\none\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\n";

/// An editor with the floating terminal shown in the float, the tiled window's id, the float's
/// window's, the terminal and its copy, which holds [`TEXT`] and shows nowhere yet.
fn floating() -> (Editor, [WindowId; 2], BufferId, BufferId) {
    let (mut editor, _) = editor_with("");
    let tiled = editor.window().id();
    let terminal = editor.add_terminal_buffer("*float-terminal*");
    editor.open_terminal_float(terminal, RESULTS).unwrap();
    let float = editor.window().id();
    let copy = editor.add_internal_buffer("*float-terminal* (copy)", Mode::TerminalCopy);
    editor.set_internal_text(copy, TEXT);
    (editor, [tiled, float], terminal, copy)
}

/// The same place as [`RESULTS`], at the top of the frame.
const TOP: FloatPlace = FloatPlace::Top {
    columns: Bound {
        max: 100,
        share: Percent::new(75),
        least: 0,
    },
    rows: Bound {
        max: 30,
        share: Percent::new(60),
        least: 0,
    },
};

#[test]
fn the_copy_takes_the_terminal_s_place_in_the_float_and_gives_it_back() {
    let (mut editor, [tiled, float], terminal, copy) = floating();
    let tiled_shows = editor.tiled().0.buffer();
    let layout = editor.buffer_float_layout().unwrap();
    editor.show_in_terminal_float(copy, RESULTS).unwrap();
    assert_eq!(editor.buffer_float(), Some(copy));
    assert_eq!(editor.window().id(), float, "the float's own window");
    assert_eq!(editor.window().buffer(), copy);
    assert_eq!(
        editor.buffer_float_layout(),
        Some(layout),
        "its place and size"
    );
    assert_eq!(editor.tiled().0.id(), tiled);
    assert_eq!(
        editor.tiled().0.buffer(),
        tiled_shows,
        "the window beneath untouched"
    );
    // A copy shown is not withheld from agents here: it follows its terminal, as the host keeps it.
    assert!(!editor.buffer(copy).unwrap().withheld_from_agents());
    editor.show_in_terminal_float(terminal, RESULTS).unwrap();
    assert_eq!(editor.buffer_float(), Some(terminal));
    assert_eq!(editor.window().id(), float);
    assert!(editor.current().1.is_terminal());
    assert_eq!(editor.tiled().0.buffer(), tiled_shows);
}

#[test]
fn only_a_terminal_or_its_copy_shows_there_and_with_none_open_it_opens() {
    let (mut editor, _, _, copy) = floating();
    let other = editor.add_internal_buffer("*results*", Mode::Fundamental);
    assert_eq!(
        editor.show_in_terminal_float(other, RESULTS),
        Err(FloatRefused::NotTerminal)
    );
    let gone = editor.add_internal_buffer("*gone* (copy)", Mode::TerminalCopy);
    drop(editor.remove_internal_buffer(gone));
    assert_eq!(
        editor.show_in_terminal_float(gone, RESULTS),
        Err(FloatRefused::NoBuffer)
    );
    editor.close_buffer_float();
    editor.show_in_terminal_float(copy, RESULTS).unwrap();
    assert_eq!(editor.buffer_float(), Some(copy));
    assert_eq!(editor.window().buffer(), copy);
}

#[test]
fn it_moves_with_its_window_and_point() {
    let (mut editor, [_, float], _, copy) = floating();
    editor.show_in_terminal_float(copy, RESULTS).unwrap();
    editor.restore_positions_in(float, SelectionSet::new(9), Scroll::default());
    let centred = editor.buffer_float_layout().unwrap();
    editor.show_in_terminal_float(copy, TOP).unwrap();
    let top = editor.buffer_float_layout().unwrap();
    assert!(top.outer.row < centred.outer.row);
    assert_eq!(top.inner.columns, centred.inner.columns);
    assert_eq!(editor.window().id(), float);
    assert_eq!(editor.window().selections.primary().cursor, 9);
}

#[test]
fn another_buffer_shown_beneath_closes_it_and_a_prompt_over_it_does_not() {
    let (mut editor, [tiled, float], _, copy) = floating();
    editor.show_in_terminal_float(copy, RESULTS).unwrap();
    // A prompt from it hides it, and it comes back with the copy.
    editor
        .open_prompt("M-x ", Kind::Text { history: None })
        .unwrap();
    editor.follow_cursor();
    assert!(editor.buffer_float_layout().is_none());
    assert_eq!(editor.quit(), Quit::Prompt);
    editor.follow_cursor();
    assert_eq!(editor.buffer_float(), Some(copy));
    assert_eq!(editor.window().id(), float);
    // `C-x b` answered from it shows the buffer beneath, which leaves the copy.
    let other = editor.add_internal_buffer("*other*", Mode::Fundamental);
    editor.show_in(tiled, other);
    editor.follow_cursor();
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(editor.window().id(), tiled);
    assert_eq!(editor.window().buffer(), other);
}

#[test]
fn its_region_is_drawn_in_it_and_not_beneath() {
    let (mut editor, [tiled, float], _, copy) = floating();
    editor.show_in_terminal_float(copy, RESULTS).unwrap();
    let region = Selection {
        mark: Some(0),
        ..Selection::at(8)
    };
    let mut set = SelectionSet::from_parts(vec![region], 0).unwrap();
    set.set_mark_active(MarkActive::Active);
    editor.restore_positions_in(float, set, Scroll::default());
    let (mut screen, mut cells) = (Screen::default(), Vec::new());
    editor.screen_of(float, &mut screen);
    assert!(
        !screen.rows().is_empty(),
        "the float's window is laid out as a tiled one"
    );
    editor.region_cells(float, &screen, &mut cells);
    let inner = editor.buffer_float_layout().unwrap().inner;
    assert_eq!(
        cells.first().map(|cell| (cell.row, cell.column)),
        Some((inner.row, inner.column))
    );
    editor.screen_of(tiled, &mut screen);
    editor.region_cells(tiled, &screen, &mut cells);
    assert!(cells.is_empty());
}

#[test]
fn isearch_runs_in_it_keeps_it_shown_and_goes_back_in_it() {
    let (mut editor, [_, float], _, copy) = floating();
    editor.show_in_terminal_float(copy, RESULTS).unwrap();
    editor.restore_positions_in(float, SelectionSet::new(5), Scroll::default());
    assert!(editor.isearch_begin(false, false));
    editor.isearch_add("seven");
    editor.follow_cursor();
    assert!(editor.buffer_float_layout().is_some());
    assert_eq!(editor.window().id(), float);
    assert_eq!(
        editor.window().selections.primary().cursor,
        TEXT.find("seven").unwrap() + 5
    );
    let (mut screen, mut matches) = (Screen::default(), MatchCells::default());
    editor.screen_of(float, &mut screen);
    editor.isearch_cells(float, &screen, &mut matches);
    assert_eq!(matches.current.len(), 1);
    // `C-g` gives it up: back where it began, in the float.
    while editor.isearch().is_some() {
        editor.quit();
    }
    editor.follow_cursor();
    assert_eq!(editor.buffer_float(), Some(copy));
    assert_eq!(editor.window().selections.primary().cursor, 5);
}

#[test]
fn a_jump_labels_its_lines_alone() {
    let (mut editor, [tiled, float], _, copy) = floating();
    editor.show_in_terminal_float(copy, RESULTS).unwrap();
    assert!(editor.jump_begin(JumpKind::LineStart, false));
    let (mut screen, mut cells) = (Screen::default(), JumpCells::default());
    editor.screen_of(float, &mut screen);
    editor.jump_cells(float, &screen, &mut cells);
    // Each line, and the empty one after the last line feed.
    assert_eq!(cells.labels.len(), TEXT.lines().count() + 1);
    editor.screen_of(tiled, &mut screen);
    editor.jump_cells(tiled, &screen, &mut cells);
    assert!(cells.labels.is_empty());
}

#[test]
fn the_search_of_its_lines_hides_it_and_it_comes_back() {
    let (mut editor, [_, float], _, copy) = floating();
    editor.show_in_terminal_float(copy, RESULTS).unwrap();
    editor.open_line_search("lines").unwrap();
    assert!(editor.buffer_float_layout().is_none());
    assert_eq!(editor.quit(), Quit::Prompt);
    editor.follow_cursor();
    assert_eq!(editor.buffer_float(), Some(copy));
    assert_eq!(editor.window().id(), float);
}
