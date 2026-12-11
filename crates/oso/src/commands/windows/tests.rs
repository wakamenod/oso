//! The window commands through the registry: what each changes, what it says when it cannot,
//! and that none runs inside a prompt (ADR 0112).
//!
//! Must not depend on: `app`, winit or the GPU.

use crate::commands::tests::run;
use oso_core::buffer::Buffer;
use oso_core::command::Args;
use oso_core::editor::Editor;
use oso_core::frame::FrameSize;
use oso_core::minibuffer::Kind;
use oso_core::window::WindowId;

fn editor() -> Editor {
    let text: String = (0..50).map(|i| format!("line {i}\n")).collect();
    let mut editor = Editor::with_buffer(Buffer::from_text("test", &text));
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 81,
    });
    editor
}

/// Runs `name`, which must work.
fn ok(editor: &mut Editor, name: &str, args: Args) {
    assert_eq!(run(editor, name, args).0, Ok(()), "{name}");
}

fn ids(editor: &Editor) -> Vec<WindowId> {
    editor.frame().windows().iter().map(|(id, _)| *id).collect()
}

fn selected(editor: &Editor) -> WindowId {
    editor.window().id()
}

#[test]
fn every_split_selects_the_new_window_below_or_at_the_right() {
    let mut editor = editor();
    for name in [
        "split-window-below",
        "split-window-right",
        "split-window-below-and-select",
        "split-window-right-and-select",
    ] {
        editor.delete_other_windows();
        let (result, effects) = run(&mut editor, name, Args::NONE);
        assert_eq!(result, Ok(()), "{name}");
        assert!(effects.redraw, "{name}");
        assert_eq!(ids(&editor).len(), 2, "{name}");
        assert_eq!(selected(&editor), ids(&editor)[1], "{name}: the new one");
    }
}

#[test]
fn a_split_too_small_says_so() {
    let mut editor = editor();
    editor.set_frame_size(FrameSize {
        rows: 6,
        columns: 81,
    });
    let (result, effects) = run(&mut editor, "split-window-below", Args::NONE);
    assert_eq!(result, Err("Window too small for splitting".to_owned()));
    assert!(!effects.redraw);
    assert_eq!(ids(&editor).len(), 1);
}

#[test]
fn deleting_the_sole_window_is_refused_and_deleting_the_others_of_it_does_nothing() {
    let mut editor = editor();
    let (result, _) = run(&mut editor, "delete-window", Args::NONE);
    assert_eq!(result, Err("Attempt to delete the sole window".to_owned()));
    let (result, effects) = run(&mut editor, "delete-other-windows", Args::NONE);
    assert_eq!(result, Ok(()));
    assert!(!effects.redraw);

    ok(&mut editor, "split-window-below", Args::NONE);
    ok(&mut editor, "split-window-right", Args::NONE);
    let (result, effects) = run(&mut editor, "delete-window", Args::NONE);
    assert_eq!((result, effects.redraw), (Ok(()), true));
    assert_eq!(ids(&editor).len(), 2);
    let (result, effects) = run(&mut editor, "delete-other-windows", Args::NONE);
    assert_eq!((result, effects.redraw), (Ok(()), true));
    assert_eq!(ids(&editor).len(), 1);
}

#[test]
fn other_window_takes_a_count_and_redraws_only_when_it_moves() {
    let mut editor = editor();
    let (_, effects) = run(&mut editor, "other-window", Args::NONE);
    assert!(!effects.redraw, "one window");
    ok(&mut editor, "split-window-below", Args::NONE);
    ok(&mut editor, "split-window-below", Args::NONE);
    let order = ids(&editor);
    assert_eq!(selected(&editor), order[2], "the last split's new window");
    let (_, effects) = run(&mut editor, "other-window", Args::NONE);
    assert!(effects.redraw);
    assert_eq!(selected(&editor), order[0], "around the end");
    ok(&mut editor, "other-window", Args::numeric(-2));
    assert_eq!(selected(&editor), order[1]);
    let (_, effects) = run(&mut editor, "other-window", Args::numeric(3));
    assert!(!effects.redraw, "all the way around");
    for count in [isize::MIN, isize::MAX, 0] {
        assert_eq!(
            run(&mut editor, "other-window", Args::numeric(count)).0,
            Ok(())
        );
    }
}

