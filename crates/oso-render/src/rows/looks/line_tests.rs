//! Tests of the styles a line oso writes itself takes, by its faces (ADR 0326).
//!
//! Must not depend on: the GPU or `text`; a fake text system shapes.

use oso_platform::text::FontStyle::{Bold, Regular};

use crate::pane::{Face, Span};
use crate::rows::Rows;
use crate::rows::tests::Recorder;

/// Of a line's faces, the key list's key and group's name alone are bold, and the same line again
/// shapes nothing (ADR 0326, as amended).
#[test]
fn a_line_is_bold_only_in_the_key_list_s_own_faces() {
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
