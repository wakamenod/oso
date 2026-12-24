//! The tiled window `C-x b` previews behind its float (ADR 0232): whether it does, the windows
//! docked in it that are not drawn meanwhile, the regions it draws in, and a recent file's lines
//! (PR B) or its buffer with `M-y`'s entry put in (ADR 0233, PR F) as its text pane.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::editor::Editor;
use oso_core::frame::{CellRect, WindowRegions};
use oso_core::window::WindowId;
use oso_render::{CursorStyle, Face, PaneContent, TextMarks, TextView};

use super::WindowCells;
use crate::app::draw::transcript::styled;

/// Whether `C-x b` previews behind its float in the tiled window `id`, which then draws the
/// selected buffer in place of its own (ADR 0232).
pub(in crate::app::draw) fn previews_behind(editor: &Editor, id: WindowId) -> bool {
    editor.window_behind() == Some(id)
}

/// Whether the tiled window `id` is docked in the window `C-x b` previews behind, whose host's
/// buffer that window no longer draws while it does (ADR 0232). A list's place is in the host's
/// own buffer, so what is docked in it stays (ADR 0233).
pub(super) fn docked_behind(editor: &Editor, id: WindowId) -> bool {
    let Some(behind) = editor
        .window_behind()
        .filter(|_| editor.place_behind().is_none())
    else {
        return false;
    };
    let host = editor
        .window_by_id(behind)
        .map(oso_core::window::Window::buffer);
    (editor.window_by_id(id))
        .and_then(oso_core::window::Window::docked)
        .is_some_and(|(docked, _)| Some(docked) == host)
}

/// The regions the tiled window `id`, laid out at `regions`, draws in: while `C-x b` previews
/// behind it, the same area with the gutter the selected buffer takes (ADR 0232).
pub(super) fn drawn_regions(
    editor: &Editor,
    id: WindowId,
    regions: &WindowRegions,
) -> WindowRegions {
    if let Some((_, _, drawn, _)) = editor.drawn_excerpt(id) {
        return drawn;
    }
    match editor.drawn_window(id) {
        Some((_, _, drawn)) if previews_behind(editor, id) => drawn,
        _ => *regions,
    }
}

/// The text pane's content of the tiled window `id` while it draws a file's lines behind the
/// float, read for `C-M-n` (ADR 0232, PR B; ADR 0233, PR E): with a hollow cursor at their place,
/// a row's place's band and matches in `fills`, uncoloured, and named as the prompt's buffer,
/// whose rows are shaped in panes of their own.
pub(super) fn excerpt<'a>(
    editor: &'a Editor,
    id: WindowId,
    cells: &'a WindowCells,
    fills: &'a [(Face, &'a [CellRect])],
) -> Option<PaneContent<'a>> {
    let (display, revision, _, cursor) = editor.drawn_excerpt(id)?;
    let buffer = editor.prompt()?.buffer();
    let cursor = display.offset_to_display_point(cursor);
    Some(PaneContent::Text(TextView {
        display,
        buffer,
        revision,
        screen: &cells.screen,
        cursor,
        cursor_style: CursorStyle::Hollow,
        others: &[],
        preedit: None,
        fills,
        labels: &[],
        whitespace: false,
        flash: None,
        highlights: None,
        styled: false,
        bold: false,
        marks: TextMarks::default(),
        sprites: Default::default(),
        pictures: &[],
        // A file's lines, which may hold secrets: kept out of the renderer's store of rows.
        secret: true,
        looks: &[],
    }))
}

/// The text pane's content of the tiled window `id` while it draws, behind `M-y`'s float, its
/// buffer with the selected entry put in (ADR 0233, PR F): coloured as the buffer is, the
/// entry in `fills`' region face, with a hollow cursor after it, and shaped as the prompt's
/// buffer at a revision of its own, so that no row of the buffer's text is reused for it.
pub(super) fn insertion<'a>(
    editor: &'a Editor,
    id: WindowId,
    cells: &'a WindowCells,
    fills: &'a [(Face, &'a [CellRect])],
) -> Option<PaneContent<'a>> {
    let (display, highlights, buffer, revision, cursor) = editor.drawn_insertion(id)?;
    // Bold and slanted as its own buffer's text is (ADR 0351).
    let styled = editor
        .drawn_window(id)
        .is_some_and(|(_, buffer, _)| styled(buffer));
    Some(PaneContent::Text(TextView {
        display,
        buffer,
        revision,
        screen: &cells.screen,
        cursor,
        cursor_style: CursorStyle::Hollow,
        others: &[],
        preedit: None,
        fills,
        labels: &[],
        whitespace: false,
        flash: None,
        highlights,
        styled,
        bold: false,
        marks: TextMarks::default(),
        sprites: Default::default(),
        pictures: &[],
        // A kill ring's entry, which may hold secrets: kept out of the renderer's store of rows.
        secret: true,
        looks: &[],
    }))
}
