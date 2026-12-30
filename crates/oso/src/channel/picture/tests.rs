//! Tests of the picture's plan, its covers, painting over, scaling, the size steps and its
//! pace (ADR 0259).
//!
//! Must not depend on: a window or a GPU; they build editors, panes and images by hand.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FrameSize, PixelGrid, Way, WindowLine};
use oso_core::window::DockSlot;
use oso_render::{Bands, Image, Layer, Lift, Pane, PaneContent, PaneId, PaneRows, Rules};

use super::{
    MAX_SIDE, MIN_WIDTH, NO_WINDOW, NOTHING, PAGE, PAINT, Pace, Rect, TOO_DETAILED, covers,
    encoded, fitted, in_picture, painted, plan, scaled,
};
use crate::channel::png;

/// A file its name says may hold secrets, judged.
fn secret() -> Buffer {
    let env = PathBuf::from("/tmp/.env");
    let mut buffer = Buffer::visiting(env.clone());
    buffer.judge_secret(Some(&[env]));
    buffer
}

/// Cells of 10 by 20 pixels, inside the frame's margin.
fn grid() -> PixelGrid {
    PixelGrid::new(10.0, 20.0)
}

/// The surface of a frame of 20 rows and 41 columns, with its margins.
const SURFACE: (u32, u32) = (440, 440);

/// `cells` on the surface.
fn on_surface(cells: CellRect) -> Rect {
    Rect::of(grid().rect(cells), SURFACE).unwrap()
}

/// Two windows side by side, a file the agent may read at the left and `right` at the right,
/// which `make` adds; the left one selected.
fn beside(make: impl FnOnce(&mut Editor) -> BufferId) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", "one\ntwo\n"));
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 41,
    });
    editor.split_window(Way::Across, false).unwrap();
    let right = make(&mut editor);
    editor.other_window(1);
    editor.show(right);
    editor.other_window(1);
    editor
}

/// The left window's gutter and text area on the surface.
fn left_area(editor: &Editor) -> Rect {
    on_surface(editor.frame().windows()[0].1.area())
}

/// The kinds of buffer a window must not be drawn for (ADR 0259), each with how it is made.
/// Adds a buffer to an editor.
type Make = fn(&mut Editor) -> BufferId;

fn withheld_kinds() -> Vec<(&'static str, Make)> {
    vec![
        ("a file that may hold secrets", |editor| {
            editor.add_buffer(secret())
        }),
        ("a buffer withheld from agents", |editor| {
            let mut buffer = Buffer::from_text("*Session explain*", "theirs");
            buffer.withhold_from_agents();
            editor.add_buffer(buffer)
        }),
        ("a native session's transcript", |editor| {
            editor.add_native_session_buffer("*session*")
        }),
        ("a composer's draft", |editor| {
            let mut buffer = Buffer::from_text("*compose: s*", "draft");
            buffer.set_mode(Mode::Composer);
            buffer.withhold_from_agents();
            editor.add_buffer(buffer)
        }),
        ("a buffer the channel is still opening", |editor| {
            let mut buffer = Buffer::from_text("opening.txt", "text");
            buffer.set_agent_pending(true);
            editor.add_buffer(buffer)
        }),
        ("a terminal the person did not let agents read", |editor| {
            editor.add_terminal_buffer("*terminal*")
        }),
        ("a terminal whose program reads a password", |editor| {
            let id = editor.add_terminal_buffer("*terminal*");
            editor.set_agent_reads(id, true);
            editor.set_echo_off(id, true);
            id
        }),
        ("a web page", |editor| editor.add_page_buffer("page")),
        ("a device", |editor| {
            editor.add_device("*device: iPhone 17*", "iPhone 17")
        }),
    ]
}

