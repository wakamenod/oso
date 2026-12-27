//! The faces of inlay hints among highlighted and plain text (ADR 0369).
//!
//! Must not depend on: `capture`, `paint` or a font backend.

use oso_core::display_map::Hint;
use oso_core::editor::Editor;

use super::*;

/// An inlay hint keeps its own face among highlighted text, on the current line's band and in a
/// selection there (ADR 0369).
#[test]
fn an_inlay_hint_has_its_own_face_in_its_line_and_in_a_selection() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "abcd"));
    let id = editor.current().0.buffer();
    let hints = [(1, "12"), (3, "34")].map(|(offset, text)| Hint {
        offset,
        text: text.to_owned(),
    });
    assert!(editor.set_hints(id, 0..1, &hints));
    let buffer = editor.buffer(id).unwrap();
    let runs = highlights("abcd", &[(0..4, Highlight::Keyword)]);
    let (band, region) = ([rect(0, 0, 1, 8)], [rect(0, 4, 1, 4)]);
    let fills: [(Face, &[CellRect]); 2] = [(Face::CurrentLine, &band), (Face::Region, &region)];
    for highlights in [Some(&runs), None] {
        let look = Look {
            highlights,
            fills: &fills,
            ..Look::default()
        };
        let mut content = view(buffer, 1, look);
        let PaneContent::Text(text) = &mut content else {
            unreachable!("a view of text");
        };
        text.display = buffer.drawn();
        let mut scene = Scene::new(LIMITS, theme());
        build(
            &mut scene,
            &[pane(0, rect(0, 0, 1, 20), 0, content)],
            &mut FakeAtlas::default(),
        );
        let k = highlights.map_or(Face::Text, |_| Face::SyntaxKeyword);
        let (t, hint) = (Face::Text, Face::InlayHint);
        // By colour, as a hint's is another face's too.
        let drawn: Vec<_> = scene.quads().iter().map(|quad| quad.color()).collect();
        let theme = theme();
        let expected = [k, hint, hint, k, t, hint, hint, t].map(|face| theme.foreground(face));
        assert_eq!(drawn, expected);
    }
}
