//! Tests of a mark drawn as an image (ADR 0231) in a view's highlights: it takes its
//! character's colour, and the lit beat's, and spills into a plain space after it only where
//! nothing is lost.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use oso_core::buffer::Buffer;
use oso_core::display_map::DisplayPoint;
use oso_core::frame::CellRect;
use oso_core::syntax::Highlight;

use super::{Look, faces, highlights};
use crate::pane::Sprites;
use crate::pane::{Face, PaneContent};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme};
use crate::sprite::{GlyphRef, Icon, Sprite};

/// A view of `buffer` at `revision`, as [`super::view`] gives it, that draws `sprites`' marks
/// as images.
fn view<'a>(
    buffer: &Buffer,
    revision: u64,
    look: Look<'a>,
    sprites: Sprites<'a>,
) -> PaneContent<'a> {
    let PaneContent::Text(text) = super::view(buffer, revision, look) else {
        unreachable!("a text view");
    };
    PaneContent::Text(crate::pane::TextView { sprites, ..text })
}

/// A `*Spaces*` row's mark drawn as an image (ADR 0231) takes its highlight's colour, as its
/// character did, and on the lit beat the inverse face.
#[test]
fn a_mark_drawn_as_an_image_takes_its_characters_colour() {
    let text = " ⚠ ask";
    let buffer = Buffer::from_text("t", text);
    let mark = 1..1 + '⚠'.len_utf8();
    let runs = highlights(text, &[(mark, Highlight::SessionAlert)]);
    let lit_runs = highlights(text, &[(1..text.len(), Highlight::SessionAlertLit)]);
    let lit = [rect(0, 1, 1, 5)];
    let lit_fills: [(Face, &[CellRect]); 1] = [(Face::SessionAlertLit, &lit)];
    let sprites = Sprites {
        placeholders: true,
        marks: &[1],
        boxes: &[],
        ..Sprites::default()
    };
    let mut scene = Scene::new(LIMITS, theme());
    let mut atlas = FakeAtlas::default();
    let region = rect(0, 0, 1, 20);
    let look = Look {
        highlights: Some(&runs),
        ..Look::default()
    };
    build(
        &mut scene,
        &[pane(0, region, 0, view(&buffer, 1, look, sprites))],
        &mut atlas,
    );
    // The space after it shares its background: it spills there (ADR 0231).
    assert!(
        atlas
            .looked_up
            .contains(&GlyphRef::Sprite(Sprite::Alert, 2))
    );
    let (a, t) = (Face::SessionAlert, Face::Text);
    assert_eq!(faces(&scene), [t, a, t, t, t, t]);
    let look = Look {
        highlights: Some(&lit_runs),
        fills: &lit_fills,
        ..Look::default()
    };
    build(
        &mut scene,
        &[pane(0, region, 0, view(&buffer, 1, look, sprites))],
        &mut atlas,
    );
    let l = theme().foreground(Face::SessionAlertLit);
    assert_eq!(scene.quads()[1].color(), l);
}

/// A quad's position and size.
type Quad = ([f32; 2], [f32; 2]);

/// What drawing ` ⚠ ask` shows with its mark at the alert's colour, and `space` the space's
/// highlight, the cursor at `cursor`: the atlas's look-ups and the quads, each a wide bitmap
/// cut to where it may paint.
fn spill(
    space: Option<Highlight>,
    cursor: Option<DisplayPoint>,
    marks: &[usize],
) -> (Vec<GlyphRef>, Vec<Quad>) {
    let text = " ⚠ ask";
    let buffer = Buffer::from_text("t", text);
    let mark = 1..1 + '⚠'.len_utf8();
    let mut lit: Vec<_> = vec![(mark.clone(), Highlight::SessionAlert)];
    if let Some(space) = space {
        lit.push((mark.end..mark.end + 1, space));
    }
    let runs = highlights(text, &lit);
    let sprites = Sprites {
        placeholders: true,
        marks,
        boxes: &[],
        ..Sprites::default()
    };
    let mut scene = Scene::new(LIMITS, theme());
    let mut atlas = FakeAtlas::default();
    atlas.bitmap = Some(([60, 12], 0, 12));
    let look = Look {
        highlights: Some(&runs),
        cursor,
        ..Look::default()
    };
    build(
        &mut scene,
        &[pane(
            0,
            rect(0, 0, 1, 20),
            0,
            view(&buffer, 1, look, sprites),
        )],
        &mut atlas,
    );
    let quads = scene
        .quads()
        .iter()
        .map(|q| (q.position(), q.size()))
        .collect();
    (atlas.looked_up, quads)
}

