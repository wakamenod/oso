//! Tests that a block's rows below a line (ADR 0250) draw no glyph: they hold no text.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use oso_core::buffer::Buffer;

use super::{Look, view};
use crate::pane::{PaneContent, TextView};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme};

/// A block's rows below a line (ADR 0250) hold no text: nothing is shaped or drawn on them, also
/// in a window scrolled far to the left, where a row's first column counts from its own.
#[test]
fn a_blocks_rows_draw_no_glyph_scrolled_or_not() {
    let text = format!("{}\nb\n", "x".repeat(100));
    let mut editor = oso_core::editor::Editor::with_buffer(Buffer::from_text("t", &text));
    // Rows as tall as the fake text system's cells (ADR 0246).
    editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
    editor.set_view_size(oso_core::window::ViewSize::new(5, 40));
    let id = editor.window().buffer();
    let block = oso_core::display_map::Block {
        line: 0,
        rows: 2,
        key: 7,
    };
    assert!(editor.set_blocks(id, 0..3, &[block]));
    for left in [0, 70] {
        let cursor = oso_core::selection::SelectionSet::new(left);
        editor.restore_positions(cursor, oso_core::window::Scroll { start: 0, left });
        let mut screen = oso_core::window::Screen::default();
        editor.screen(&mut screen);
        assert!(screen.rows()[1].block.is_some() && screen.rows()[2].block.is_some());
        let buffer = editor.current().1;
        let look = Look {
            whitespace: true,
            ..Look::default()
        };
        let PaneContent::Text(view) = view(buffer, buffer.revision(), look) else {
            unreachable!("a text view");
        };
        let content = PaneContent::Text(TextView {
            screen: &screen,
            ..view
        });
        let mut scene = Scene::new(LIMITS, theme());
        build(
            &mut scene,
            &[pane(0, rect(0, 0, 5, 40), 0, content)],
            &mut FakeAtlas::default(),
        );
        // Rows of the 10 x 20 px grid with a margin of 8 px, as the labels' tests read them.
        let rows: Vec<i32> = (scene.quads().iter())
            .map(|quad| (quad.position()[1] as i32 - 12) / 20)
            .collect();
        // `b` is scrolled out of view at 70.
        assert!(
            rows.contains(&0) && (left > 0 || rows.contains(&3)),
            "left {left}"
        );
        assert!(!rows.iter().any(|row| (1..3).contains(row)), "left {left}");
    }
}
