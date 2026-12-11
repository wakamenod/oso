//! The store of rows shown before (ADR 0274): rows a pane lets go of come back unshaped, only
//! for the same input, never for a buffer that may hold secrets, and within the budget.
//!
//! Must not depend on: the GPU or `text`; a fake text system shapes.

use oso_core::buffer::{Buffer, BufferId};
use oso_core::display_map::DisplaySnapshot;

use super::tests::Recorder;
use super::{Rows, ShapedRow, Store};
use crate::grid::Grapheme;

/// Two buffers' ids.
fn ids() -> (BufferId, BufferId) {
    let mut editor = oso_core::editor::Editor::default();
    let first = editor.window().buffer();
    (first, editor.add_buffer(Buffer::from_text("other", "")))
}

/// `lines` lines of ideographs, each its own.
fn text(lines: usize) -> String {
    (0..lines)
        .map(|line| char::from_u32(0x4E00 + line as u32).unwrap().to_string() + "\n")
        .collect()
}

/// Draws the 10 lines from `top` of `buffer`, which may hold secrets if `secret`, as a text pane
/// does, and lets go of the rows far from them.
fn page(
    (rows, store, system): (&mut Rows, &mut Store, &mut Recorder),
    (display, buffer, secret): (&DisplaySnapshot, BufferId, bool),
    top: usize,
) {
    rows.begin_buffer((buffer, 1, secret), store);
    for line in top..top + 10 {
        let at = (line, 0..64);
        let shaper = (
            &mut *system as &mut dyn oso_platform::text::TextSystem,
            false,
        );
        rows.view_row_in(display, at, (None, None), (None, None), shaper, store);
    }
    rows.evict(10, top.saturating_sub(10)..=top + 20, Some(store));
}

#[test]
fn paging_back_takes_the_rows_from_the_store_unshaped() {
    let buffer = Buffer::from_text("t", &text(400));
    let display = buffer.display();
    let (id, _) = ids();
    let (mut rows, mut store, mut system) =
        (Rows::default(), Store::default(), Recorder::default());
    for top in (0..400).step_by(10) {
        page(
            (&mut rows, &mut store, &mut system),
            (&display, id, false),
            top,
        );
    }
    assert_eq!(system.shaped.len(), 400, "each row once");
    assert!(store.held().0 > 0, "the rows paged past are kept");
    for top in (0..400).step_by(10) {
        page(
            (&mut rows, &mut store, &mut system),
            (&display, id, false),
            top,
        );
    }
    assert_eq!(system.shaped.len(), 400, "no row again");
    assert!(rows.restored_count() >= 200, "{}", rows.restored_count());
    // What came back is what shaping gives.
    let mut fresh = Rows::default();
    for line in [0, 150, 399] {
        let kept = rows
            .row(&display, line, 0..64, None, &mut system)
            .glyphs
            .clone();
        let shaped = fresh.row(&display, line, 0..64, None, &mut system);
        assert_eq!(kept, shaped.glyphs, "line {line}");
    }
}

#[test]
fn a_window_that_shows_another_buffer_and_then_the_first_shapes_nothing_again() {
    let latin: String = (0..10).map(|line| format!("line {line}\n")).collect();
    let (first, second) = (
        Buffer::from_text("a", &text(10)),
        Buffer::from_text("b", &latin),
    );
    let (one, two) = ids();
    let (mut rows, mut store, mut system) =
        (Rows::default(), Store::default(), Recorder::default());
    let mut show = |display, id| {
        page(
            (&mut rows, &mut store, &mut system),
            (display, id, false),
            0,
        );
    };
    let (first, second) = (first.display(), second.display());
    show(&first, one);
    show(&second, two);
    show(&first, one);
    assert_eq!(system.shaped.len(), 20, "the first buffer's rows came back");
    assert_eq!(rows.restored_count(), 10);
}

