//! Where floats are anchored (ADR 0315): a view on the editing area, the tiled area less the
//! browser area at its right and beside the side window at its left, so no float reaches a page there (step 2); what the person's own command
//! asks there too, whichever window is selected, and on the tiled area when the editing area has no
//! room; and a request on the window it is about, from a docked window on its host.
//!
//! Must not depend on: the host; plain editors.

use crate::buffer::{Buffer, Mode};
use crate::editor::Editor;
use crate::frame::{
    Bound, CellRect, FloatFamily, FloatPlace, FrameSize, Percent, Way, WindowLine, WindowRegions,
    completion_regions, float_regions,
};
use crate::minibuffer::Kind;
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

/// What the person's own command asks.
const ASKS: [FloatFamily; 3] = [FloatFamily::Ask, FloatFamily::List, FloatFamily::Completion];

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
    // An ask's is the same, so its float leaves the page alone.
    for family in ASKS {
        assert_eq!(editor.float_anchor(family), anchor);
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
    assert_eq!(editor.float_anchor(FloatFamily::Ask), anchor);
    let request = editor.float_anchor(FloatFamily::Request);
    assert_eq!(request, body(&editor, tree));
    assert_eq!(
        (request.row, request.rows),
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
fn an_ask_goes_on_the_editing_area_whichever_window_is_selected() {
    let mut editor = editor(200);
    let list = editor.add_buffer(Buffer::from_text("*Spaces*", "x"));
    let side = editor.show_side_window(list, 40);
    let left = editor.tree_window();
    editor.select_window(left);
    let right = editor.split_window(Way::Across, false).unwrap();
    editor.select_window(right);
    let below = editor.split_window(Way::Down, false).unwrap();
    let page = placed(&mut editor);
    for shown in [true, false] {
        editor.set_area_shown(shown);
        let area = editor.editing_area();
        assert_eq!(area.column, 0);
        for family in ASKS {
            editor.select_window(left);
            let place = editor.float_anchor(family);
            assert_eq!(place.column + place.columns, area.columns, "{family:?}");
            for window in [side, right, below] {
                editor.select_window(window);
                assert_eq!(editor.float_anchor(family), place, "{family:?}, {window:?}");
            }
        }
    }
    // From a page too: the float opens beside it.
    editor.set_area_shown(true);
    editor.select_window(page);
    for family in ASKS {
        let anchor = editor.float_anchor(family);
        let end = anchor.column + anchor.columns;
        assert_eq!(end, outer(&editor, page).column, "{family:?}");
    }
}

#[test]
fn a_request_goes_on_the_window_it_is_about_while_that_has_room() {
    // Two windows of 60 columns: room for a prompt's 44 and 2 a side.
    let mut editor = editor(121);
    let left = editor.window().id();
    let right = editor.split_window(Way::Across, false).unwrap();
    for window in [left, right] {
        editor.select_window(window);
        let anchor = editor.float_anchor(FloatFamily::Request);
        assert_eq!(anchor, body(&editor, window));
    }
    editor.split_window(Way::Across, false).unwrap();
    assert!(body(&editor, right).columns < 48);
    assert_eq!(
        editor.float_anchor(FloatFamily::Request),
        editor.frame().tiled()
    );
}

#[test]
fn a_prompt_an_agent_or_a_page_asks_with_goes_on_the_window_it_is_about() {
    let mut editor = editor(200);
    let right = editor.split_window(Way::Across, false).unwrap();
    editor.select_window(right);
    let window = body(&editor, right);
    let prompt = editor
        .open_prompt("Page x.test asks: ", Kind::Text { history: None })
        .unwrap();
    let anchor = |editor: &Editor| editor.prompt_layout().unwrap().anchor;
    assert_eq!(anchor(&editor), editor.frame().tiled(), "the person's own");
    editor.set_prompt_source(prompt, "Page x.test", "Page x.test asks: ");
    assert_eq!(anchor(&editor), window, "a page's");
    assert_eq!(
        editor.selected_origin(),
        editor.float_origin(FloatFamily::Request)
    );
}

#[test]
fn a_completion_in_a_frame_narrower_than_it_takes_the_frames_columns() {
    let mut editor = editor(74);
    editor.split_window(Way::Across, false).unwrap();
    let anchor = editor.float_anchor(FloatFamily::Completion);
    assert_eq!(anchor, editor.frame().tiled());
    assert_eq!(
        completion_regions(anchor, (12, 12), false).outer.columns,
        70
    );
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
    for family in [FloatFamily::Request, FloatFamily::Tell, FloatFamily::Card] {
        assert_eq!(editor.float_anchor(family), editor.frame().tiled());
    }
}

#[test]
fn a_selected_page_wide_enough_takes_a_request_on_it() {
    let mut editor = editor(200);
    let page = placed(&mut editor);
    editor.select_window(page);
    // 2/5 of 200 is 80 columns: room for its float, so it goes on the page (ADR 0315).
    assert_eq!(
        editor.float_anchor(FloatFamily::Request),
        body(&editor, page)
    );
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 100,
    });
    // 40 columns: too few, so the editing area, off the page.
    let area = outer(&editor, page);
    assert!(area.columns < 48, "{area:?}");
    let anchor = editor.float_anchor(FloatFamily::Request);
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
        // On the editing area, off the page.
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

/// What a request is placed on from a window with docks, or from one of the docks: the window's
/// gutter and text with its docks and footer.
fn whole(editor: &Editor, host: WindowId) -> CellRect {
    editor.frame().regions(host).unwrap().body()
}

#[test]
fn a_docked_window_s_request_goes_on_its_host_and_an_ask_on_the_editing_area() {
    for text in ["", "1\n2\n3\n4\n5\n6"] {
        let mut editor = editor(260);
        let left = editor.window().id();
        let host = editor.split_window(Way::Across, false).unwrap();
        let composer = composing(&mut editor, host, text);
        let rows = body(&editor, composer).rows;
        assert_eq!(rows, text.lines().count().max(1), "{text:?}");
        let whole = whole(&editor, host);
        assert!(whole.column > outer(&editor, left).column && whole.rows > 30);
        // The same places from the composer and from the conversation itself.
        for window in [composer, host] {
            editor.select_window(window);
            assert_eq!(editor.float_anchor(FloatFamily::Request), whole, "{text:?}");
            for family in ASKS {
                let anchor = editor.float_anchor(family);
                assert_eq!(anchor, editor.frame().tiled(), "{family:?}, {text:?}");
            }
        }
    }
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

/// `editor`'s side window, `columns` wide.
fn side(editor: &mut Editor, columns: usize) -> WindowId {
    let spaces = editor.add_internal_buffer("*Spaces*", Mode::Fundamental);
    editor.show_side_window(spaces, columns);
    editor.side_window().expect("it shows")
}

/// An ask and a view are centred beside the side window, in one place from every window, a split, a
/// composer and the side window itself, and off the browser area (ADR 0315, as amended).
#[test]
fn an_ask_and_a_view_are_centred_beside_the_side_window() {
    let mut editor = editor(260);
    let left = editor.window().id();
    let anchors = |editor: &Editor| {
        let view = editor.float_anchor(FloatFamily::View);
        (ASKS.map(|family| editor.float_anchor(family)), view)
    };
    let before = anchors(&editor);
    let spaces = side(&mut editor, 40);
    let check = |editor: &mut Editor, last: WindowId, windows: &[WindowId]| {
        let (first, last) = (outer(editor, left), outer(editor, last));
        assert!(first.column > 0);
        let all = CellRect {
            column: first.column,
            columns: last.column + last.columns - first.column,
            ..editor.frame().tiled()
        };
        for &window in windows {
            editor.select_window(window);
            for family in ASKS {
                assert_eq!(editor.float_anchor(family), all, "{family:?}");
            }
            assert_eq!(editor.float_anchor(FloatFamily::View), all);
        }
    };
    check(&mut editor, left, &[left, spaces]);
    editor.select_window(left);
    let right = editor.split_window(Way::Across, false).unwrap();
    check(&mut editor, right, &[left, right, spaces]);
    let composer = composing(&mut editor, right, "a\nb");
    check(&mut editor, right, &[left, right, composer, spaces]);
    editor.select_window(left);
    let page = placed(&mut editor);
    check(&mut editor, right, &[left, right, spaces, page]);
    let ask = editor.float_anchor(FloatFamily::Ask);
    assert!(ask.column + ask.columns <= outer(&editor, page).column);
    editor.set_area_shown(false);
    editor.hide_side_window();
    assert_eq!(anchors(&editor), before);
}

/// Where what is left beside it is too narrow, an ask takes the editing area, then the tiled one.
#[test]
fn a_side_window_that_leaves_too_little_gives_the_editing_area() {
    let mut editor = editor(100);
    side(&mut editor, 40);
    let tiled = editor.frame().tiled();
    let prompt = editor.float_anchor(FloatFamily::Ask);
    assert!(prompt.column >= 40 && prompt.columns >= 52, "{prompt:?}");
    for family in [FloatFamily::List, FloatFamily::Completion] {
        assert_eq!(editor.float_anchor(family), tiled, "{family:?}");
    }
}

/// A view goes beside the side window from 80 columns of text on, and over it with fewer.
#[test]
fn a_view_is_beside_the_side_window_while_a_terminal_s_80_columns_fit() {
    let mut editor = editor(260);
    let left = editor.window().id();
    let spaces = side(&mut editor, 40);
    let mut seen = [false; 2];
    for columns in 100..160 {
        editor.set_frame_size(FrameSize { rows: 40, columns });
        assert!(editor.regions(spaces).is_some_and(WindowRegions::has_cells));
        let beside = outer(&editor, left);
        let view = editor.float_anchor(FloatFamily::View);
        let fits = beside.columns >= 86;
        seen[usize::from(fits)] = true;
        let column = if fits { beside.column } else { 0 };
        assert_eq!(view.column, column, "{columns}: {beside:?}");
        assert_eq!(view.column + view.columns, columns);
    }
    assert_eq!(seen, [true; 2]);
}

/// At each of its three places it is centred beside the side window, and its window is resized as
/// that opens and closes, which the terminal's size follows (ADR 0315, as amended).
#[test]
fn the_terminals_float_moves_beside_the_side_window_as_it_opens_and_closes() {
    let share = Percent::new(62);
    let bound = |least| Bound {
        max: usize::MAX,
        share,
        least,
    };
    let (columns, rows) = (bound(100), bound(0));
    for place in [
        FloatPlace::Top { columns, rows },
        FloatPlace::Centred { columns, rows },
        FloatPlace::Bottom { columns, rows },
    ] {
        let mut editor = editor(260);
        let id = editor.add_internal_buffer("*float*", Mode::Fundamental);
        editor.open_buffer_float(id, place).unwrap();
        let before = editor.buffer_float_layout().unwrap();
        let spaces = side(&mut editor, 44);
        let pane = outer(&editor, spaces);
        let beside = editor.buffer_float_layout().unwrap();
        let (left, end) = (pane.column + pane.columns, 260);
        let middle = 2 * beside.outer.column + beside.outer.columns;
        assert!((left + end).abs_diff(middle) <= 2, "{place:?}: {beside:?}");
        assert!(beside.inner.columns < before.inner.columns);
        assert_eq!(beside.outer.row, before.outer.row, "{place:?}");
        assert_eq!(editor.window().size(), beside.inner.view_size());
        editor.hide_side_window();
        assert_eq!(editor.buffer_float_layout().unwrap(), before);
        assert_eq!(editor.window().size(), before.inner.view_size());
    }
}
