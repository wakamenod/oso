//! Text-grid snapshots of inlay hints (ADR 0369): in the lines without a cursor, a match that
//! ends at one, a region over some, a wrapped line and a view scrolled sideways.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::display_map::Hint;

use super::{check_editor, open};

const TEXT: &str = "// n\nlet n = call(one, two);\nlet total = n;\n";

fn check(name: &str, size: (usize, usize), steps: &[&str]) {
    let mut editor = open(TEXT.as_bytes(), size);
    let hints = [
        (10, ": i32"),
        (18, "first: "),
        (23, "last: "),
        (38, ": i32"),
    ];
    let hints = hints.map(|(offset, text)| Hint {
        offset,
        text: text.to_owned(),
    });
    editor.show_hints_everywhere(true);
    let id = editor.window().buffer();
    assert!(editor.set_hints_but_at_cursors(id, 0..3, &hints));
    check_editor(name, TEXT.as_bytes(), editor, steps);
}

#[test]
fn a_line_shows_its_hints_while_no_cursor_is_on_it() {
    let steps = [
        "",
        "C-n",
        "C-n",
        "M-< C-SPC C-n C-n C-e",
        "C-g M-< C-s n",
        "C-s",
    ];
    check("hints", (4, 46), &steps);
}

#[test]
fn a_line_with_hints_wraps_and_scrolls_by_what_shows() {
    let steps = ["", "C-n", "C-n C-e", "C-x x t", "C-p C-e"];
    check("hints_wrapped", (9, 12), &steps);
}
