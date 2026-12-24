//! Tests of a terminal's copy's looks in a text pane (ADR 0268, step 2): the text's colours, a
//! hidden glyph, and the backgrounds and lines under the theme's fills and over them.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use oso_core::buffer::Buffer;
use oso_core::display_map::DisplayPoint;
use oso_core::frame::CellRect;
use oso_core::window::ViewTop;

use crate::pane::TextView;
use crate::pane::{CursorStyle, Face, GridCell, GridColor, GridStyle, PaneContent, TextMarks};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, id, pane, rect, screen_of, theme};

/// A view of `buffer` with `looks` and `fills`, its cursor out of view.
fn view<'a>(
    buffer: &Buffer,
    looks: &'a [(CellRect, GridCell)],
    fills: &'a [(Face, &'a [CellRect])],
) -> PaneContent<'a> {
    PaneContent::Text(TextView {
        display: buffer.display(),
        buffer: id(),
        revision: 1,
        screen: screen_of(&buffer.display(), ViewTop::default()),
        cursor: DisplayPoint::new(1000, 0),
        cursor_style: CursorStyle::Box,
        others: &[],
        preedit: None,
        fills,
        labels: &[],
        whitespace: false,
        flash: None,
        highlights: None,
        styled: false,
        bold: false,
        marks: TextMarks::NONE,
        sprites: Default::default(),
        pictures: &[],
        secret: false,
        looks,
    })
}

/// The frame built of one pane in row 0, columns 0 to 19.
fn scene_of(content: PaneContent<'_>) -> Scene {
    let mut scene = Scene::new(LIMITS, theme());
    let panes = [pane(0, rect(0, 0, 1, 20), 0, content)];
    build(&mut scene, &panes, &mut FakeAtlas::default());
    scene
}

fn look(fg: GridColor, bg: GridColor, style: GridStyle) -> GridCell {
    GridCell {
        ch: ' ',
        fg,
        bg,
        underline_color: GridColor::Default,
        style,
    }
}

const RED: GridColor = GridColor::Face(Face::TerminalColor1);
const BLUE: GridColor = GridColor::Face(Face::TerminalColor4);

#[test]
fn text_takes_its_look_s_colour_but_on_the_region_and_a_hidden_glyph_is_not_drawn() {
    let buffer = Buffer::from_text("t", "abcd");
    let plain = GridStyle::default();
    // `b` red, `c` hidden, `d` red under the region.
    let looks = [
        (rect(0, 1, 1, 1), look(RED, GridColor::Default, plain)),
        (
            rect(0, 2, 1, 1),
            look(RED, GridColor::Default, GridStyle::HIDDEN),
        ),
        (rect(0, 3, 1, 1), look(RED, GridColor::Default, plain)),
    ];
    let region = [rect(0, 3, 1, 1)];
    let fills = [(Face::Region, &region[..])];
    let scene = scene_of(view(&buffer, &looks, &fills));
    let t = theme();
    let colours: Vec<_> = scene.quads().iter().map(|quad| quad.color()).collect();
    let (text, red) = (t.foreground(Face::Text), t.foreground(Face::TerminalColor1));
    assert_eq!(colours, [text, red, text]);
}

#[test]
fn a_background_is_under_the_region_and_its_lines_over_it() {
    let buffer = Buffer::from_text("t", "abcd");
    let lined = GridStyle::DOUBLE_UNDERLINE.with(GridStyle::STRIKE);
    let looks = [(rect(0, 0, 1, 4), look(RED, BLUE, lined))];
    let region = [rect(0, 1, 1, 1)];
    let fills = [(Face::Region, &region[..])];
    let scene = scene_of(view(&buffer, &looks, &fills));
    let t = theme();
    let (red, blue) = (
        t.foreground(Face::TerminalColor1),
        t.foreground(Face::TerminalColor4),
    );
    let colours: Vec<_> = scene.rects().iter().map(|rect| rect.color).collect();
    let at = |colour: [f32; 4]| colours.iter().position(|&c| c == colour);
    let (background, region_at) = (at(blue).unwrap(), at(t.background(Face::Region)).unwrap());
    assert!(background < region_at, "{colours:?}");
    // Two underlines in the text's colour, as no underline colour is given, and a strike.
    let lines: Vec<_> = colours[region_at + 1..]
        .iter()
        .filter(|&&c| c == red)
        .collect();
    assert_eq!(lines.len(), 3, "{colours:?}");
}
