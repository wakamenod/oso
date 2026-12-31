//! Tests of a jump's labels over a text pane: the glyphs they hide, their fills and keys, and
//! that they stay in their pane and its layer.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use oso_core::buffer::Buffer;
use oso_core::display_map::DisplayPoint;
use oso_core::frame::CellRect;
use oso_core::window::ViewTop;

use crate::pane::{CursorStyle, Face, PaneContent, Span, TextView};
use crate::scene::tests::{FakeAtlas, LIMITS, build, id, pane, rect, screen_of, theme};
use crate::scene::{Limits, Scene};
use crate::sprite::GlyphRef;
use crate::text::GlyphInstance;

/// A view of `buffer` with `labels` over it, and its cursor at `cursor`.
fn view<'a>(
    buffer: &Buffer,
    cursor: DisplayPoint,
    labels: &'a [(CellRect, Span<'a>)],
) -> PaneContent<'a> {
    PaneContent::Text(TextView {
        display: buffer.display(),
        buffer: id(),
        revision: 1,
        screen: screen_of(&buffer.display(), ViewTop::default()),
        cursor,
        cursor_style: CursorStyle::Box,
        others: &[],
        preedit: None,
        fills: &[],
        labels,
        whitespace: false,
        flash: None,
        highlights: None,
        marks: crate::pane::TextMarks::NONE,
        styled: false,
        bold: false,
        sprites: Default::default(),
        pictures: &[],
        secret: false,
        looks: &[],
    })
}

/// The cursor out of view.
const AWAY: DisplayPoint = DisplayPoint::new(1000, 0);

fn label(cells: CellRect, text: &str, face: Face) -> (CellRect, Span<'_>) {
    (cells, Span { text, face })
}

/// The characters whose glyphs were looked up: the fake text system's glyph is the character.
fn looked_up(atlas: &FakeAtlas) -> String {
    let char_of = |key: &GlyphRef| match key {
        GlyphRef::Font(key) => char::from_u32(u32::from(key.glyph.0)).unwrap_or('?'),
        _ => '?',
    };
    atlas.looked_up.iter().map(char_of).collect()
}

/// Each quad's cell, as `(row, column)` of the 10 x 20 px grid with a margin of 8 px, and its
/// colour.
fn quads(scene: &Scene) -> Vec<((i32, i32), [f32; 4])> {
    scene
        .quads()
        .iter()
        .map(|quad| {
            let [x, y] = quad.position();
            (((y as i32 - 12) / 20, (x as i32 - 9) / 10), quad.color())
        })
        .collect()
}

/// A quad at `cell` in `face`'s foreground.
fn glyph(cell: (i32, i32), face: Face) -> ((i32, i32), [f32; 4]) {
    (cell, theme().foreground(face))
}

/// Each rectangle's position, size and the face it is the background of, of `faces`.
fn rects(scene: &Scene, faces: &[Face]) -> Vec<([f32; 2], [f32; 2], Option<Face>)> {
    scene
        .rects()
        .iter()
        .map(|r| {
            let face = faces
                .iter()
                .find(|face| theme().background(**face) == r.color);
            (r.position, r.size, face.copied())
        })
        .collect()
}

#[test]
fn a_label_hides_the_glyphs_under_it_and_is_drawn_over_the_cursor_box() {
    let buffer = Buffer::from_text("t", "abcdef");
    let labels = [label(rect(0, 0, 1, 2), "xy", Face::JumpLabel)];
    let panes = [pane(
        0,
        rect(0, 0, 1, 6),
        0,
        view(&buffer, DisplayPoint::new(0, 0), &labels),
    )];
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    build(&mut scene, &panes, &mut atlas);
    assert_eq!(
        looked_up(&atlas),
        "cdefxy",
        "`a` and `b` are not even looked up"
    );
    let faces = [Face::JumpLabel, Face::Cursor];
    let text = |column| glyph((0, column), Face::Text);
    let key = |column| glyph((0, column), Face::JumpLabel);
    assert_eq!(
        quads(&scene),
        [text(2), text(3), text(4), text(5), key(0), key(1)],
        "the keys keep their face on the cursor's cell"
    );
    assert_eq!(
        rects(&scene, &faces),
        [
            ([8.0, 8.0], [10.0, 20.0], Some(Face::Cursor)),
            ([8.0, 8.0], [20.0, 20.0], Some(Face::JumpLabel)),
        ],
        "the label's fill over the cursor box"
    );
}