#[test]
fn only_windows_whose_text_the_agent_may_read_are_drawn() {
    for (kind, make) in withheld_kinds() {
        let editor = beside(make);
        let left = left_area(&editor);
        let plan = plan(&editor, grid(), SURFACE, None).unwrap();
        assert_eq!(plan.shown, [left], "{kind}");
        assert_eq!(plan.copy, left, "{kind}: the copy is of what is drawn");
        let drawn: Vec<bool> = plan.windows.iter().map(|listed| listed.drawn).collect();
        assert_eq!(drawn, [true, false], "{kind}");
    }
}

/// A composer and a request's line that lie over text the agent may read are painted over, the line's
/// cells too, which are above the composer's float (ADR 0353).
#[test]
fn a_requests_line_over_text_the_agent_may_read_is_painted_over() {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 22,
        columns: 44,
    });
    let host = editor.window().buffer();
    for (slot, mode) in [
        (DockSlot::Composer, Mode::Composer),
        (DockSlot::Request, Mode::Request),
    ] {
        let mut buffer = Buffer::from_text("*docked: s*", "theirs");
        buffer.set_mode(mode);
        buffer.withhold_from_agents();
        let id = editor.add_buffer(buffer);
        editor.set_dock(host, slot, Some(id));
    }
    let line = editor.dock_window(host, DockSlot::Request).unwrap();
    let cells = editor.regions(line).unwrap().text;
    assert_eq!(editor.frame().floated(line), Some(cells), "over its host");
    let plan = plan(&editor, grid(), SURFACE, None).unwrap();
    let its = on_surface(cells);
    let covers = |hidden: &Rect| {
        hidden.x <= its.x
            && hidden.y <= its.y
            && its.x + its.width <= hidden.x + hidden.width
            && its.y + its.height <= hidden.y + hidden.height
    };
    assert!(plan.hidden.iter().any(covers), "{:?} {its:?}", plan.hidden);
}

#[test]
fn a_terminal_the_person_let_agents_read_is_drawn() {
    let editor = beside(|editor| {
        let id = editor.add_terminal_buffer("*terminal*");
        editor.set_agent_reads(id, true);
        id
    });
    let plan = plan(&editor, grid(), SURFACE, None).unwrap();
    let areas: Vec<Rect> = (editor.frame().windows().iter())
        .map(|(_, regions)| on_surface(regions.area()))
        .collect();
    assert_eq!(plan.shown, areas);
    assert_eq!(
        plan.copy,
        areas[0].union(areas[1]),
        "both windows, the divider between"
    );
}

#[test]
fn a_picture_or_a_pdf_is_drawn_though_text_refuses_its_bytes() {
    let editor = beside(|editor| {
        let mut picture = Buffer::from_text("a.png", "");
        picture.set_mode(Mode::Image(oso_core::buffer::ImageFormat::Png));
        editor.add_buffer(picture)
    });
    let right = editor.window_by_id(editor.frame().windows()[1].0).unwrap();
    assert!(editor.shown(right).is_viewed());
    let plan = plan(&editor, grid(), SURFACE, None).unwrap();
    assert!(plan.windows.iter().all(|listed| listed.drawn));
}

#[test]
fn the_modelines_and_the_echo_area_are_never_drawn() {
    let editor = beside(|editor| editor.add_buffer(Buffer::from_text("b.txt", "b")));
    let plan = plan(&editor, grid(), SURFACE, None).unwrap();
    for ((_, regions), shown) in editor.frame().windows().iter().zip(&plan.shown) {
        assert!(shown.intersection(on_surface(regions.header)).is_none());
        if let Some(divider) = regions.divider {
            assert!(shown.intersection(on_surface(divider)).is_none());
        }
    }
    let echo = on_surface(CellRect {
        row: 19,
        column: 0,
        rows: 1,
        columns: 41,
    });
    assert!(
        plan.shown
            .iter()
            .all(|shown| shown.intersection(echo).is_none())
    );
    assert!(plan.copy.intersection(echo).is_none());
}

