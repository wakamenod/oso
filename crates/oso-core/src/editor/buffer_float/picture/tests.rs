//! Tests of a picture's file in the buffer float (ADR 0325): what shows and what is refused, its
//! place beside the side window, turning to another picture, and a prompt over it.
//!
//! Must not depend on: threads or the file system.

use std::path::PathBuf;

use crate::buffer::{Buffer, BufferId, Mode};
use crate::editor::{Editor, FloatRefused, Quit};
use crate::frame::{Bound, Cards, FloatFamily, FloatPlace, FrameSize, Percent, PixelGrid, Way};
use crate::minibuffer::Kind;

/// `columns` by `rows` cells, as the host says how large the viewer is.
const fn sized(columns: usize, rows: usize) -> FloatPlace {
    const fn cells(max: usize) -> Bound {
        Bound {
            max,
            share: Percent::new(100),
            least: 0,
        }
    }
    FloatPlace::Centred {
        columns: cells(columns),
        rows: cells(rows),
    }
}

/// An editor of 42 rows by `columns` on a file's buffer.
fn editor(columns: usize) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
    editor.set_frame_size(FrameSize { rows: 42, columns });
    editor
}

/// The buffer of the file `name`, loaded and judged to hold no secret.
fn picture(editor: &mut Editor, name: &str) -> BufferId {
    let path = PathBuf::from(format!("/pictures/{name}"));
    let mut buffer = Buffer::visiting(path.clone());
    buffer.finish_empty();
    buffer.judge_secret(Some(&[path]));
    editor.add_buffer(buffer)
}

#[test]
fn a_picture_shows_in_the_float_which_turns_to_another_in_the_same_window() {
    let mut editor = editor(200);
    let tiled = editor.window().id();
    let (one, two) = (picture(&mut editor, "1.png"), picture(&mut editor, "2.png"));
    editor.open_picture_float(one, sized(80, 20)).unwrap();
    assert_eq!(editor.buffer_float(), Some(one));
    assert_eq!(editor.buffer_float_family(), FloatFamily::Picture);
    assert!(editor.buffer(one).unwrap().withheld_from_agents());
    let window = editor.window().id();
    let regions = editor.buffer_float_layout().unwrap();
    assert_eq!((regions.inner.columns, regions.inner.rows), (80, 20));

    editor.open_picture_float(two, sized(80, 20)).unwrap();
    assert_eq!(editor.buffer_float(), Some(two));
    assert_eq!(editor.window().id(), window, "it turns in its own window");
    assert_eq!(editor.buffer_float_layout(), Some(regions));
    editor.follow_cursor();
    assert_eq!(editor.buffer_float(), Some(two), "it stays after a command");

    // A prompt from it hides it, and it comes back.
    editor
        .open_prompt("Scale: ", Kind::Text { history: None })
        .unwrap();
    assert_eq!(editor.buffer_float_layout(), None);
    assert_eq!(editor.quit(), Quit::Prompt);
    assert_eq!(editor.window().id(), window);

    editor.close_buffer_float();
    assert_eq!(editor.window().id(), tiled);
    assert!(editor.buffer(one).is_some(), "its buffers are its owner's");
}

#[test]
fn only_a_picture_that_holds_no_secret_shows() {
    let mut editor = editor(200);
    let place = sized(80, 20);
    let text = editor.window().buffer();
    assert_eq!(
        editor.open_picture_float(text, place),
        Err(FloatRefused::NotPicture)
    );
    let internal = editor.add_internal_buffer("*results*", Mode::Fundamental);
    assert_eq!(
        editor.open_picture_float(internal, place),
        Err(FloatRefused::NotPicture)
    );
    // Not loaded, so not judged.
    let loading = editor.add_buffer(Buffer::visiting(PathBuf::from("/pictures/1.png")));
    assert_eq!(
        editor.open_picture_float(loading, place),
        Err(FloatRefused::Secret)
    );
    let gone = picture(&mut editor, "2.png");
    editor.kill_buffer(gone);
    assert_eq!(
        editor.open_picture_float(gone, place),
        Err(FloatRefused::NoBuffer)
    );
    assert_eq!(editor.buffer_float(), None);
    // A file's buffer shows in no other float.
    let file = picture(&mut editor, "3.png");
    assert_eq!(
        editor.open_buffer_float(file, place),
        Err(FloatRefused::NotInternal)
    );
}

