//! Cards on the editor (ADR 0298, "Pixel gaps"): laid out from the surface's pixels while they
//! are on, each window on a grid of its own, a docked window on its host's, and the one grid
//! back as it was once they are off; the IME, the floats and a pixel through the selected
//! window's grid.
//!
//! Must not depend on: the host; plain editors.

use crate::buffer::{Buffer, Mode};
use crate::editor::Editor;
use crate::frame::{Cards, FloatFamily, FloatPlace, FrameSize, PixelGrid, Way};
use crate::minibuffer::Kind;
use crate::window::DockSlot;

const CARDS: Cards = Cards {
    gap: 12,
    padding: 8,
    sides: 8,
};

fn editor() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("*claude: s*", "one\ntwo\n"));
    editor.set_frame_size(FrameSize {
        rows: 39,
        columns: 98,
    });
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    editor
}

#[test]
fn cards_lay_the_frame_out_from_its_pixels_and_off_gives_the_one_grid_back() {
    let mut editor = editor();
    let before = editor.frame().clone();
    editor.set_cards(Some(CARDS));
    assert_eq!(editor.frame().cards(), None, "no surface yet: the one grid");
    editor.set_surface(1000, 800);
    assert_eq!(editor.frame().cards(), Some(CARDS));
    assert_eq!(
        editor.frame().size(),
        FrameSize {
            rows: 37,
            columns: 97,
        }
    );
    let regions = *editor.frame().regions(editor.window().id()).unwrap();
    assert_eq!(regions.origin(), [20, 20]);
    assert_eq!(regions.divider, None);
    editor.set_cards(None);
    editor.set_frame_size(before.size());
    assert_eq!(*editor.frame(), {
        let mut back = before;
        back.set_surface(1000, 800);
        back
    });
}

#[test]
fn a_docked_window_is_on_its_host_s_grid() {
    let mut editor = editor();
    editor.set_cards(Some(CARDS));
    editor.set_surface(1000, 800);
    editor.split_window(Way::Across, false).unwrap();
    let host = editor.window().buffer();
    let input = editor.add_buffer(Buffer::from_text("*compose: s*", ""));
    editor.set_dock(host, DockSlot::Composer, Some(input));
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    let frame = editor.frame();
    let [host, composer] = [editor.window().id(), composer].map(|id| *frame.regions(id).unwrap());
    assert!(composer.has_cells());
    assert_eq!(composer.origin(), host.origin());
    let other = (frame.windows().iter())
        .find(|(_, regions)| regions.origin() != host.origin() && regions.has_cells())
        .map(|(id, _)| *id);
    assert!(other.is_some(), "the other window has its own grid");
}

#[test]
fn the_ime_floats_and_a_pixel_go_through_the_selected_window_s_grid() {
    let mut editor = editor();
    editor.set_cards(Some(CARDS));
    editor.set_surface(1000, 800);
    editor.split_window(Way::Across, false).unwrap();
    let grid = PixelGrid::new(10.0, 20.0);
    for _ in 0..2 {
        editor.other_window(1);
        let regions = editor.tiled_regions();
        let [x, y] = regions.origin();
        assert_eq!(editor.selected_origin(), [x, y]);
        // The cursor is at the text's first cell, on the window's own grid.
        let area = editor.cursor_area(grid).unwrap();
        let text = regions.text;
        assert_eq!(
            [area.x, area.y],
            [
                x as f32 + text.column as f32 * 10.0,
                y as f32 + text.row as f32 * 20.0
            ]
        );
        let middle = |start: f32, size: f32| f64::from(start + size / 2.0);
        let cell = editor.frame().cell_at(
            grid,
            middle(area.x, area.width),
            middle(area.y, area.height),
        );
        assert_eq!(cell, Some((text.row, text.column)));
    }
    let size = editor.frame().size();
    assert!(editor.frame().fits(size, (1000, 800)));
    assert!(
        !editor.frame().fits(size, (1000, 801)),
        "under cards, the surface's pixels"
    );
}

/// Three cards side by side on a surface `width` pixels wide, the last two half as wide as the
/// first, and the last one selected.
fn three_cards(width: u32) -> Editor {
    let mut editor = editor();
    editor.set_cards(Some(CARDS));
    editor.set_surface(width, 800);
    editor.split_window(Way::Across, false).unwrap();
    editor.other_window(1);
    editor.split_window(Way::Across, false).unwrap();
    editor.other_window(1);
    editor
}

/// The origin of the frame's top-left window, which every other window's is right of.
fn top_left(editor: &Editor) -> [u32; 2] {
    let frame = editor.frame();
    let regions = frame.regions(frame.windows()[0].0).unwrap();
    assert_eq!((regions.outer.row, regions.outer.column), (0, 0));
    regions.origin()
}

#[test]
fn a_float_on_the_editing_area_is_on_the_top_left_window_s_grid_and_inside_the_frame() {
    let editor = three_cards(1000);
    let grid = PixelGrid::new(10.0, 20.0);
    let selected = editor.tiled_regions().origin();
    assert_ne!(
        selected,
        top_left(&editor),
        "the selected window has a grid of its own"
    );
    let families = [
        FloatFamily::Ask,
        FloatFamily::List,
        FloatFamily::View,
        FloatFamily::Tell,
        FloatFamily::Card,
    ];
    for family in families {
        let anchor = editor.float_anchor(family);
        assert_eq!(anchor.column, 0, "{family:?}: too narrow, the editing area");
        assert_eq!(editor.float_origin(family), top_left(&editor), "{family:?}");
        // Its first cell where the first window's is, and its last inside the surface.
        let on = grid.with_origin(editor.float_origin(family)).rect(anchor);
        assert!(
            on.x == 20.0 && on.x + on.width <= 1000.0,
            "{family:?}: {on:?}"
        );
    }
}

