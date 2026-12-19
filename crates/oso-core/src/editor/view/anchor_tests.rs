//! Where floats are anchored (ADR 0315): a view on the editing area, the tiled area less the
//! browser area at its right, so no float reaches a page there (step 2); an ask on the selected
//! window, where it has room for the float, on the editing area otherwise, and on the tiled area
//! when the editing area has no room either (step 3); and from a docked window on its host.
//!
//! Must not depend on: the host; plain editors.

use crate::buffer::{Buffer, Mode};
use crate::editor::Editor;
use crate::frame::{CellRect, FloatFamily, FrameSize, Way, WindowLine, float_regions};
use crate::window::{DockSlot, WindowId};

fn editor(columns: usize) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a\nb\nc"));
    editor.set_frame_size(FrameSize { rows: 40, columns });
    editor
}

fn placed(editor: &mut Editor) -> WindowId {
    let page = editor.add_buffer(Buffer::page("*web: example.com*"));
    editor.place_page(page).expect("a page").window()
}

fn outer(editor: &Editor, window: WindowId) -> CellRect {
    editor.frame().regions(window).unwrap().outer()
}

/// `window`'s gutter and text, where an ask's float goes on it.
fn body(editor: &Editor, window: WindowId) -> CellRect {
    let regions = editor.frame().regions(window).unwrap();
    CellRect {
        column: regions.gutter.column,
        columns: regions.gutter.columns + regions.text.columns,
        ..regions.text
    }
}

const ASKS: [FloatFamily; 2] = [FloatFamily::Ask, FloatFamily::List];

#[test]
fn one_window_without_the_browser_area_gives_every_family_the_tiled_area() {
    let editor = editor(200);
    for family in [
        FloatFamily::Ask,
        FloatFamily::List,
        FloatFamily::Completion,
        FloatFamily::View,
    ] {
        assert_eq!(editor.float_anchor(family), editor.frame().tiled());
    }
}

#[test]
fn a_views_anchor_ends_where_the_browser_area_begins() {
    let mut editor = editor(200);
    let tree = editor.window().id();
    let page = placed(&mut editor);
    let area = outer(&editor, page);
    let tiled = editor.frame().tiled();
    let anchor = editor.float_anchor(FloatFamily::View);
    assert_eq!(
        anchor,
        CellRect {
            columns: area.column,
            ..tiled
        }
    );
    // The tree's window, its divider with the area included, fills it.
    let outer = outer(&editor, tree);
    assert_eq!(anchor.column + anchor.columns, outer.column + outer.columns);
    // An ask's is the tree's window, short of its divider; its float leaves the page alone.
    for family in ASKS {
        assert_eq!(editor.float_anchor(family), body(&editor, tree));
    }
    let float = float_regions(editor.float_anchor(FloatFamily::Ask), 1).outer;
    assert!(float.column + float.columns <= area.column);
}

#[test]
fn split_area_windows_end_it_at_their_left_edge() {
    let mut editor = editor(200);
    let first = placed(&mut editor);
    let second = placed(&mut editor);
    let column = outer(&editor, first).column;
    assert_eq!(outer(&editor, second).column, column, "stacked");
    assert_eq!(editor.float_anchor(FloatFamily::View).columns, column);
}

#[test]
fn the_anchor_starts_below_the_headers_with_the_area_shown() {
    let mut editor = editor(200);
    editor.set_window_line(WindowLine::Header);
    let tree = editor.window().id();
    let page = placed(&mut editor);
    let anchor = editor.float_anchor(FloatFamily::View);
    assert_eq!(anchor.row, 1, "below the tree's header");
    assert_eq!(anchor.row + anchor.rows, editor.frame().tiled().rows + 1);
    assert_eq!(anchor.columns, outer(&editor, page).column);
    let ask = editor.float_anchor(FloatFamily::Ask);
    assert_eq!(ask, body(&editor, tree));
    assert_eq!(
        (ask.row, ask.rows),
        (anchor.row, anchor.rows),
        "under its header"
    );
}

