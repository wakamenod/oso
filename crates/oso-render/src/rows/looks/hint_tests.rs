//! Tests of the style of a row's inlay hints (ADR 0369): italic with highlights and without, apart
//! from the styles of its text, and bounded.
//!
//! Must not depend on: the GPU or `text`; a fake text system shapes.

use oso_core::buffer::{Buffer, BufferId};
use oso_core::display_map::{Hint, MAX_LINE_HINTS};
use oso_core::editor::Editor;
use oso_core::frame::PixelGrid;
use oso_core::syntax::{Highlight, Highlights};
use oso_platform::text::FontStyle::{self, Bold, Italic, Regular};

use super::{MAX_HINT_STRETCHES, MAX_STRETCHES};
use crate::rows::tests::Recorder;
use crate::rows::{Rows, ShapedRow};

/// An editor on `text`, its one line, with a hint of `label` at each of `places`.
fn hinted(text: &str, places: impl IntoIterator<Item = usize>, label: &str) -> (Editor, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", text));
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    let hints: Vec<_> = (places.into_iter())
        .map(|offset| Hint {
            offset,
            text: label.to_owned(),
        })
        .collect();
    let id = editor.current().0.buffer();
    assert!(editor.set_hints(id, 0..1, &hints));
    (editor, id)
}

/// Draws the line once, with `styles` if any.
fn drawn<'a>(
    rows: &'a mut Rows,
    (editor, id): &(Editor, BufferId),
    styles: Option<&Highlights>,
    system: &mut Recorder,
) -> &'a ShapedRow {
    let display = editor.buffer(*id).unwrap().drawn();
    rows.begin(*id, 1);
    rows.set_hints(display.hint_revision());
    let (place, look) = ((None, None), (None, styles));
    rows.view_row(&display, (0, 0..1024), place, look, (system, false))
}

/// The characters of `row` in `style`, as the fake text system's fonts are the styles.
fn in_style(row: &ShapedRow, style: FontStyle) -> String {
    (row.glyphs.iter())
        .filter(|glyph| glyph.key.font().font.0 == style as u16)
        .filter_map(|glyph| char::from_u32(glyph.key.font().glyph.0.into()))
        .collect()
}

#[test]
fn each_of_nine_named_arguments_is_italic_with_colours_and_without() {
    let text = "f(1, 2, 3, 4, 5, 6, 7, 8, 9)";
    let call = hinted(text, (0..9).map(|n| 2 + 3 * n), "n:");
    let mut colours = Highlights::new(text.len());
    colours.replace(0..1, [(1, Some(Highlight::Function))]);
    for styles in [None, Some(&colours)] {
        let (mut rows, mut system) = (Rows::default(), Recorder::default());
        let row = drawn(&mut rows, &call, styles, &mut system);
        assert_eq!(in_style(row, Italic), "n:".repeat(9));
        assert_eq!(
            in_style(row, Regular).replace(' ', ""),
            text.replace(' ', "")
        );
        // Each glyph is in its own cell: no style moves one.
        let columns: Vec<_> = row.graphemes.iter().map(|g| g.column).collect();
        assert_eq!(columns, (0..text.len() + 18).collect::<Vec<_>>());
        // And once it is shaped, nothing is shaped for the same row.
        let shaped = rows.shaped_count();
        drawn(&mut rows, &call, styles, &mut system);
        assert_eq!(rows.shaped_count(), shaped);
    }
}

/// `count` single letters in bold, two columns apart, among dots.
fn bold_letters(count: usize) -> (String, Highlights) {
    let text = "b.".repeat(count);
    let mut styles = Highlights::new(text.len());
    for n in 0..count {
        styles.replace(2 * n..2 * n + 1, [(1, Some(Highlight::SessionStrong))]);
    }
    (text, styles)
}

#[test]
fn hints_take_no_place_from_bold_text_nor_it_from_them() {
    let (text, styles) = bold_letters(MAX_STRETCHES);
    let mixed = hinted(&text, (0..MAX_STRETCHES).map(|n| 2 * n + 1), "h");
    let (mut rows, mut system) = (Rows::default(), Recorder::default());
    let row = drawn(&mut rows, &mixed, Some(&styles), &mut system);
    assert_eq!(in_style(row, Bold), "b".repeat(MAX_STRETCHES));
    assert_eq!(in_style(row, Italic), "h".repeat(MAX_STRETCHES));
}

#[test]
fn a_crafted_row_of_hints_is_cut_into_a_bounded_number_of_pieces() {
    // Far more hints and bold letters than any text has, each of them apart from the next.
    let count = 4 * MAX_LINE_HINTS;
    let (text, styles) = bold_letters(count);
    let crafted = hinted(&text, (0..count).map(|n| 2 * n + 1), "h");
    for styles in [None, Some(&styles)] {
        let (mut rows, mut system) = (Rows::default(), Recorder::default());
        let row = drawn(&mut rows, &crafted, styles, &mut system);
        assert_eq!(in_style(row, Italic), "h".repeat(MAX_HINT_STRETCHES));
        // The hints past those are drawn too, upright.
        let regular = in_style(row, Regular);
        assert_eq!(
            regular.matches('h').count(),
            MAX_LINE_HINTS - MAX_HINT_STRETCHES
        );
        // A piece starts at each hint and after it, as their face does: their style adds none.
        let bold = styles.map_or(0, |_| 2 * MAX_STRETCHES);
        assert!(row.breaks.len() <= 2 * MAX_LINE_HINTS + bold + 1);
    }
    // One bold text with hints all along it: each hint cuts it at most twice.
    let mut bold = Highlights::new(text.len());
    bold.replace(
        0..text.len(),
        [(text.len(), Some(Highlight::SessionStrong))],
    );
    let (mut rows, mut system) = (Rows::default(), Recorder::default());
    let row = drawn(&mut rows, &crafted, Some(&bold), &mut system);
    assert!(row.breaks.len() <= 2 * MAX_LINE_HINTS + 2);
}