/// A window's header names what waits for the person, another session's among it (ADR 0315, as amended).
#[test]
fn a_files_header_is_never_drawn() {
    let mut editor = beside(|editor| editor.add_buffer(Buffer::from_text("b.txt", "b")));
    editor.set_window_line(WindowLine::Header);
    let plan = plan(&editor, grid(), SURFACE, None).unwrap();
    for (_, regions) in editor.frame().windows() {
        assert_eq!(regions.header.rows, 1);
        let header = on_surface(regions.header);
        assert!((plan.shown.iter()).all(|shown| shown.intersection(header).is_none()));
    }
}

/// A web page's header says its site and its title, and no more of the window is drawn for it than
/// before (ADR 0328).
#[test]
fn a_page_s_header_is_never_drawn() {
    let mut editor = beside(|editor| editor.add_page_buffer("page"));
    editor.set_window_line(WindowLine::Header);
    let plan = plan(&editor, grid(), SURFACE, None).unwrap();
    assert_eq!(plan.shown, [left_area(&editor)]);
    let page = editor.frame().windows()[1].1;
    assert_eq!(page.header.rows, 1);
    for cells in [page.header, page.text] {
        assert!(plan.copy.intersection(on_surface(cells)).is_none());
    }
}

/// A device's header and the ring around it say who has the person's keys: neither is in a picture,
/// which is the same whoever has them (ADR 0357, step 4).
#[test]
fn a_device_s_header_and_its_ring_are_never_drawn_whoever_has_the_keys() {
    let mut editor = beside(|editor| editor.add_device("*device: iPhone 17*", "iPhone 17"));
    editor.set_window_line(WindowLine::Header);
    editor.other_window(1);
    let before = plan(&editor, grid(), SURFACE, None).unwrap();
    assert!(editor.give_device_keys());
    let plan = plan(&editor, grid(), SURFACE, None).unwrap();
    assert_eq!(plan.shown, [left_area(&editor)]);
    assert_eq!((&plan.shown, plan.copy), (&before.shown, before.copy));
    let device = editor.frame().windows()[1].1;
    assert_eq!(device.header.rows, 1);
    // The ring is inside the text's area.
    for cells in [device.header, device.text] {
        assert!(plan.copy.intersection(on_surface(cells)).is_none());
    }
}

#[test]
fn one_window_is_its_area_alone_or_text_s_reason() {
    let editor = beside(|editor| editor.add_buffer(secret()));
    let ids: Vec<u64> = (editor.frame().windows().iter())
        .map(|(id, _)| id.get())
        .collect();
    let one = plan(&editor, grid(), SURFACE, Some(ids[0])).unwrap();
    assert_eq!(one.copy, left_area(&editor));
    assert_eq!(one.windows.len(), 1);
    let refused = plan(&editor, grid(), SURFACE, Some(ids[1])).unwrap_err();
    assert!(refused.contains("may hold secrets"), "{refused}");
    assert_eq!(
        plan(&editor, grid(), SURFACE, Some(99)).unwrap_err(),
        NO_WINDOW
    );
    let page = beside(|editor| editor.add_page_buffer("page"));
    let page_id = page.frame().windows()[1].0.get();
    assert_eq!(
        plan(&page, grid(), SURFACE, Some(page_id)).unwrap_err(),
        PAGE
    );
}

#[test]
fn no_window_the_agent_may_read_gives_no_picture() {
    let mut editor = Editor::with_buffer(secret());
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 41,
    });
    assert_eq!(plan(&editor, grid(), SURFACE, None).unwrap_err(), NOTHING);
}