#[test]
fn windmove_says_when_no_window_is_there() {
    let mut editor = editor();
    ok(&mut editor, "split-window-right", Args::NONE);
    let order = ids(&editor);
    assert_eq!(selected(&editor), order[1], "the new window at the right");
    for (name, message) in [
        ("windmove-right", "No window right from selected window"),
        ("windmove-up", "No window up from selected window"),
        ("windmove-down", "No window down from selected window"),
    ] {
        let (result, effects) = run(&mut editor, name, Args::NONE);
        assert_eq!(result, Err(message.to_owned()));
        assert!(!effects.redraw);
    }
    let (result, effects) = run(&mut editor, "windmove-left", Args::NONE);
    assert_eq!((result, effects.redraw), (Ok(()), true));
    assert_eq!(selected(&editor), order[0]);
    assert_eq!(
        run(&mut editor, "windmove-left", Args::NONE).0,
        Err("No window left from selected window".to_owned())
    );
}

#[test]
fn windmove_swap_states_trade_places_and_keep_the_selected_window_selected() {
    let mut editor = editor();
    ok(&mut editor, "split-window-right", Args::NONE);
    let order = ids(&editor);
    let me = selected(&editor);
    assert_eq!(me, order[1], "the new window at the right");
    for (name, message) in [
        (
            "windmove-swap-states-right",
            "No window right from selected window",
        ),
        (
            "windmove-swap-states-up",
            "No window up from selected window",
        ),
        (
            "windmove-swap-states-down",
            "No window down from selected window",
        ),
    ] {
        let (result, effects) = run(&mut editor, name, Args::NONE);
        assert_eq!(result, Err(message.to_owned()));
        assert!(!effects.redraw);
    }
    let (result, effects) = run(&mut editor, "windmove-swap-states-left", Args::NONE);
    assert_eq!((result, effects.redraw), (Ok(()), true));
    assert_eq!(ids(&editor), [order[1], order[0]]);
    assert_eq!(selected(&editor), me, "the selection went with its buffer");
    editor
        .open_prompt("Name: ", Kind::Text { history: None })
        .unwrap();
    for name in [
        "windmove-swap-states-left",
        "windmove-swap-states-right",
        "windmove-swap-states-up",
        "windmove-swap-states-down",
    ] {
        let (result, effects) = run(&mut editor, name, Args::NONE);
        assert_eq!(
            result,
            Err("Can't swap window with the minibuffer".to_owned()),
            "{name}: as Emacs says it"
        );
        assert!(!effects.redraw, "{name}");
    }
    assert_eq!(ids(&editor), [order[1], order[0]]);
}

#[test]
fn resizing_moves_by_the_count_and_says_when_nothing_can() {
    let mut editor = editor();
    let rows = |editor: &Editor| editor.tiled_regions().text.rows;
    let columns = |editor: &Editor| editor.tiled_regions().text.columns;
    let (result, _) = run(&mut editor, "enlarge-window", Args::NONE);
    assert_eq!(result, Err("Cannot enlarge the window".to_owned()));
    let (result, _) = run(&mut editor, "shrink-window-horizontally", Args::NONE);
    assert_eq!(result, Err("Cannot shrink the window".to_owned()));
    ok(&mut editor, "split-window-below", Args::NONE);
    ok(&mut editor, "split-window-right", Args::NONE);
    let (before_rows, before_columns) = (rows(&editor), columns(&editor));
    let (result, effects) = run(&mut editor, "enlarge-window", Args::numeric(3));
    assert_eq!((result, effects.redraw), (Ok(()), true));
    assert_eq!(rows(&editor), before_rows + 3);
    ok(&mut editor, "shrink-window", Args::numeric(2));
    assert_eq!(rows(&editor), before_rows + 1);
    ok(&mut editor, "shrink-window", Args::numeric(-1));
    assert_eq!(rows(&editor), before_rows + 2, "a negative count enlarges");
    ok(&mut editor, "enlarge-window-horizontally", Args::numeric(4));
    assert_eq!(columns(&editor), before_columns + 4);
    ok(&mut editor, "shrink-window-horizontally", Args::numeric(5));
    assert_eq!(columns(&editor), before_columns - 1);
    let (result, effects) = run(&mut editor, "enlarge-window", Args::numeric(0));
    assert_eq!((result, effects.redraw), (Ok(()), false));
    for count in [isize::MIN, isize::MAX] {
        let _ = run(&mut editor, "enlarge-window", Args::numeric(count));
        let _ = run(
            &mut editor,
            "shrink-window-horizontally",
            Args::numeric(count),
        );
    }
    let (result, effects) = run(&mut editor, "balance-windows", Args::NONE);
    assert_eq!((result, effects.redraw), (Ok(()), true));
    let (_, effects) = run(&mut editor, "balance-windows", Args::NONE);
    assert!(!effects.redraw, "already balanced");
}