#[test]
fn a_buffer_that_may_hold_secrets_puts_nothing_in_the_store_and_takes_nothing_out() {
    let buffer = Buffer::from_text("t", &text(400));
    let display = buffer.display();
    let (one, two) = ids();
    let (mut rows, mut store, mut system) =
        (Rows::default(), Store::default(), Recorder::default());
    for top in (0..400).step_by(10) {
        page(
            (&mut rows, &mut store, &mut system),
            (&display, one, true),
            top,
        );
    }
    // Shown, then another buffer: none of its rows go either.
    page(
        (&mut rows, &mut store, &mut system),
        (&display, two, false),
        0,
    );
    let (held, _) = store.held();
    assert_eq!(held, 0, "no secret row is kept");

    // The same text in an ordinary buffer is kept, and the secret one shapes its own.
    let mut other = Rows::default();
    for top in (0..400).step_by(10) {
        page(
            (&mut other, &mut store, &mut system),
            (&display, two, false),
            top,
        );
    }
    assert!(store.held().0 > 0);
    let shaped = system.shaped.len();
    let mut secret = Rows::default();
    page(
        (&mut secret, &mut store, &mut system),
        (&display, one, true),
        0,
    );
    assert_eq!(system.shaped.len(), shaped + 10, "shaped, not taken");
    assert_eq!(secret.restored_count(), 0);
}

#[test]
fn a_row_is_taken_only_for_the_same_input() {
    let buffer = Buffer::from_text("t", &text(10));
    let display = buffer.display();
    let (one, two) = ids();
    let (mut rows, mut store, mut system) =
        (Rows::default(), Store::default(), Recorder::default());
    page(
        (&mut rows, &mut store, &mut system),
        (&display, one, false),
        0,
    );
    rows.begin_buffer((two, 1, false), &mut store);
    assert_eq!(store.held().0, 10);
    // The same text, at the other scale (ADR 0246): its own glyphs.
    let shaper = (&mut system as &mut dyn oso_platform::text::TextSystem, true);
    let scaled = rows.view_row_in(
        &display,
        (0, 0..64),
        (None, None),
        (None, None),
        shaper,
        &mut store,
    );
    assert!(
        scaled
            .glyphs
            .iter()
            .all(|glyph| glyph.key == glyph.key.scaled())
    );
    assert_eq!(store.held().0, 10, "nothing taken");
    assert_eq!(rows.restored_count(), 0);
    assert_eq!(system.shaped.len(), 11, "shaped at its scale");
}

#[test]
fn the_store_keeps_to_its_budget_and_lets_the_oldest_go_first() {
    let buffer = Buffer::from_text("t", &text(100));
    let display = buffer.display();
    let (one, two) = ids();
    let (mut rows, mut system) = (Rows::default(), Recorder::default());
    let mut sizing = Store::default();
    page(
        (&mut rows, &mut sizing, &mut system),
        (&display, one, false),
        0,
    );
    rows.begin_buffer((two, 1, false), &mut sizing);
    let (count, bytes) = sizing.held();
    let budget = bytes / count * 25;
    let mut store = Store::with_budget(budget);
    let mut rows = Rows::default();
    for top in (0..100).step_by(10) {
        page(
            (&mut rows, &mut store, &mut system),
            (&display, one, false),
            top,
        );
        rows.begin_buffer((two, 1, false), &mut store);
    }
    let (count, bytes) = store.held();
    assert!(
        bytes <= budget && count <= 25,
        "{count} rows, {bytes} of {budget} bytes"
    );
    let shaped = system.shaped.len();
    page(
        (&mut rows, &mut store, &mut system),
        (&display, one, false),
        90,
    );
    assert_eq!(system.shaped.len(), shaped, "the newest are kept");
    page(
        (&mut rows, &mut store, &mut system),
        (&display, one, false),
        0,
    );
    assert_eq!(system.shaped.len(), shaped + 10, "the oldest went");
    store.clear();
    assert_eq!(store.held(), (0, 0));
}

/// A row of `text`, one grapheme a byte, each in `face`.
fn row_of(text: &str, face: crate::pane::Face) -> ShapedRow {
    let graphemes = (0..text.len())
        .map(|at| Grapheme {
            byte: at as u32,
            column: at,
            cells: 1,
            face,
        })
        .collect();
    ShapedRow {
        text: text.to_owned(),
        graphemes,
        ..ShapedRow::default()
    }
}

#[test]
fn a_row_of_the_same_hash_but_another_input_is_not_taken() {
    use crate::pane::Face;
    let mut store = Store::default();
    store.put(row_of("^M", Face::Escape));
    let plain = row_of("^M", Face::Text);
    assert!(
        store.take(plain.input()).is_none(),
        "the same text in another face"
    );
    assert_eq!(store.held().0, 1);
    let escape = row_of("^M", Face::Escape);
    assert!(store.take(escape.input()).is_some());
    assert_eq!(store.held(), (0, 0));
}