/// A pane of `layer` over `region`, showing nothing.
fn pane(layer: Layer, region: CellRect, rows: PaneRows<'static>) -> Pane<'static> {
    Pane {
        id: PaneId(9),
        region,
        layer,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::default(),
        rows,
        content: PaneContent::Lines(&[]),
        dim: 0.0,
        lift: Lift::NONE,
    }
}

#[test]
fn floats_are_covered_with_a_cells_margin_and_tiled_panes_are_not() {
    let region = CellRect {
        row: 2,
        column: 3,
        rows: 4,
        columns: 5,
    };
    let panes = [
        pane(Layer::TILED, region, PaneRows::Grid),
        pane(Layer::FLOAT, region, PaneRows::Grid),
        pane(Layer::FLOAT_CONTENT, region, PaneRows::Shifted(7)),
        pane(Layer(30), region, PaneRows::Grid),
    ];
    let covered = covers(&panes, (grid(), false), SURFACE);
    let margined = on_surface(CellRect {
        row: 1,
        column: 2,
        rows: 6,
        columns: 7,
    });
    assert_eq!((margined.width, margined.height), (70, 120));
    assert_eq!(
        covered,
        [
            margined,
            Rect {
                y: margined.y + 7,
                ..margined
            },
            margined,
        ]
    );
}

#[test]
fn under_cards_a_float_is_covered_on_the_grid_it_names() {
    let region = CellRect {
        row: 2,
        column: 3,
        rows: 4,
        columns: 5,
    };
    let float = Pane {
        origin: Some([40, 30]),
        ..pane(Layer::FLOAT, region, PaneRows::Grid)
    };
    let on = |cards| covers(std::slice::from_ref(&float), (grid(), cards), SURFACE);
    let cover = on(true)[0];
    // A cell's margin around cells (2, 3) to (6, 8), from (40, 30).
    assert_eq!([cover.x, cover.y], [40 + 2 * 10, 30 + 20]);
    assert_eq!(
        on(false),
        [Rect::of(
            grid().rect(CellRect {
                row: 1,
                column: 2,
                rows: 6,
                columns: 7,
            }),
            SURFACE
        )
        .unwrap()],
        "no cards: the one grid"
    );
}

#[test]
fn a_float_at_the_corner_is_covered_up_to_the_surface_edge() {
    let corner = CellRect {
        row: 0,
        column: 0,
        rows: 1,
        columns: 1,
    };
    let covered = covers(
        &[pane(Layer::FLOAT, corner, PaneRows::Grid)],
        (grid(), false),
        SURFACE,
    );
    let cell = on_surface(corner);
    // A cell up and to the left of it goes past the surface's edge, and stops there.
    assert!(cell.x < 10 && cell.y < 20);
    assert_eq!(
        covered,
        [Rect {
            x: 0,
            y: 0,
            width: cell.right() + 10,
            height: cell.bottom() + 20,
        }]
    );
}

/// A `width` x `height` image whose pixel at (x, y) is `[x, y, 7, 255]`.
fn image(width: u32, height: u32) -> Image {
    let mut rgba = Vec::new();
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[x as u8, y as u8, 7, 255]);
        }
    }
    Image {
        width,
        height,
        rgba,
    }
}

#[test]
fn everything_but_what_is_shown_and_not_covered_is_painted_over() {
    // The copy is the surface's (10, 20) to (14, 23).
    let copy = Rect {
        x: 10,
        y: 20,
        width: 4,
        height: 3,
    };
    let shown = [Rect {
        x: 10,
        y: 20,
        width: 3,
        height: 2,
    }];
    let covers = [Rect {
        x: 12,
        y: 21,
        width: 5,
        height: 5,
    }];
    let rgb = painted(&image(4, 3), copy, &shown, &covers).unwrap();
    let at = |x: usize, y: usize| &rgb[(y * 4 + x) * 3..(y * 4 + x) * 3 + 3];
    assert_eq!(at(0, 0), [0, 0, 7]);
    assert_eq!(at(2, 0), [2, 0, 7]);
    assert_eq!(at(3, 0), PAINT, "outside what is shown");
    assert_eq!(at(1, 1), [1, 1, 7]);
    assert_eq!(at(2, 1), PAINT, "under a float");
    assert_eq!(at(0, 2), PAINT, "below what is shown");
    assert_eq!(rgb.len(), 4 * 3 * 3);
}