/// A mark spills over the plain space after it, no further: the next character's cell and
/// glyph are as they are with no mark drawn as an image (ADR 0231).
#[test]
fn a_mark_spills_over_the_space_after_it_and_no_further() {
    let (looked_up, quads) = spill(None, None, &[1]);
    assert!(looked_up.contains(&GlyphRef::Sprite(Sprite::Alert, 2)));
    let (_, plain) = spill(None, None, &[]);
    let ([x, _], [width, _]) = quads[1];
    let cell = plain[1].1[0];
    // Two cells wide, from its own cell's left, ending where `a`'s cell starts.
    assert_eq!((x, width), (plain[1].0[0], 2.0 * cell));
    assert!(x + width <= plain[3].0[0]);
    assert_eq!(quads[3..], plain[3..]);
}

/// A mark keeps its own cell where its space has another background, which would hide what
/// spills, and where the cursor box is on that space, which stays whole in sight (ADR 0231).
#[test]
fn a_mark_keeps_its_cell_on_another_background_and_under_the_cursor() {
    let (looked_up, quads) = spill(Some(Highlight::SessionAlertLit), None, &[1]);
    assert!(looked_up.contains(&GlyphRef::Sprite(Sprite::Alert, 1)));
    assert!(!looked_up.contains(&GlyphRef::Sprite(Sprite::Alert, 2)));
    let cell = quads[1].1[0];
    let (looked_up, cursor) = spill(None, Some(DisplayPoint::new(0, 2)), &[1]);
    assert!(looked_up.contains(&GlyphRef::Sprite(Sprite::Alert, 1)));
    assert!(!looked_up.contains(&GlyphRef::Sprite(Sprite::Alert, 2)));
    assert_eq!(cursor[1].1[0], cell);
}

/// On the lit beat of a waiting row's blink (ADR 0140, as amended), the mark lit with the space
/// after it, on a fill over both, spills there as on the other beat: two cells wide from its own
/// cell's left, so it sits in the middle of the fill rather than at its left.
#[test]
fn a_mark_lit_with_its_space_spills_over_its_fill() {
    let text = " ⚠ ask";
    let buffer = Buffer::from_text("t", text);
    let lit_bytes = 1..1 + "⚠ ".len();
    let runs = highlights(text, &[(lit_bytes, Highlight::SessionAlertLit)]);
    let lit = [rect(0, 1, 1, 2)];
    let fills: [(Face, &[CellRect]); 1] = [(Face::SessionAlertLit, &lit)];
    let sprites = Sprites {
        placeholders: true,
        marks: &[1],
        boxes: &[],
        ..Sprites::default()
    };
    let mut scene = Scene::new(LIMITS, theme());
    let mut atlas = FakeAtlas::default();
    atlas.bitmap = Some(([60, 12], 0, 12));
    let look = Look {
        highlights: Some(&runs),
        fills: &fills,
        ..Look::default()
    };
    build(
        &mut scene,
        &[pane(
            0,
            rect(0, 0, 1, 20),
            0,
            view(&buffer, 1, look, sprites),
        )],
        &mut atlas,
    );
    assert!(
        (atlas.looked_up).contains(&GlyphRef::Sprite(Sprite::Alert, 2)),
        "{:?}",
        atlas.looked_up
    );
    assert!(!(atlas.looked_up).contains(&GlyphRef::Sprite(Sprite::Alert, 1)));
    // The same place and width as on the other beat, where nothing fills it.
    let (_, unlit) = spill(None, None, &[1]);
    let mark = scene.quads().iter().find(|quad| {
        quad.color() == theme().foreground(Face::SessionAlertLit) && quad.size()[0] > 0.0
    });
    let mark = mark.unwrap_or_else(|| panic!("no lit mark's quad"));
    assert_eq!(
        (mark.position()[0], mark.size()[0]),
        (unlit[1].0[0], unlit[1].1[0])
    );
}