#[test]
fn no_window_command_runs_inside_a_prompt() {
    let mut editor = editor();
    ok(&mut editor, "split-window-below", Args::NONE);
    editor
        .open_prompt("Name: ", Kind::Text { history: None })
        .unwrap();
    let before = ids(&editor);
    for name in [
        "split-window-below",
        "split-window-right",
        "split-window-below-and-select",
        "split-window-right-and-select",
        "delete-window",
        "delete-other-windows",
        "other-window",
        "balance-windows",
        "enlarge-window",
        "shrink-window",
        "enlarge-window-horizontally",
        "shrink-window-horizontally",
        "windmove-left",
        "windmove-right",
        "windmove-up",
        "windmove-down",
        "winner-undo",
        "winner-redo",
    ] {
        let (result, effects) = run(&mut editor, name, Args::NONE);
        assert_eq!(result, Err("Not in the minibuffer".to_owned()), "{name}");
        assert!(!effects.redraw, "{name}");
    }
    assert_eq!(ids(&editor), before);
}

#[test]
fn in_the_browser_area_c_x_1_2_and_3_act_inside_the_area() {
    let mut editor = editor();
    let first = selected(&editor);
    let page = editor.add_page_buffer("example.com");
    let area = editor.place_page(page).unwrap().window();
    editor.select_window(area);
    let (result, effects) = run(&mut editor, "split-window-below", Args::NONE);
    assert_eq!(result, Ok(()));
    assert!(effects.redraw);
    let below = selected(&editor);
    let (result, _) = run(&mut editor, "split-window-right", Args::NONE);
    assert_eq!(result, Ok(()));
    let right = selected(&editor);
    assert_eq!(editor.area_windows(), [area, below, right]);
    assert_eq!(ids(&editor), [first, area, below, right]);
    let (result, effects) = run(&mut editor, "delete-other-windows", Args::NONE);
    assert_eq!(result, Ok(()));
    assert!(effects.redraw);
    assert_eq!(editor.area_windows(), [right]);
    assert_eq!(ids(&editor), [first, right], "the tree's window stays");
    assert_eq!(selected(&editor), right);
    // `C-x 0` on its last window hides the area.
    ok(&mut editor, "delete-window", Args::NONE);
    assert_eq!(ids(&editor), [first]);
}

/// Runs `name` as the dispatcher does, between a command's beginning and its end.
fn command(editor: &mut Editor, name: &str) -> (Result<(), String>, bool) {
    editor.begin_command();
    let (result, effects) = run(editor, name, Args::NONE);
    editor.end_command();
    (result, effects.redraw)
}

#[test]
fn winner_undo_and_redo_go_back_and_forth_and_say_why_they_cannot() {
    let mut editor = editor();
    assert_eq!(
        command(&mut editor, "winner-undo"),
        (
            Err("No further window configuration undo information".to_owned()),
            false
        )
    );
    assert_eq!(
        command(&mut editor, "winner-redo"),
        (
            Err("Previous command was not a `winner-undo'".to_owned()),
            false
        )
    );
    assert_eq!(command(&mut editor, "split-window-right").0, Ok(()));
    let two = ids(&editor);
    assert_eq!(command(&mut editor, "delete-other-windows").0, Ok(()));
    assert_eq!(command(&mut editor, "winner-undo"), (Ok(()), true));
    assert_eq!(ids(&editor), two);
    assert_eq!(command(&mut editor, "winner-redo"), (Ok(()), true));
    assert_eq!(ids(&editor).len(), 1);
}