#[test]
fn an_image_of_another_size_than_the_copy_is_refused() {
    let copy = Rect {
        x: 0,
        y: 0,
        width: 5,
        height: 3,
    };
    assert!(painted(&image(4, 3), copy, &[copy], &[]).is_err());
}

#[test]
fn a_picture_is_fitted_into_its_longest_side_and_never_enlarged() {
    assert_eq!(fitted(3072, 1728, MAX_SIDE), (1280, 720));
    assert_eq!(fitted(1200, 1600, MAX_SIDE), (960, 1280));
    assert_eq!(fitted(800, 600, MAX_SIDE), (800, 600));
    assert_eq!(fitted(5000, 1, MAX_SIDE), (1280, 1));
}

#[test]
fn scaling_down_takes_the_mean_of_each_box() {
    // Two by two: white, black on top, then two greys.
    let rgb = [
        255, 255, 255, 0, 0, 0, //
        100, 100, 100, 50, 50, 50,
    ];
    assert_eq!(scaled(&rgb, (2, 2), (1, 1)), [101, 101, 101]);
    assert_eq!(scaled(&rgb, (2, 2), (1, 2)), [128, 128, 128, 75, 75, 75]);
    assert_eq!(scaled(&rgb, (2, 2), (2, 2)), rgb);
}

/// `width` x `height` pixels that compress badly.
fn noise(width: u32, height: u32) -> Vec<u8> {
    let mut state = 0x2545_f491_u32;
    (0..width * height * 3)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .collect()
}

#[test]
fn a_picture_past_its_size_is_made_again_smaller_then_refused() {
    let (width, height) = (1280, 16);
    let rgb = noise(width, height);
    let whole = encoded(&rgb, (width, height), (usize::MAX, MIN_WIDTH)).unwrap();
    assert_eq!((whole.width, whole.height), (1280, 16));
    // Room for three quarters of it but not all of it: one step down.
    let smaller = png::encode_rgb(960, 12, &scaled(&rgb, (width, height), (960, 12)));
    let room = super::base64_len(smaller.len());
    assert!(room < super::base64_len(whole.png.len()));
    let stepped = encoded(&rgb, (width, height), (room, MIN_WIDTH)).unwrap();
    assert_eq!((stepped.width, stepped.height), (960, 12));
    // No room at any width down to the narrowest.
    assert_eq!(
        encoded(&rgb, (width, height), (64, MIN_WIDTH)).unwrap_err(),
        TOO_DETAILED
    );
}

#[test]
fn a_windows_rectangle_in_the_picture_is_scaled_and_clipped_to_the_copy() {
    let copy = Rect {
        x: 100,
        y: 0,
        width: 200,
        height: 100,
    };
    let inside = Rect {
        x: 120,
        y: 10,
        width: 80,
        height: 40,
    };
    assert_eq!(
        in_picture(Some(inside), copy, 0.5),
        serde_json::json!({ "x": 10, "y": 5, "width": 40, "height": 20 })
    );
    let across = Rect {
        x: 0,
        y: 0,
        width: 150,
        height: 100,
    };
    assert_eq!(
        in_picture(Some(across), copy, 1.0),
        serde_json::json!({ "x": 0, "y": 0, "width": 50, "height": 100 })
    );
    let outside = Rect { x: 0, ..inside };
    assert_eq!(
        in_picture(Some(outside), copy, 1.0),
        serde_json::Value::Null
    );
    assert_eq!(in_picture(None, copy, 1.0), serde_json::Value::Null);
}

#[test]
fn one_picture_at_a_time_and_at_most_two_a_second() {
    let mut pace = Pace::default();
    let now = Instant::now();
    pace.start(now).unwrap();
    assert!(pace.start(now).unwrap_err().contains("not finished"));
    pace.ended();
    pace.start(now + Duration::from_millis(100)).unwrap();
    pace.ended();
    assert!(
        (pace.start(now + Duration::from_millis(200)).unwrap_err()).contains("2 pictures a second")
    );
    pace.start(now + Duration::from_millis(1000)).unwrap();
}