#[test]
fn a_hidden_area_or_one_with_no_cells_gives_the_tiled_area_back() {
    let mut editor = editor(200);
    placed(&mut editor);
    assert_ne!(
        editor.float_anchor(FloatFamily::View),
        editor.frame().tiled()
    );
    editor.set_area_shown(false);
    assert_eq!(
        editor.float_anchor(FloatFamily::View),
        editor.frame().tiled()
    );
    editor.set_area_shown(true);
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 30,
    });
    assert!(editor.area_shown() && !editor.area_has_cells());
    assert_eq!(
        editor.float_anchor(FloatFamily::Ask),
        editor.frame().tiled()
    );
}

#[test]
fn an_ask_goes_on_the_selected_window_beside_another() {
    let mut editor = editor(200);
    let left = editor.window().id();
    let right = editor.split_window(Way::Across, false).unwrap();
    for family in ASKS {
        assert_eq!(editor.float_anchor(family), body(&editor, left));
    }
    editor.select_window(right);
    for family in ASKS {
        assert_eq!(editor.float_anchor(family), body(&editor, right));
    }
    // A view stays on the editing area, both windows.
    assert_eq!(
        editor.float_anchor(FloatFamily::View),
        editor.frame().tiled()
    );
    // A prompt's float is centred on the right window, off the left one.
    let float = float_regions(editor.float_anchor(FloatFamily::Ask), 1).outer;
    let right = body(&editor, right);
    assert!(float.column >= right.column + 2);
    assert_eq!(
        float.column - right.column,
        right.column + right.columns - (float.column + float.columns)
    );
}

#[test]
fn an_ask_goes_on_the_window_above_or_below_with_its_rows() {
    let mut editor = editor(120);
    let top = editor.window().id();
    let bottom = editor.split_window(Way::Down, true).unwrap();
    let anchor = editor.float_anchor(FloatFamily::List);
    assert_eq!(anchor, body(&editor, bottom));
    assert!(anchor.row > outer(&editor, top).row + outer(&editor, top).rows - 1);
}

#[test]
fn a_window_narrower_than_the_float_needs_gives_the_editing_area() {
    // Two windows of 60 columns: room for a prompt's 44 and 2 a side, not a list's 64.
    let mut editor = editor(121);
    let left = editor.window().id();
    editor.split_window(Way::Across, false).unwrap();
    let window = body(&editor, left);
    assert!((48..68).contains(&window.columns), "{window:?}");
    assert_eq!(editor.float_anchor(FloatFamily::Ask), window);
    assert_eq!(
        editor.float_anchor(FloatFamily::List),
        editor.frame().tiled()
    );
}

#[test]
fn a_completion_is_centred_on_a_narrow_window_and_goes_past_its_edges() {
    // Three windows of about 66 columns: each has its own rows, and 96 columns and 2 a side.
    let mut editor = editor(200);
    let left = editor.window().id();
    let middle = editor.split_window(Way::Across, false).unwrap();
    let right = editor.split_window(Way::Across, false).unwrap();
    editor.balance_windows();
    let anchor = |editor: &mut Editor, window| {
        editor.select_window(window);
        let (anchor, body) = (
            editor.float_anchor(FloatFamily::Completion),
            body(editor, window),
        );
        assert_eq!(anchor.columns, 100);
        assert_eq!((anchor.row, anchor.rows), (body.row, body.rows));
        (anchor, body)
    };
    let mut windows = [left, middle, right];
    windows.sort_by_key(|&window| body(&editor, window).column);
    let [first, second, third] = windows;
    // At the frame's edges it moves in; between two others it is centred on its own window.
    assert_eq!(anchor(&mut editor, first).0.column, 0);
    let (last, _) = anchor(&mut editor, third);
    assert_eq!(last.column + last.columns, 200);
    let (between, body) = anchor(&mut editor, second);
    assert_eq!(
        between.column + between.columns / 2,
        body.column + body.columns / 2
    );
}

#[test]
fn a_completion_on_a_narrow_window_beside_a_page_stays_off_the_page() {
    let mut editor = editor(200);
    let left = editor.window().id();
    let page = placed(&mut editor);
    editor.select_window(left);
    let right = editor.split_window(Way::Across, false).unwrap();
    let area = outer(&editor, page);
    for window in [left, right] {
        editor.select_window(window);
        let anchor = editor.float_anchor(FloatFamily::Completion);
        assert_eq!(anchor.columns, 100);
        assert!(anchor.column + anchor.columns <= area.column, "{anchor:?}");
    }
    // On the page itself, 80 columns wide, it goes on the page as before.
    editor.select_window(page);
    assert_eq!(
        editor.float_anchor(FloatFamily::Completion),
        body(&editor, page)
    );
}

