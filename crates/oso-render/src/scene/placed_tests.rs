//! Tests of what a text pane draws on its rows' pixels rather than its cells (ADR 0246, PR 4):
//! fills, the flash, a server's marks, the cursor's box and the other cursors', labels, the
//! gutter's numbers and signs, and a float shifted off the grid. Its screens' rows are 30 px tall
//! on a grid of 20, so that every row but the first is off the grid, as rows after a block are.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use oso_core::buffer::Buffer;
use oso_core::display_map::DisplayPoint;
use oso_core::frame::CellRect;
use oso_core::window::{Screen, ViewSize, ViewTop};

use crate::pane::{
    CursorStyle, Face, FlashFill, FloatFill, PaneContent, PaneRows, Panel, Span, TextMarks,
    TextView,
};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, id, pane, rect, theme};

/// The rows' height, on a grid of 10 x 20 px cells from 8 px in.
const ROW: f32 = 30.0;

/// The lines of `buffer`'s text, each `ROW` px tall, kept for as long as the test runs.
fn tall_screen(buffer: &Buffer) -> &'static Screen {
    let mut screen = Screen::default();
    let size = ViewSize::new(64, 64);
    screen.show_lines(&buffer.display(), ViewTop::default(), size, ROW as u32);
    Box::leak(Box::new(screen))
}

/// The pixels of row `row` of the pane: its top and height.
fn row_px(row: usize) -> [f32; 2] {
    [8.0 + row as f32 * ROW, ROW]
}

/// What a view draws beyond its text.
#[derive(Default)]
struct Extra<'a> {
    cursor: Option<(DisplayPoint, CursorStyle)>,
    others: &'a [CellRect],
    fills: &'a [(Face, &'a [CellRect])],
    labels: &'a [(CellRect, Span<'a>)],
    flash: Option<FlashFill>,
    marks: TextMarks<'a>,
    stops: &'a [CellRect],
}

fn view<'a>(buffer: &Buffer, extra: Extra<'a>) -> PaneContent<'a> {
    let (cursor, cursor_style) = extra
        .cursor
        .unwrap_or((DisplayPoint::new(1000, 0), CursorStyle::Box));
    PaneContent::Text(TextView {
        display: buffer.display(),
        buffer: id(),
        revision: 1,
        screen: tall_screen(buffer),
        cursor,
        cursor_style,
        others: extra.others,
        preedit: None,
        fills: extra.fills,
        labels: extra.labels,
        whitespace: false,
        flash: extra.flash,
        highlights: None,
        marks: extra.marks,
        styled: false,
        bold: false,
        sprites: crate::pane::Sprites {
            stops: extra.stops,
            ..Default::default()
        },
        pictures: &[],
        secret: false,
        looks: &[],
    })
}

/// The scene of one pane of eight rows and ten columns over `content`.
fn scene_of(content: PaneContent<'_>) -> Scene {
    let mut scene = Scene::new(LIMITS, theme());
    let panes = [pane(0, rect(0, 0, 8, 10), 0, content)];
    build(&mut scene, &panes, &mut FakeAtlas::default());
    scene
}

/// The rectangles drawn in `face`'s background, as (y, height).
fn filled(scene: &Scene, face: Face) -> Vec<[f32; 2]> {
    let color = theme().background(face);
    let rects = scene.rects().iter().filter(|rect| rect.color == color);
    rects.map(|rect| [rect.position[1], rect.size[1]]).collect()
}

const TEXT: &str = "ab\ncd\nef\ngh";

#[test]
fn fills_and_the_flash_take_their_rows_pixels() {
    let buffer = Buffer::from_text("t", TEXT);
    let region = [rect(2, 0, 1, 2), rect(1, 1, 2, 1)];
    let flash = FlashFill {
        cells: rect(3, 0, 1, 2),
        strength: 1.0,
    };
    let extra = Extra {
        fills: &[(Face::Region, &region)],
        flash: Some(flash),
        ..Extra::default()
    };
    let scene = scene_of(view(&buffer, extra));
    let two_rows = [row_px(1)[0], 2.0 * ROW];
    assert_eq!(filled(&scene, Face::Region), [row_px(2), two_rows]);
    assert_eq!(filled(&scene, Face::Flash), [row_px(3)]);
}

