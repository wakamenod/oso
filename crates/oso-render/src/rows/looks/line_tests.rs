//! Tests of the styles a line oso writes itself takes, by its faces (ADR 0326, ADR 0354).
//!
//! Must not depend on: the GPU or `text`; a fake text system shapes.

use oso_platform::text::FontStyle::{Bold, Regular};

use crate::pane::{Face, Span};
use crate::rows::Rows;
use crate::rows::tests::Recorder;

/// Of a line's faces, the key list's key and group's name (ADR 0326, as amended) and a header's name
/// (ADR 0354) alone are bold, and the same line again shapes nothing.
#[test]
fn a_line_is_bold_only_in_the_faces_that_say_so() {
    let span = |text, face| Span { text, face };
    let spans = [
        span("C-f", Face::KeyListKey),
        span("  open  ", Face::Text),
        span("Files", Face::KeyListGroup),
        span("front", Face::SessionFront),
    ];
    let (mut rows, mut system) = (Rows::default(), Recorder::default());
    rows.line(0, (&spans, &[]), 128, &mut system);
    assert_eq!(system.shaped, ["C-f", "  open  ", "Files", "front"]);
    assert_eq!(system.styles, [Bold, Regular, Bold, Regular]);
    rows.line(0, (&spans, &[]), 128, &mut system);
    assert_eq!(system.shaped.len(), 4, "kept");
}

/// A header's name in bold is in the cells it has in regular, Japanese too, and an escape in it
/// stays regular (ADR 0354).
#[test]
fn a_header_s_bold_name_moves_no_cell() {
    let (mut rows, mut system) = (Rows::default(), Recorder::default());
    let mut line = |name: &str, face| {
        let spans = [
            ("% ", Face::Modeline),
            (name, face),
            (" Rust", Face::Prompt),
        ]
        .map(|(text, face)| Span { text, face });
        let row = rows.line(0, (&spans, &[]), 40, &mut system);
        let cells: Vec<_> = row.glyphs.iter().map(|g| (g.column, g.cells)).collect();
        (cells, std::mem::take(&mut system.styles))
    };
    let (bold, styles) = line("日曜.rs", Face::HeaderName);
    assert_eq!(styles, [Regular, Bold, Regular]);
    let (regular, styles) = line("日曜.rs", Face::Modeline);
    assert_eq!(styles, [Regular], "only the name is shaped again");
    assert_eq!(bold, regular);
    let (_, styles) = line("a\u{1}b", Face::HeaderName);
    assert_eq!(styles.iter().filter(|style| **style == Bold).count(), 2);
}
