//! The window beside the selected one that takes what a command shows there: a page's text, a
//! judge's page (ADR 0206, ADR 0191), a device (ADR 0357) and a file's previews (ADR 0360).
//!
//! Must not depend on: the app, or what is shown; only an editor's windows.

use oso_core::editor::Editor;
use oso_core::frame::{TooSmall, Way};
use oso_core::window::WindowId;

/// The fewest columns of the only window split at the right, not below: two halves of 40.
pub(in crate::app) const ACROSS: usize = 80;

/// The window after the selected one, docked ones (ADR 0170) apart, or, when there is none, a
/// new one split off the tree's, the selection staying: at the right if `across` is given and
/// that window is at least that many columns wide, else below, as also when the window is too
/// small to split at the right. A docked window selected stands for its host, so what is
/// shown never goes over the transcript its composer is docked under.
///
/// # Errors
///
/// No other window, and none to split off below.
pub(in crate::app) fn other_or_split(
    editor: &mut Editor,
    across: Option<usize>,
) -> Result<WindowId, TooSmall> {
    let here = editor.tiled().0.id();
    if let Some(across) = across
        && lone_columns(editor).is_some_and(|columns| columns >= across)
        && let Ok(other) = editor.split_window(Way::Across, false)
    {
        // A split from a docked window selects its host.
        editor.select_window(here);
        // Made for what is shown, for `q` to delete (ADR 0245).
        editor.note_display(other, true);
        return Ok(other);
    }
    editor.other_or_split_below(|_, window| window.docked().is_none(), false)
}

/// The columns of the tree's window when [`Editor::other_or_split_below`] would split it: the
/// side window not selected and no other window of the tree with room, docked ones apart.
fn lone_columns(editor: &Editor) -> Option<usize> {
    let side = editor.side_window();
    if side == Some(editor.tiled().0.id()) {
        return None;
    }
    let tree = editor.tree_window();
    // Not a docked window, nor one the frame has no room for, nor the browser area's (ADR 0234).
    let others = (editor.frame().windows().iter()).any(|(id, regions)| {
        let docked = (editor.window_by_id(*id)).is_some_and(|window| window.docked().is_some());
        let cells = regions.outer().rows > 0 && regions.outer().columns > 0;
        *id != tree && Some(*id) != side && !editor.in_area(*id) && !docked && cells
    });
    let columns = editor
        .frame()
        .regions(tree)
        .map(|regions| regions.area().columns);
    columns.filter(|_| !others)
}