#[test]
fn its_place_leaves_the_side_window_free_while_there_is_room_beside_it() {
    let mut editor = editor(200);
    let whole = editor.float_anchor(FloatFamily::Picture);
    assert_eq!(whole, editor.float_anchor(FloatFamily::View), "no pane");

    let spaces = editor.add_internal_buffer("*Spaces*", Mode::Fundamental);
    let side = editor.show_side_window(spaces, 40);
    let pane = editor.frame().regions(side).unwrap().outer();
    let view = editor.float_anchor(FloatFamily::View);
    let anchor = editor.float_anchor(FloatFamily::Picture);
    assert_eq!(view.column, 0, "a view is over the pane");
    assert!(anchor.column >= pane.column + pane.columns);
    assert_eq!(
        anchor.column + anchor.columns,
        view.column + view.columns,
        "to the editing area's end"
    );
    let file = picture(&mut editor, "1.png");
    editor.open_picture_float(file, sized(500, 500)).unwrap();
    let outer = editor.buffer_float_layout().unwrap().outer;
    assert!(outer.column >= anchor.column);
    assert!(outer.column + outer.columns <= anchor.column + anchor.columns);
    // As large as its room, it keeps the rows above and below its text that its words are on.
    let most = editor.buffer_float_layout().unwrap().inner;
    let (columns, rows) = editor.picture_float_room();
    assert_eq!((columns, rows), (most.columns, most.rows - 2));
    editor
        .open_picture_float(file, sized(columns, rows))
        .unwrap();
    let regions = editor.buffer_float_layout().unwrap();
    let (outer, inner) = (regions.outer, regions.inner);
    assert_eq!((inner.columns, inner.rows), (columns, rows));
    assert_eq!((inner.row, outer.rows), (outer.row + 1, inner.rows + 2));

    // Beside the pane are fewer than 44 columns: over it, as any view.
    for columns in (60..110).rev() {
        editor.set_frame_size(FrameSize { rows: 42, columns });
        let Some(pane) = (editor.frame().regions(side)).filter(|pane| pane.has_cells()) else {
            break;
        };
        let pane = pane.outer();
        let beside = columns - (pane.column + pane.columns);
        let over = editor.float_anchor(FloatFamily::Picture).column == 0;
        assert_eq!(over, beside < 44, "{columns} columns, {beside} beside");
    }
}

/// Under cards the gaps between windows take cells, and the float is on its first window's grid:
/// the largest is inside the windows all the same, as far from one side as from the other.
#[test]
fn under_cards_the_largest_stays_within_the_windows() {
    let mut editor = editor(170);
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    editor.set_cards(Some(Cards {
        gap: 12,
        padding: 8,
        sides: 8,
    }));
    editor.set_surface(1700, 860);
    let file = picture(&mut editor, "1.png");
    for pane in [false, true] {
        if pane {
            let spaces = editor.add_internal_buffer("*Spaces*", Mode::Fundamental);
            editor.show_side_window(spaces, 40);
        }
        for split in [false, true] {
            let other = split.then(|| editor.split_window(Way::Across, false).unwrap());
            editor.open_picture_float(file, sized(500, 500)).unwrap();
            let outer = editor.buffer_float_layout().unwrap().outer;
            let side = editor.side_window();
            // A window's and the float's left and right, in pixels.
            let px = |from: u32, column: usize| from as usize + column * 10;
            let windows = (editor.frame().windows().iter())
                .filter(|(id, _)| Some(*id) != side)
                .map(|(_, regions)| {
                    let body = regions.body();
                    let [x, _] = editor.frame().origin_at(body.row, body.column);
                    (px(x, body.column), px(x, body.column + body.columns))
                })
                .reduce(|one, other| (one.0.min(other.0), one.1.max(other.1)))
                .unwrap();
            let [x, _] = editor.float_origin(FloatFamily::Picture);
            let (left, right) = (px(x, outer.column), px(x, outer.column + outer.columns));
            let free = (left - windows.0, windows.1.checked_sub(right));
            let free = (free.0, free.1.expect("it ends within the windows"));
            assert!(
                free.0.abs_diff(free.1) <= 40,
                "pane {pane}, split {split}: {free:?}"
            );
            editor.close_buffer_float();
            if let Some(other) = other {
                editor.select_window(other);
                editor.delete_window().unwrap();
            }
        }
    }
}