#[test]
fn a_cursors_box_hollow_or_not_and_the_others_take_their_rows_pixels() {
    let buffer = Buffer::from_text("t", TEXT);
    let extra = Extra {
        cursor: Some((DisplayPoint::new(2, 1), CursorStyle::Box)),
        ..Extra::default()
    };
    let scene = scene_of(view(&buffer, extra));
    assert_eq!(filled(&scene, Face::Cursor), [row_px(2)]);
    // A hollow box's sides, from the row's top to its bottom.
    let others = [rect(3, 0, 1, 1)];
    let extra = Extra {
        cursor: Some((DisplayPoint::new(1, 1), CursorStyle::Hollow)),
        others: &others,
        ..Extra::default()
    };
    let scene = scene_of(view(&buffer, extra));
    for (face, row) in [(Face::Cursor, 1), (Face::SecondaryCursor, 3)] {
        let sides = filled(&scene, face);
        let [top, height] = row_px(row);
        assert_eq!(sides.len(), 4, "{face:?}");
        let low = sides.iter().map(|side| side[0]).fold(f32::MAX, f32::min);
        let high = sides.iter().map(|side| side[0] + side[1]);
        assert_eq!(
            (low, high.fold(0.0, f32::max)),
            (top, top + height),
            "{face:?}"
        );
    }
}

#[test]
fn a_wave_and_a_strike_are_on_their_rows_pixels() {
    let buffer = Buffer::from_text("t", TEXT);
    let error = [rect(1, 0, 1, 2)];
    let underlines = [(Face::DiagnosticError, &error[..])];
    let struck = [rect(2, 0, 1, 2)];
    let marks = TextMarks {
        underlines: &underlines,
        struck: &struck,
        ..TextMarks::NONE
    };
    let extra = Extra {
        marks,
        ..Extra::default()
    };
    let scene = scene_of(view(&buffer, extra));
    // A band of 3 px at the row's bottom.
    let [top, height] = row_px(1);
    let waves: Vec<_> = scene.waves().iter().map(|wave| wave.rect[1]).collect();
    assert_eq!(waves, [top + height - 3.0]);
    // A strike inside its row.
    let ink = theme().foreground(Face::Text);
    let strike = scene.rects().iter().find(|rect| rect.color == ink).unwrap();
    let [top, height] = row_px(2);
    assert!(strike.position[1] > top && strike.position[1] < top + height);
}

#[test]
fn a_label_and_its_key_are_on_their_rows_pixels() {
    let buffer = Buffer::from_text("t", TEXT);
    let labels = [(
        rect(2, 1, 1, 1),
        Span {
            text: "x",
            face: Face::JumpLabel,
        },
    )];
    let extra = Extra {
        labels: &labels,
        ..Extra::default()
    };
    let scene = scene_of(view(&buffer, extra));
    assert_eq!(filled(&scene, Face::JumpLabel), [row_px(2)]);
    // The key's glyph, 4 px down its row, as the row's own glyphs are.
    let key = theme().foreground(Face::JumpLabel);
    let quad = scene
        .quads()
        .iter()
        .find(|quad| quad.color() == key)
        .unwrap();
    assert_eq!(quad.position()[1], row_px(2)[0] + 4.0);
}