#[test]
fn a_completion_in_a_frame_narrower_than_it_takes_the_frames_columns() {
    let mut editor = editor(90);
    let left = editor.window().id();
    editor.split_window(Way::Across, false).unwrap();
    let anchor = editor.float_anchor(FloatFamily::Completion);
    assert_eq!((anchor.column, anchor.columns), (0, 90));
    assert_eq!(anchor.rows, body(&editor, left).rows);
}

#[test]
fn a_window_of_few_rows_gives_the_editing_area() {
    let mut editor = editor(200);
    editor.set_frame_size(FrameSize {
        rows: 10,
        columns: 200,
    });
    let top = editor.window().id();
    editor.split_window(Way::Down, false).unwrap();
    assert!(body(&editor, top).rows < 5, "{:?}", body(&editor, top));
    for family in [FloatFamily::Ask, FloatFamily::List, FloatFamily::Completion] {
        assert_eq!(editor.float_anchor(family), editor.frame().tiled());
    }
}

#[test]
fn a_selected_page_wide_enough_takes_an_ask_on_it() {
    let mut editor = editor(200);
    let page = placed(&mut editor);
    editor.select_window(page);
    // 2/5 of 200 is 80 columns: room for either float, so it goes on the page (ADR 0315).
    for family in ASKS {
        assert_eq!(editor.float_anchor(family), body(&editor, page));
    }
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 100,
    });
    // 40 columns: too few, so the editing area, off the page.
    let area = outer(&editor, page);
    assert!(area.columns < 48, "{area:?}");
    let anchor = editor.float_anchor(FloatFamily::Ask);
    assert_eq!(anchor.column + anchor.columns, area.column);
}

#[test]
fn an_editing_area_too_narrow_too_gives_the_tiled_area() {
    // 100 columns: a 40-column page leaves 60, room for a prompt but not a list (ADR 0315).
    let mut editor = editor(100);
    let page = placed(&mut editor);
    let area = outer(&editor, page);
    assert!((48..68).contains(&area.column), "{area:?}");
    let tree = editor.window().id();
    for window in [tree, page] {
        editor.select_window(window);
        // On the tree's window, or the editing area: off the page either way.
        let ask = editor.float_anchor(FloatFamily::Ask);
        assert!(ask.column + ask.columns <= area.column, "{ask:?}");
        for family in [FloatFamily::List, FloatFamily::Completion] {
            assert_eq!(editor.float_anchor(family), editor.frame().tiled());
        }
    }
    // Views stay off the page, however narrow (step 2).
    let view = editor.float_anchor(FloatFamily::View);
    assert_eq!(view.column + view.columns, area.column);
}

#[test]
fn a_tell_and_a_card_go_on_the_window_while_it_has_34_columns() {
    let mut editor = editor(121);
    let left = editor.window().id();
    for family in [FloatFamily::Tell, FloatFamily::Card] {
        assert_eq!(
            editor.float_anchor(family),
            body(&editor, left),
            "{family:?}"
        );
    }
    // Halved twice, the selected window is too narrow for a toast's 30 and 2 a side.
    editor.split_window(Way::Across, false).unwrap();
    editor.split_window(Way::Across, false).unwrap();
    let narrow = body(&editor, left);
    assert!(narrow.columns < 34, "{narrow:?}");
    for family in [FloatFamily::Tell, FloatFamily::Card] {
        assert_eq!(
            editor.float_anchor(family),
            editor.frame().tiled(),
            "{family:?}"
        );
    }
}

/// `host`'s composer docked under it, holding `text`, and selected.
fn composing(editor: &mut Editor, host: WindowId, text: &str) -> WindowId {
    editor.select_window(host);
    let buffer = editor.window().buffer();
    let mut draft = Buffer::from_text("*compose: s*", text);
    draft.set_mode(Mode::Composer);
    let input = editor.add_buffer(draft);
    editor.set_dock(buffer, DockSlot::Composer, Some(input));
    let composer = editor.dock_window(buffer, DockSlot::Composer).unwrap();
    editor.select_window(composer);
    composer
}

