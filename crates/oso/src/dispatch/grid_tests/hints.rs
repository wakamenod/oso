//! Text-grid snapshots of inlay hints (ADR 0369): in the line, with the cursor after one at its
//! place, a match and a region that end at one, a wrapped line and a view scrolled sideways.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::display_map::Hint;

use super::{check_editor, open};

const TEXT: &str = "let n = call(one, two);\nlet total = n;\n";

fn check(name: &str, size: (usize, usize), steps: &[&str]) {
    let mut editor = open(TEXT.as_bytes(), size);
    let hints = [(5, ": i32"), (13, "first: "), (18, "last: "), (33, ": i32")];
    let hints = hints.map(|(offset, text)| Hint {
        offset,
        text: text.to_owned(),
    });
    let id = editor.window().buffer();
    assert!(editor.set_hints(id, 0..2, &hints));
    check_editor(name, TEXT.as_bytes(), editor, steps);
}

#[test]
fn the_cursor_steps_over_a_hint_and_a_region_and_a_match_stop_at_one() {
    let steps = [
        "",
        "M-f",
        "M-f C-f",
        "C-a C-SPC M-f M-f",
        "C-f C-f C-f C-f",
        "C-g C-a C-s n",
    ];
    check("hints", (3, 46), &steps);
}

#[test]
fn a_line_with_hints_wraps_and_scrolls_by_what_shows() {
    let steps = ["C-e", "C-x x t", "C-a M-f M-f M-f", "C-n"];
    check("hints_wrapped", (6, 21), &steps);
}