/// An icon over a blank its producer names (ADR 0355) is as wide as the two blanks and in its own
/// colour, whatever the text's highlight; the other blanks, and a named byte that is no blank,
/// stay as they are.
#[test]
fn an_icon_is_drawn_over_the_blank_named_in_its_own_colour() {
    let text = "M   a";
    let buffer = Buffer::from_text("t", text);
    let runs = highlights(text, &[(0..text.len(), Highlight::Comment)]);
    let drawn = |icons: &[(usize, Icon, Face)]| {
        let mut scene = Scene::new(LIMITS, theme());
        let mut atlas = FakeAtlas::default();
        let look = Look {
            highlights: Some(&runs),
            ..Look::default()
        };
        let sprites = Sprites {
            icons,
            ..Sprites::default()
        };
        let content = view(&buffer, 1, look, sprites);
        build(
            &mut scene,
            &[pane(0, rect(0, 0, 1, 20), 0, content)],
            &mut atlas,
        );
        let icons: Vec<_> = (atlas.looked_up.iter())
            .filter(|glyph| matches!(glyph, GlyphRef::Sprite(..)))
            .copied()
            .collect();
        (icons, faces(&scene))
    };
    let (c, orange) = (Face::SyntaxComment, Face::IconOrange);
    let (icons, colours) = drawn(&[(2, Icon::Rust, orange)]);
    assert_eq!(icons, [GlyphRef::Sprite(Sprite::Icon(Icon::Rust), 2)]);
    assert!(colours.contains(&orange), "{colours:?}");
    assert_eq!(colours.iter().filter(|face| **face == orange).count(), 1);
    assert!(colours.iter().all(|face| [c, orange].contains(face)));
    let (icons, colours) = drawn(&[(0, Icon::Rust, orange)]);
    assert_eq!(icons, [], "`M` is no blank");
    assert!(!colours.contains(&orange));
}

/// A mark that turns shows the spinner's step, in its character's colour and as large as it stands
/// still; another step shapes no row again, and the same character not named to turn stands still.
#[test]
fn a_mark_that_turns_shows_each_step_and_shapes_nothing_again() {
    let text = "… a\n… b";
    let buffer = Buffer::from_text("t", text);
    let second = text.find('b').unwrap() - "… ".len();
    let runs = highlights(text, &[(0..3, Highlight::SessionRunning)]);
    let mut scene = Scene::new(LIMITS, theme());
    let drawn = |scene: &mut Scene, step: u8, turning: &[usize]| {
        let mut atlas = FakeAtlas::default();
        let sprites = Sprites {
            marks: &[0, second],
            turning,
            step,
            ..Sprites::default()
        };
        let look = Look {
            highlights: Some(&runs),
            ..Look::default()
        };
        let view = view(&buffer, 1, look, sprites);
        build(scene, &[pane(0, rect(0, 0, 2, 20), 0, view)], &mut atlas);
        let marks: Vec<_> = (atlas.looked_up.iter())
            .filter_map(|key| key.sprite())
            .collect();
        (marks, scene.quads()[0].color(), scene.shaped_count())
    };
    let (still, green) = (
        (Sprite::Working, 2),
        theme().foreground(Face::SessionRunning),
    );
    let (marks, face, _) = drawn(&mut scene, 4, &[]);
    assert_eq!((marks, face), (vec![still, still], green));
    let (_, _, shaped) = drawn(&mut scene, 0, &[0]);
    for step in [1, 9, 10, 13] {
        let shown = (Sprite::Spinner(step % 10), 2);
        assert_eq!(
            drawn(&mut scene, step, &[0]),
            (vec![shown, still], green, shaped)
        );
    }
}