/// What a float is placed on from a window with docks, or from one of the docks: the window's
/// gutter and text with its docks and footer.
fn whole(editor: &Editor, host: WindowId) -> CellRect {
    editor.frame().regions(host).unwrap().body()
}

#[test]
fn a_docked_window_s_floats_go_on_its_host_with_its_docks_at_any_height() {
    for text in ["", "1\n2\n3\n4\n5\n6"] {
        let mut editor = editor(260);
        let left = editor.window().id();
        let host = editor.split_window(Way::Across, false).unwrap();
        let composer = composing(&mut editor, host, text);
        let rows = body(&editor, composer).rows;
        assert_eq!(rows, text.lines().count().max(1), "{text:?}");
        let whole = whole(&editor, host);
        assert!(whole.column > outer(&editor, left).column && whole.rows > 30);
        for family in [
            FloatFamily::Ask,
            FloatFamily::List,
            FloatFamily::Completion,
            FloatFamily::Request,
        ] {
            editor.select_window(composer);
            assert_eq!(editor.float_anchor(family), whole, "{family:?}, {text:?}");
            // The same place from the conversation itself.
            editor.select_window(host);
            assert_eq!(editor.float_anchor(family), whole, "{family:?}, the host");
        }
    }
}

#[test]
fn a_completion_from_a_docked_window_is_centred_on_a_narrow_host() {
    let mut editor = editor(200);
    // The middle one of three, so that nothing moves the float in from an edge.
    let host = editor.split_window(Way::Across, false).unwrap();
    editor.select_window(host);
    editor.split_window(Way::Across, false).unwrap();
    editor.balance_windows();
    composing(&mut editor, host, "");
    let (whole, anchor) = (
        whole(&editor, host),
        editor.float_anchor(FloatFamily::Completion),
    );
    assert!(whole.columns < 100);
    assert_eq!(
        (anchor.row, anchor.rows, anchor.columns),
        (whole.row, whole.rows, 100)
    );
    let off = (anchor.column + 50).abs_diff(whole.column + whole.columns / 2);
    assert!(off <= 1, "{anchor:?} on {whole:?}");
}

#[test]
fn a_tell_and_a_card_go_above_a_composer_from_it_and_from_its_conversation() {
    for text in ["", "1\n2\n3\n4\n5\n6"] {
        let mut editor = editor(260);
        let host = editor.split_window(Way::Across, false).unwrap();
        let composer = composing(&mut editor, host, text);
        let float = editor.frame().floated(composer).expect("it floats");
        for selected in [composer, host] {
            editor.select_window(selected);
            for family in [FloatFamily::Tell, FloatFamily::Card] {
                let anchor = editor.float_anchor(family);
                let of = body(&editor, host);
                assert_eq!(
                    (anchor.row, anchor.column, anchor.columns),
                    (of.row, of.column, of.columns)
                );
                assert_eq!(anchor.row + anchor.rows, float.row, "{family:?}, {text:?}");
            }
        }
        // Hidden, it leaves the conversation all its text.
        let buffer = editor.window().buffer();
        editor.set_dock_hidden(buffer, DockSlot::Composer, true);
        assert_eq!(
            editor.float_anchor(FloatFamily::Card),
            body(&editor, host),
            "{text:?}"
        );
    }
}

/// Where a tall draft leaves a short conversation fewer rows than a window of its own needs, a
/// tell and a card still go in them, not over the draft.
#[test]
fn a_card_stays_above_a_composer_that_leaves_few_rows() {
    let mut editor = editor(120);
    editor.set_frame_size(FrameSize {
        rows: 14,
        columns: 120,
    });
    let host = editor.window().id();
    let composer = composing(&mut editor, host, "1\n2\n3\n4\n5\n6\n7\n8");
    let float = editor.frame().floated(composer).expect("it floats");
    let anchor = editor.float_anchor(FloatFamily::Card);
    assert!((1..5).contains(&anchor.rows), "{anchor:?}");
    assert_eq!(anchor.row + anchor.rows, float.row);
}