#[test]
fn a_completion_wider_than_its_window_stays_inside_the_frame() {
    let mut editor = three_cards(1600);
    let grid = PixelGrid::new(10.0, 20.0);
    for _ in 0..3 {
        editor.other_window(1);
        let anchor = editor.float_anchor(FloatFamily::Completion);
        let window = editor.tiled_regions().text;
        assert!(anchor.columns > window.columns, "{anchor:?} {window:?}");
        let on = grid
            .with_origin(editor.float_origin(FloatFamily::Completion))
            .rect(anchor);
        assert!(on.x >= 0.0 && on.x + on.width <= 1600.0, "{on:?}");
        assert!(on.y >= 0.0 && on.y + on.height <= 800.0, "{on:?}");
    }
}

#[test]
fn a_request_on_its_window_is_on_its_grid_and_an_ask_or_a_view_on_the_top_left_s() {
    // Wide enough for a request's 44 columns in the narrow windows.
    let mut editor = three_cards(3000);
    let selected = editor.tiled_regions().origin();
    assert_ne!(selected, top_left(&editor));
    for family in [FloatFamily::Request, FloatFamily::Tell, FloatFamily::Card] {
        assert_eq!(editor.float_origin(family), selected, "{family:?}");
    }
    for family in [
        FloatFamily::Ask,
        FloatFamily::List,
        FloatFamily::Completion,
        FloatFamily::View,
    ] {
        assert_eq!(editor.float_origin(family), top_left(&editor), "{family:?}");
    }
    assert_eq!(editor.selected_origin(), selected);
    // A tell or a card inside the buffer float is on the float's grid, a view's.
    let id = editor.add_internal_buffer("*float*", Mode::Fundamental);
    let place = FloatPlace::CompletionPlace { rows: 10 };
    editor.open_buffer_float(id, place).unwrap();
    for family in [FloatFamily::View, FloatFamily::Tell, FloatFamily::Card] {
        assert_eq!(editor.float_origin(family), top_left(&editor), "{family:?}");
    }
    assert_eq!(editor.selected_origin(), top_left(&editor));
}

#[test]
fn a_calls_questions_float_and_what_is_inside_it_are_on_a_requests_grid() {
    let mut editor = three_cards(3000);
    let selected = editor.tiled_regions().origin();
    assert_eq!(editor.buffer_float_family(), FloatFamily::View, "none open");
    let id = editor.add_internal_buffer("*questions: s*", Mode::Fundamental);
    let place = FloatPlace::CompletionPlace { rows: 10 };
    editor.open_request_float(id, place).unwrap();
    assert_eq!(editor.buffer_float_family(), FloatFamily::Request);
    // A request's anchor is the window it is about, wide enough here.
    assert_eq!(editor.float_origin(FloatFamily::Request), selected);
    for family in [FloatFamily::Tell, FloatFamily::Card] {
        assert_eq!(editor.float_origin(family), selected, "{family:?}");
    }
    assert_eq!(editor.selected_origin(), selected);
    assert_ne!(editor.float_origin(FloatFamily::View), selected);
}

#[test]
fn a_prompt_and_its_cursor_are_on_the_grid_of_the_anchor_it_was_placed_in() {
    let mut editor = three_cards(1000);
    let grid = PixelGrid::new(10.0, 20.0);
    editor
        .open_prompt("Ask: ", Kind::Text { history: None })
        .unwrap();
    let origin = editor.selected_origin();
    assert_eq!(origin, top_left(&editor), "too narrow: on the editing area");
    assert_eq!(origin, editor.float_origin(FloatFamily::Ask));
    let input = editor.prompt_layout().unwrap().input;
    let area = editor.cursor_area(grid).unwrap();
    let at = grid.with_origin(origin).rect(input);
    assert_eq!(
        [area.x, area.y],
        [at.x, at.y],
        "the IME's cursor on the float's grid"
    );
}

/// Beside the side window an ask and a view are on the grid of the first window there, its middle the middle of
/// the windows beside it, to the cell.
#[test]
fn an_ask_and_a_view_beside_the_side_window_are_on_the_next_window_s_grid() {
    let mut editor = three_cards(3000);
    let spaces = editor.add_internal_buffer("*Spaces*", Mode::Fundamental);
    editor.show_side_window(spaces, 40);
    let side = editor.side_window().unwrap();
    let grid = PixelGrid::new(10.0, 20.0);
    let mut windows: Vec<_> = (editor.frame().windows().iter())
        .filter(|(id, _)| *id != side)
        .map(|(_, regions)| {
            (
                grid.with_origin(regions.origin()).rect(regions.outer()),
                regions.origin(),
            )
        })
        .collect();
    windows.sort_by(|(one, _), (other, _)| one.x.total_cmp(&other.x));
    let ((first, origin), (last, _)) = (windows[0], windows[windows.len() - 1]);
    for family in [
        FloatFamily::Ask,
        FloatFamily::List,
        FloatFamily::Completion,
        FloatFamily::View,
    ] {
        assert_eq!(editor.float_origin(family), origin, "{family:?}");
        let on = grid.with_origin(origin).rect(editor.float_anchor(family));
        assert_eq!(on.x, first.x, "{family:?}");
        let short = last.x + last.width - (on.x + on.width);
        assert!((0.0..=80.0).contains(&short), "{family:?}: {short}");
    }
}