#[test]
fn a_labels_first_key_and_the_keys_after_it_are_two_runs() {
    let buffer = Buffer::from_text("t", "0123456\n0123456");
    let labels = [
        label(rect(1, 2, 1, 1), "a", Face::JumpLabel),
        label(rect(1, 3, 1, 2), "bc", Face::JumpLabelNext),
    ];
    let panes = [pane(0, rect(0, 0, 2, 7), 0, view(&buffer, AWAY, &labels))];
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    build(&mut scene, &panes, &mut atlas);
    assert_eq!(looked_up(&atlas), "01234560156abc");
    let faces = [Face::JumpLabel, Face::JumpLabelNext];
    assert_eq!(
        quads(&scene).split_off(11),
        [
            glyph((1, 2), Face::JumpLabel),
            glyph((1, 3), Face::JumpLabelNext),
            glyph((1, 4), Face::JumpLabelNext),
        ]
    );
    assert_eq!(
        rects(&scene, &faces),
        [
            ([28.0, 28.0], [10.0, 20.0], Some(Face::JumpLabel)),
            ([38.0, 28.0], [20.0, 20.0], Some(Face::JumpLabelNext)),
        ]
    );
    // The keys are shaped once, and the next frame shapes nothing.
    let system = build(&mut scene, &panes, &mut atlas);
    assert!(system.shaped.is_empty(), "{:?}", system.shaped);
}

#[test]
fn a_wide_glyph_half_under_a_label_is_hidden_whole() {
    let buffer = Buffer::from_text("t", "a\u{3042}b");
    let labels = [label(rect(0, 2, 1, 1), "x", Face::JumpLabel)];
    let panes = [pane(0, rect(0, 0, 1, 6), 0, view(&buffer, AWAY, &labels))];
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    build(&mut scene, &panes, &mut atlas);
    assert_eq!(looked_up(&atlas), "abx");
    assert_eq!(
        quads(&scene),
        [
            glyph((0, 0), Face::Text),
            glyph((0, 3), Face::Text),
            glyph((0, 2), Face::JumpLabel),
        ]
    );
}

