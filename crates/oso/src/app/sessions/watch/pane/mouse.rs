//! A click on `*Spaces*` in the side window (ADR 0131, step 2b; ADR 0140, Q5): point goes to
//! the row under it. On the selected list the row then does what `RET` does there; on a list
//! not selected the click selects it and does nothing more, so that the person sees it has
//! their keys first. A click on a row's fold mark folds, selected or not. The wheel is
//! `wheel`'s, as in any window.
//!
//! Must not depend on: how a frame is drawn, beyond where a window's text is.

use oso_core::buffer::Mode;
use oso_core::editor::{Editor, RowAction, SessionRequest};
use oso_core::selection::SelectionSet;
use oso_core::window::{Screen, WindowId};
use oso_platform::window::Position;

use crate::app::App;
use crate::commands::agent_sessions::{FOLDS, row_mark};

/// The line of the list whose row holds pixel `y` of the text of `window`, from its top, on the rows
/// the frame draws (ADR 0246). `None` for the room between two rows, which is no row's (ADR 0250),
/// and below the last row.
fn line_pressed(editor: &Editor, window: WindowId, y: u32) -> Option<usize> {
    let mut screen = Screen::default();
    editor.screen_of(window, &mut screen);
    let row = &screen.rows()[screen.row_at(y)?];
    row.block.is_none().then_some(row.line)
}

impl App {
    /// A left press at `at` on `window`. True if it fell on the text of `*Spaces*` in the side
    /// window and was taken there; false leaves it to the press's other routes.
    pub(in crate::app) fn sessions_pressed(&mut self, window: WindowId, at: Position) -> bool {
        if self.editor.side_window() != Some(window) || self.oso_holds_input() {
            return false;
        }
        let shows_list = self
            .editor
            .window_by_id(window)
            .and_then(|shown| self.editor.buffer(shown.buffer()))
            .is_some_and(|buffer| buffer.mode() == Mode::Sessions);
        let cell = self
            .view
            .as_ref()
            .map(|view| view.render_state.pixel_grid())
            .and_then(|grid| self.editor.frame().cell_at(grid, at.x, at.y));
        let text = self
            .editor
            .frame()
            .regions(window)
            .map(|regions| regions.text);
        let (Some((row, column)), Some(text), true) = (cell, text, shows_list) else {
            return false;
        };
        if !(text.row..text.row + text.rows).contains(&row)
            || !(text.column..text.column + text.columns).contains(&column)
        {
            return false;
        }
        let was_selected = self.editor.tiled().0.id() == window;
        // Read from the rows drawn now, before selecting lays the frame out again.
        let line = (self.place_in_text(window, at))
            .and_then(|(y, _)| line_pressed(&self.editor, window, y));
        self.editor.select_window(window);
        let Some(line) = line else {
            // Below the last row, or between two: the list is selected, and nothing more.
            self.request_redraw();
            return true;
        };
        let (shown, buffer) = self.editor.current();
        let lines = buffer.text();
        let (start, end) = (lines.line_start(line), lines.line_end(line));
        // As the keys read a row: its mark past its indent and guides.
        let row = row_mark(lines.chunks_in_range(start..end).flat_map(str::chars));
        let on_fold = row.is_some_and(|(indent, mark)| {
            column - text.column + shown.scroll().left == indent && FOLDS.contains(&mark)
        });
        self.editor.current_mut().0.selections = SelectionSet::new(start);
        self.editor.follow_cursor();
        let action = if on_fold {
            RowAction::Fold
        } else if was_selected {
            RowAction::Show
        } else {
            // The list was not selected: selecting it and moving point is all (Q5).
            self.request_redraw();
            return true;
        };
        // As the row's key asks, so that the list renders again after it as after a key.
        self.editor
            .request_session(SessionRequest::Row { line, action });
        self.request_redraw();
        true
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::{Buffer, Mode};
    use oso_core::display_map::Block;
    use oso_core::editor::Editor;
    use oso_core::frame::{FrameSize, PixelGrid};

    use super::line_pressed;

    /// A row is as tall as it is drawn, and a room of a few pixels between two takes none of it.
    #[test]
    fn a_press_is_on_the_row_whose_pixels_hold_it_and_on_none_in_the_room_between_two() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "a"));
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 100,
        });
        editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
        let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
        editor.set_internal_text(list, " ▾ one\n   ○  a\n ▸ two\n ▸ three\n");
        let side = editor.show_side_window(list, 44);
        let on = |editor: &Editor, ys: [u32; 6]| ys.map(|y| line_pressed(editor, side, y));
        let plain = [0, 19, 20, 40, 79, 100].map(|y| (y < 100).then_some(y as usize / 20));
        assert_eq!(on(&editor, [0, 19, 20, 40, 79, 100]), plain);
        let room = |line| Block {
            line,
            height: 8,
            key: 1,
        };
        editor.set_blocks(list, 0..4, &[room(1), room(2)]);
        // One and its session, then 8 pixels, two, 8 pixels, three.
        assert_eq!(
            on(&editor, [39, 40, 47, 48, 67, 68]),
            [Some(1), None, None, Some(2), Some(2), None]
        );
        assert_eq!(
            on(&editor, [75, 76, 95, 96, 115, 116]),
            [None, Some(3), Some(3), Some(4), Some(4), None]
        );
    }
}
