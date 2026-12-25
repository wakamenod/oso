//! Tests of the styles a line oso writes itself takes, by its faces (ADR 0326, ADR 0354), and of a
//! view whose text is all bold (ADR 0354).
//!
//! Must not depend on: the GPU or `text`; a fake text system shapes.

use oso_platform::text::FontStyle::{Bold, Regular};

use crate::pane::{Face, Span};
use crate::rows::Rows;
use crate::rows::looks::tests::Setup;
use crate::rows::tests::Recorder;

/// Of a line's faces, the key list's key and group's name (ADR 0326, as amended), a header's name, a
/// key to press, on a chip or not, keys in progress and a list's selected name (ADR 0354), and the title of a call's questions (ADR 0353)
/// alone are bold, and the same line again shapes nothing.
#[test]
fn a_line_is_bold_only_in_the_faces_that_say_so() {
    let span = |text, face| Span { text, face };
    let spans = [
        span("C-f", Face::KeyListKey),
        span("  open  ", Face::Text),
        span("Files", Face::KeyListGroup),
        span("front", Face::SessionFront),
        span("RET", Face::Key),
        span(" choose", Face::Prompt),
        span("asks", Face::RequestTitle),
        span(" does ", Face::Prompt),
        span(" y ", Face::MenuKey),
        span(" stops ", Face::MenuNote),
        span(" g ", Face::MenuKeyStay),
        span(" stays ", Face::Text),
        span("-a", Face::MenuKeySwitch),
        span(" then ", Face::Text),
        span("C-x-", Face::OrgStrong),
    ];
    let (mut rows, mut system) = (Rows::default(), Recorder::default());
    rows.line(0, (&spans, &[]), 128, &mut system);
    assert_eq!(
        system.shaped,
        [
            "C-f", "  open  ", "Files", "front", "RET", " choose", "asks", " does ", " y ",
            " stops ", " g ", " stays ", "-a", " then ", "C-x-"
        ]
    );
    assert_eq!(
        system.styles,
        [
            Bold, Regular, Bold, Regular, Bold, Regular, Bold, Regular, Bold, Regular, Bold,
            Regular, Bold, Regular, Bold
        ]
    );
    rows.line(0, (&spans, &[]), 128, &mut system);
    assert_eq!(system.shaped.len(), 15, "kept");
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

/// A list's selected name is one bold stretch however much of it matched, and as many keys as a last
/// row names are all bold (ADR 0354).
#[test]
fn a_matched_name_is_one_stretch_and_eight_keys_are_all_bold() {
    let (mut rows, mut system) = (Rows::default(), Recorder::default());
    let texts: Vec<_> = (0..64).map(|i| format!("{i:02}")).collect();
    let mut line = |index: usize, faces: &[Face]| {
        // Each span has its own text: one shaped before is not shaped again.
        let spans: Vec<_> = (faces.iter().zip(&texts[index * 32..]))
            .map(|(face, text)| Span { text, face: *face })
            .collect();
        rows.line(index, (&spans, &[]), 128, &mut system);
        std::mem::take(&mut system.styles)
    };
    let name = [Face::CompletionName, Face::CompletionNameMatch].repeat(9);
    assert!(line(0, &name).iter().all(|style| *style == Bold));
    let keys = [Face::Key, Face::Prompt].repeat(8);
    assert_eq!(line(1, &keys), [Bold, Regular].repeat(8));
}

/// A view whose text is all bold (ADR 0354) has every row in bold, one with a preedit too, but for an
/// escape; it is reused while it holds, and is regular again once the view is.
#[test]
fn a_bold_view_is_shaped_in_bold_until_it_is_no_longer() {
    let mut setup = Setup::new("日曜 dired\u{1}x");
    setup.rows.set_bold(true);
    let shaped = setup.shaped(None);
    assert_eq!(shaped[0], ("日曜 dired".to_owned(), Bold));
    assert_eq!(shaped.last().unwrap(), &("x".to_owned(), Bold));
    assert_eq!(
        shaped.iter().filter(|(_, style)| *style == Regular).count(),
        1
    );
    assert_eq!(setup.shaped(None), [], "kept");
    setup.rows.set_bold(false);
    assert!((setup.shaped(None).iter()).all(|(_, style)| *style == Regular));
}