#[test]
fn labels_are_cut_to_the_pane_and_stay_in_its_layer() {
    let buffer = Buffer::from_text("t", "abcdef\nabcdef");
    let labels = [
        // Above the pane, then running past its right edge.
        label(rect(0, 0, 1, 1), "x", Face::JumpLabel),
        label(rect(1, 3, 1, 2), "pq", Face::JumpLabelNext),
    ];
    let text = [Span {
        text: "float",
        face: Face::Float,
    }];
    let lines: [&[Span<'_>]; 1] = [&text];
    let panes = [
        pane(0, rect(1, 0, 1, 4), 0, view(&buffer, AWAY, &labels)),
        pane(1, rect(3, 0, 1, 8), 16, PaneContent::Lines(&lines)),
    ];
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    build(&mut scene, &panes, &mut atlas);
    let faces = [Face::JumpLabelNext];
    let [tiled, over, float] = scene.layers() else {
        panic!("the text, its labels and the float: {:?}", scene.layers());
    };
    let range = |range: &std::ops::Range<u32>| range.start as usize..range.end as usize;
    assert_eq!(
        quads(&scene)[range(&tiled.quads)],
        [
            glyph((1, 0), Face::Text),
            glyph((1, 1), Face::Text),
            glyph((1, 2), Face::Text),
        ]
    );
    assert!(
        tiled.rects.is_empty(),
        "the label's fill goes over the text"
    );
    assert_eq!(
        quads(&scene)[range(&over.quads)],
        [glyph((1, 3), Face::JumpLabelNext)],
        "no `x` above the pane, and no `q` past it"
    );
    assert_eq!(
        rects(&scene, &faces)[range(&over.rects)],
        [([38.0, 28.0], [10.0, 20.0], Some(Face::JumpLabelNext))]
    );
    assert_eq!(float.quads.len(), 5, "the float's, in front");
}

#[test]
fn labels_are_drawn_over_everything_in_their_cells() {
    // Every glyph reaches a row up, as stacked marks do, which its row's band cuts to 4 px.
    let buffer = Buffer::from_text("t", "abcd\nx\u{301}\u{301}\u{301}\u{301}y");
    let labels = [label(rect(0, 0, 1, 2), "xy", Face::JumpLabel)];
    let panes = [pane(0, rect(0, 0, 2, 6), 0, view(&buffer, AWAY, &labels))];
    let mut atlas = FakeAtlas::default();
    atlas.bitmap = Some(([8, 40], 1, 36));
    let mut scene = Scene::new(LIMITS, theme());
    build(&mut scene, &panes, &mut atlas);
    let [text, over] = scene.layers() else {
        panic!("the text, then its labels: {:?}", scene.layers());
    };
    let range = |range: &std::ops::Range<u32>| range.start as usize..range.end as usize;
    let [fill] = scene.rects()[range(&over.rects)] else {
        panic!("the label's fill alone over the text");
    };
    let (top, bottom) = (fill.position[1], fill.position[1] + fill.size[1]);
    let (left, right) = (fill.position[0], fill.position[0] + fill.size[0]);
    let reaches = |quad: &&GlyphInstance| {
        let ([x, y], [w, h]) = (quad.position(), quad.size());
        x < right && left < x + w && y < bottom && top < y + h
    };
    assert!(
        scene.quads()[range(&text.quads)]
            .iter()
            .any(|quad| reaches(&quad)),
        "the row below reaches into the label's cells, under it"
    );
    let keys = &scene.quads()[range(&over.quads)];
    assert_eq!(keys.len(), 2);
    for key in keys {
        let ([x, y], [w, h]) = (key.position(), key.size());
        assert!(
            left <= x && x + w <= right && top <= y && y + h <= bottom,
            "a key stays in its label's cells: {:?}",
            (key.position(), key.size())
        );
    }
}

#[test]
fn a_label_with_no_room_for_its_fill_draws_no_key() {
    let buffer = Buffer::from_text("t", "abcdef");
    let labels = [
        label(rect(0, 0, 1, 1), "x", Face::JumpLabel),
        label(rect(0, 2, 1, 1), "y", Face::JumpLabel),
    ];
    let panes = [pane(0, rect(0, 0, 1, 6), 0, view(&buffer, AWAY, &labels))];
    let limits = Limits { rects: 1, ..LIMITS };
    let (mut scene, mut atlas) = (Scene::new(limits, theme()), FakeAtlas::default());
    build(&mut scene, &panes, &mut atlas);
    assert_eq!(scene.rects().len(), 1, "the first label's fill");
    assert_eq!(
        quads(&scene),
        [
            glyph((0, 1), Face::Text),
            glyph((0, 3), Face::Text),
            glyph((0, 4), Face::Text),
            glyph((0, 5), Face::Text),
            glyph((0, 0), Face::JumpLabel),
        ],
        "no `y` on the text it would cover"
    );
}

/// A label draws printable ASCII and the light shade a review pane's filler rows take
/// (ADR 0199), and nothing else: no other letter, and no control a file's text could carry.
#[test]
fn a_label_draws_ascii_and_the_shade_and_nothing_else() {
    let buffer = Buffer::from_text("t", "");
    let labels = [label(
        rect(0, 0, 1, 4),
        "\u{2591}\u{e9}\u{202e}A",
        Face::DiffFiller,
    )];
    let panes = [pane(0, rect(0, 0, 1, 6), 0, view(&buffer, AWAY, &labels))];
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    build(&mut scene, &panes, &mut atlas);
    assert_eq!(looked_up(&atlas), "\u{2591}A");
    assert_eq!(
        quads(&scene),
        [
            glyph((0, 0), Face::DiffFiller),
            glyph((0, 3), Face::DiffFiller)
        ]
    );
}

#[test]
fn a_condition_draws_its_glyphs_and_leaves_the_band_under_it() {
    let buffer = Buffer::from_text("t", "ab");
    let band = Face::StoppedLine;
    let fills = [(band, vec![rect(0, 0, 1, 8)])];
    let labels = [label(rect(0, 4, 1, 4), "if i", Face::InlayHint)];
    let mut content = view(&buffer, AWAY, &labels);
    let PaneContent::Text(of) = &mut content else {
        unreachable!()
    };
    let fills = fills.each_ref().map(|(face, cells)| (*face, &**cells));
    of.fills = &fills;
    let panes = [pane(0, rect(0, 0, 1, 8), 0, content)];
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    build(&mut scene, &panes, &mut atlas);
    assert_eq!(looked_up(&atlas), "abifi");
    let drawn = rects(&scene, &[band, Face::InlayHint]);
    let faces: Vec<_> = drawn.iter().filter_map(|(.., face)| *face).collect();
    assert!(faces.contains(&band), "{drawn:?}");
    assert!(!faces.contains(&Face::InlayHint), "{drawn:?}");
}

#[test]
fn a_value_draws_any_character_in_its_cells_and_its_mark_leaves_the_band() {
    let buffer = Buffer::from_text("t", "ab");
    let labels = [
        label(rect(0, 3, 1, 1), "*", Face::SessionAlert),
        // The last one has no room for both of its cells, and a character no eye sees draws nothing.
        label(
            rect(0, 4, 1, 6),
            "\u{8336}\u{200b}\u{e9}\u{7897}",
            Face::InlayHint,
        ),
    ];
    let panes = [pane(0, rect(0, 0, 1, 12), 0, view(&buffer, AWAY, &labels))];
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    build(&mut scene, &panes, &mut atlas);
    assert_eq!(looked_up(&atlas), "ab*\u{8336}\u{e9}\u{7897}");
    let at: Vec<_> = quads(&scene).iter().map(|(at, _)| at.1).collect();
    assert_eq!(at, [0, 1, 3, 4, 7, 8]);
    let drawn = rects(&scene, &[Face::SessionAlert]);
    assert!(drawn.iter().all(|(.., face)| face.is_none()), "{drawn:?}");
}
