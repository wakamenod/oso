//! The panes of a prompt's answer row: the answer, or one `*` per character of a passphrase;
//! its default, dim at the row's end while nothing is typed (ADR 0315); and a message.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::minibuffer::{self, PromptLayout};
use oso_core::window::Screen;
use oso_render::{CursorStyle, Masked, Pane, PaneContent, TextMarks, TextView};

use super::{Lines, Parts, content_pane};

/// The panes of the answer's row: the answer, its default while nothing is typed, and a
/// message.
pub(super) fn answer_row_panes<'a>(
    editor: &'a Editor,
    (parts, answer_screen): (&'a Parts<'a>, &'a Screen),
    lines: &'a Lines<'a>,
    list: &mut Vec<Pane<'a>>,
) {
    let layout = &parts.layout;
    if layout.input.columns > 0 {
        // A default shown takes the answer's end, which nothing typed needs (ADR 0315).
        let input = match parts.default {
            Some((_, at)) => CellRect {
                columns: layout.input.columns - at.columns,
                ..layout.input
            },
            None => layout.input,
        };
        let shown = answer(editor, (parts, answer_screen), lines);
        list.push(content_pane(layout, 6, input, shown));
    }
    if let Some((_, at)) = parts.default {
        let default = PaneContent::Lines(&lines.default);
        list.push(content_pane(layout, DEFAULT_PANE, at, default));
    }
    if parts.message.is_some() && layout.message.columns > 0 {
        let message = PaneContent::Lines(&lines.message);
        list.push(content_pane(layout, 7, layout.message, message));
    }
}

/// The cells of a list's count: the end of its room, which is as wide as the widest count (ADR 0354).
pub(super) fn count_cells(parts: &Parts<'_>) -> CellRect {
    let room = parts.layout.count;
    let said = (parts.list.as_ref()).map_or(0, |(_, count)| minibuffer::cells_of(count));
    let columns = said.min(room.columns);
    CellRect {
        column: room.column + room.columns - columns,
        columns,
        ..room
    }
}

/// The pane of a prompt's default, past every tiled window's (`tiled::ids`).
const DEFAULT_PANE: u32 = 1 << 19;

/// The cells around a default shown: a space before it, and ` ↵` after.
pub(super) const DEFAULT_AROUND: usize = 3;

/// The fewest columns a default leaves the answer, as a message does.
const ANSWER_COLUMNS: usize = 8;

/// The innermost prompt's default and the cells it takes at the end of the answer, while
/// nothing is typed, composed or said there (ADR 0315); none where the row has no room for
/// a cell of it.
pub(super) fn shown_default<'a>(
    editor: &'a Editor,
    layout: &PromptLayout,
) -> Option<(&'a str, CellRect)> {
    let prompt = editor.prompt()?;
    let text = prompt.shown_default()?;
    let empty = (editor.buffer(prompt.buffer())).is_some_and(|buffer| buffer.text().is_empty());
    if !empty || prompt.message().is_some() || editor.preedit().is_some() {
        return None;
    }
    let input = layout.input;
    let room = input.columns.saturating_sub(ANSWER_COLUMNS);
    let columns = (minibuffer::cells_of(text) + DEFAULT_AROUND).min(room);
    (columns > DEFAULT_AROUND).then_some((
        text,
        CellRect {
            column: input.column + input.columns - columns,
            columns,
            rows: input.rows.min(1),
            ..input
        },
    ))
}

/// What the answer's pane shows: the prompt's window, or one `*` per character of a
/// passphrase.
fn answer<'a>(
    editor: &'a Editor,
    (parts, screen): (&'a Parts<'a>, &'a Screen),
    lines: &'a Lines<'a>,
) -> PaneContent<'a> {
    if let Some((text, cursor)) = &parts.mask {
        return PaneContent::Masked(Masked {
            text,
            cursor: *cursor,
        });
    }
    let (window, buffer) = editor.current();
    let display = buffer.display();
    let cursor = window.cursor_point(&display);
    PaneContent::Text(TextView {
        display,
        buffer: window.buffer(),
        revision: buffer.revision(),
        screen,
        cursor,
        cursor_style: CursorStyle::Box,
        others: &[],
        // Where the answer's rows were laid out with it (ADR 0104).
        preedit: editor.preedit().filter(|_| screen.preedit().is_some()),
        fills: &lines.fills,
        labels: &[],
        whitespace: false,
        flash: None,
        highlights: None,
        marks: TextMarks::NONE,
        styled: false,
        // What is typed over a list (ADR 0354).
        bold: editor
            .prompt()
            .is_some_and(|prompt| prompt.candidates().is_some()),
        sprites: Default::default(),
        pictures: &[],
        secret: buffer.is_secret(),
        looks: &[],
    })
}
