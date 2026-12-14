//! The terminals a frame shows (ADR 0120): each one's rows once, however many windows show
//! it, the floating terminal's too (ADR 0202).
//!
//! Must not depend on: key presses or commands; a frame only reads what the terminals last
//! drew.

use oso_core::editor::Editor;
use oso_render::GridRow;

use crate::terminal::hosted::Terminals;

/// Every terminal a window shows, its rows once however many windows show it, into `rows`,
/// and which of them each one's are into `grids`, emptied first (ADR 0120): the floating
/// terminal's too, while the float shows it (ADR 0202).
pub(super) fn shown_grids<'a>(
    (editor, terminals): (&Editor, &'a Terminals),
    rows: &mut Vec<GridRow<'a>>,
    grids: &mut Vec<(oso_core::buffer::BufferId, std::ops::Range<usize>)>,
) {
    grids.clear();
    let float = editor
        .buffer_float_layout()
        .and_then(|_| editor.buffer_float());
    let tiled = editor.frame().windows().iter().filter_map(|(id, _)| {
        editor
            .window_by_id(*id)
            .map(oso_core::window::Window::buffer)
    });
    // A terminal `C-x b` previews behind its float, as its program last drew it (ADR 0232).
    let behind = editor.preview_behind().map(|(_, buffer)| buffer);
    for buffer in tiled.chain(float).chain(behind) {
        if grids.iter().any(|(shown, _)| *shown == buffer) {
            continue;
        }
        if let Some(hosted) = terminals.get(buffer) {
            let start = rows.len();
            hosted.grid.rows_into(rows);
            grids.push((buffer, start..rows.len()));
        }
    }
}