/// A gutter's numbers and its signs where a screen places its rows: each number at its row's
/// top, each sign the row's full height.
#[test]
fn a_gutter_placed_by_a_screen_draws_its_rows_at_their_tops() {
    let buffer = Buffer::from_text("t", TEXT);
    let screen = tall_screen(&buffer);
    let number = |text| {
        [Span {
            text,
            face: Face::Text,
        }]
    };
    let numbers = [number("1"), number("2"), number("3")];
    let lines: Vec<&[Span<'_>]> = numbers.iter().map(|row| &row[..]).collect();
    let signs = [None, Some(Face::DiagnosticError), None];
    let mut gutter = pane(0, rect(0, 1, 8, 2), 0, PaneContent::Lines(&lines));
    gutter.rows = PaneRows::Screen(screen);
    let mut column = pane(1, rect(0, 0, 8, 1), 0, PaneContent::Signs(&signs));
    column.rows = PaneRows::Screen(screen);
    let mut scene = Scene::new(LIMITS, theme());
    build(&mut scene, &[gutter, column], &mut FakeAtlas::default());
    let tops: Vec<f32> = scene
        .quads()
        .iter()
        .map(|quad| quad.position()[1])
        .collect();
    assert_eq!(tops, [0, 1, 2].map(|row| row_px(row)[0] + 4.0));
    let bar = theme().foreground(Face::DiagnosticError);
    let bar = scene.rects().iter().find(|rect| rect.color == bar).unwrap();
    assert_eq!([bar.position[1], bar.size[1]], row_px(1));
}

/// A float at point off the grid: its panel, its rows and its clip, all moved by its shift.
#[test]
fn a_shifted_pane_is_drawn_that_many_pixels_below_its_cells() {
    let text = [Span {
        text: "abc",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&text];
    let panel = |cells| Panel {
        cells,
        field: None,
        field_room: cells,
        keys: &[],
        selected: None,
        marked: None,
        fill: FloatFill::Surface,
        edge: Face::FloatEdge,
        chips: &[],
        inside: crate::pane::Inside::NONE,
    };
    let built = |rows| {
        let mut float = pane(0, rect(2, 1, 1, 5), 0, PaneContent::Lines(&lines));
        float.panel = Some(panel(rect(2, 0, 1, 7)));
        float.rows = rows;
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &[float], &mut FakeAtlas::default());
        let quad = scene.quads()[0].position()[1];
        (quad, scene.rounded()[0].rect[1])
    };
    let (quad, panel) = built(PaneRows::Grid);
    assert_eq!(built(PaneRows::Shifted(7)), (quad + 7.0, panel + 7.0));
    assert_eq!(built(PaneRows::Shifted(-5)), (quad - 5.0, panel - 5.0));
}

#[test]
fn faded_text_on_a_row_off_the_grid_stays_faded() {
    let buffer = Buffer::from_text("t", TEXT);
    let faded = [rect(2, 0, 1, 2)];
    let marks = TextMarks {
        faded: &faded,
        ..TextMarks::NONE
    };
    let extra = Extra {
        marks,
        ..Extra::default()
    };
    let scene = scene_of(view(&buffer, extra));
    let color_on = |row: usize| {
        let top = row_px(row)[0] + 4.0;
        let mut quads = scene.quads().iter();
        quads
            .find(|quad| quad.position()[1] == top)
            .unwrap()
            .color()
    };
    assert_ne!(color_on(2), color_on(1), "faded");
    assert_eq!(color_on(3), color_on(1));
}

/// A snippet's stops not yet reached (ADR 0379): one with text in a thin box over its cells, an
/// empty one in an upright box three lines wide over the edge where its text would start.
#[test]
fn a_snippet_s_stops_are_thin_outlines_on_their_rows_pixels() {
    let buffer = Buffer::from_text("t", TEXT);
    let stops = [rect(1, 0, 1, 2), rect(2, 1, 1, 0)];
    let extra = Extra {
        stops: &stops,
        ..Extra::default()
    };
    let scene = scene_of(view(&buffer, extra));
    let color = theme().foreground(Face::Field);
    let sides: Vec<_> = (scene.rects().iter())
        .filter(|rect| rect.color == color)
        .map(|rect| (rect.position, rect.size))
        .collect();
    let ([one, _], [two, _]) = (row_px(1), row_px(2));
    let boxes = |x: f32, y: f32, width: f32| {
        [
            ([x, y], [width, 1.0]),
            ([x, y + ROW - 1.0], [width, 1.0]),
            ([x, y], [1.0, ROW]),
            ([x + width - 1.0, y], [1.0, ROW]),
        ]
    };
    assert_eq!(
        sides,
        [boxes(8.0, one, 20.0), boxes(17.0, two, 3.0)].concat()
    );
}
