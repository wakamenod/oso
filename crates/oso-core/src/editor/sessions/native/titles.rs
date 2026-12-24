//! Which lines of a native session's transcript are drawn at the scale (ADR 0354, step 9): the host
//! says them for each row it draws, as a reply's level-1 headings.
//!
//! Must not depend on: the host, or what a reply holds.

use std::ops::Range;

use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;

impl Editor {
    /// Draws buffer lines `titles` of the native session buffer `id` at the scale, and no other of
    /// `lines`, which they are among; a line with no text is left out. The windows on it follow in
    /// one splice over the lines, and one that follows its end shows it still. Whether they changed;
    /// false for a buffer that is not a native session's.
    pub fn set_native_titles(
        &mut self,
        id: BufferId,
        lines: Range<usize>,
        titles: &[usize],
    ) -> bool {
        let Some(buffer) = self.buffer(id).filter(|buffer| buffer.is_native_session()) else {
            return false;
        };
        let before = Buffer::display(buffer);
        let following = self.following_rows(id);
        let Some(range) =
            (self.buffer_mut(id)).and_then(|buffer| buffer.set_titles_in(lines, titles))
        else {
            return false;
        };
        self.folds_changed(id, before, range);
        for index in 0..self.windows.len() {
            if self.windows[index].buffer() == id {
                self.sync_wrap(index);
            }
        }
        for index in following {
            self.follow_window(index);
        }
        // A title wraps at fewer cells: before a frame, and not only once the job reports.
        self.wrap_views_on(id);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display_map::DisplaySnapshot;
    use crate::frame::{FrameSize, PixelGrid};
    use crate::window::{Screen, WindowId};

    /// A session's buffer of `text` in a window of `rows` rows of 20 pixels, a scaled line's of 24.
    fn shown(text: &str, rows: usize) -> (Editor, BufferId, WindowId) {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows, columns: 40 });
        editor.set_pixel_grid(PixelGrid::new(10.0, 20.0).with_scaled(12.0, 24.0));
        let id = editor.add_native_session_buffer("*claude: s*");
        editor.show(id);
        editor.set_wraps(id, true);
        editor.replace_native_rows(id, 0..0, text, &[]);
        editor.follow_cursor();
        let window = editor.window().id();
        (editor, id, window)
    }

    fn display(editor: &Editor, id: BufferId) -> DisplaySnapshot {
        editor.buffer(id).unwrap().display()
    }

    fn titled(editor: &Editor, id: BufferId) -> Vec<usize> {
        let display = display(editor, id);
        (0..display.row_count())
            .filter(|line| display.line_scaled(*line))
            .collect()
    }

    #[test]
    fn titles_are_set_among_the_lines_given_alone() {
        let (mut editor, id, window) = shown("a\nb\n\nc\nd\n", 20);
        assert_eq!(editor.rows_px(window), Some(6 * 20));
        assert!(editor.set_native_titles(id, 0..5, &[0, 3]));
        assert_eq!(titled(&editor, id), [0, 3]);
        assert_eq!(editor.rows_px(window), Some(6 * 20 + 2 * 4));
        assert!(!editor.set_native_titles(id, 0..5, &[0, 3]), "the same");
        // Line 0 is not among them, and line 2 is empty; nor is one outside of them taken.
        assert!(editor.set_native_titles(id, 1..4, &[1, 2, 4]));
        assert_eq!(titled(&editor, id), [0, 1]);
        // Past the end, and on the empty last line.
        assert!(!editor.set_native_titles(id, 5..90, &[5, 6, 80]));
        assert!(editor.set_native_titles(id, 0..90, &[]));
        assert_eq!(titled(&editor, id), [0_usize; 0]);
        assert_eq!(editor.rows_px(window), Some(6 * 20));
        // No other buffer has any.
        let other = editor.add_internal_buffer("*o*", crate::buffer::Mode::Fundamental);
        assert!(!editor.set_native_titles(other, 0..1, &[0]));
    }

    #[test]
    fn a_title_moves_with_rows_put_before_it() {
        let (mut editor, id, _) = shown("a\nb\n", 20);
        editor.set_native_titles(id, 0..2, &[1]);
        editor.replace_native_rows(id, 0..0, "x\ny\n", &[]);
        assert_eq!(titled(&editor, id), [3]);
        // Right before it, too.
        editor.replace_native_rows(id, 6..6, "z\n", &[]);
        assert_eq!(titled(&editor, id), [4]);
        // Its line drawn again as another text is not one.
        editor.replace_native_rows(id, 8..10, "q\n", &[]);
        assert_eq!(titled(&editor, id), [0_usize; 0]);
    }

    #[test]
    fn a_title_wraps_at_its_own_cells_and_a_window_at_the_end_follows() {
        let long = "word ".repeat(7) + "ends\n";
        let text = "line\n".repeat(30) + &long;
        let (mut editor, id, window) = shown(&text, 10);
        let rows = |editor: &Editor| {
            let mut screen = Screen::default();
            editor.screen_of(window, &mut screen);
            let last = screen.rows().last().unwrap();
            assert_eq!(last.end, text.len(), "its last row is in view");
            screen.rows().iter().filter(|row| row.scaled).count()
        };
        editor.follow_cursor();
        assert_eq!(rows(&editor), 0);
        let before = editor.rows_px(window).unwrap();
        // 39 cells fit a row of the text's, and not one of larger cells. The budget is small in tests.
        editor.refill_wraps();
        assert!(editor.set_native_titles(id, 30..31, &[30]));
        assert_eq!(rows(&editor), 2);
        assert_eq!(editor.rows_px(window), Some(before - 20 + 2 * 24));
        editor.refill_wraps();
        assert!(editor.set_native_titles(id, 0..31, &[]));
        assert_eq!(rows(&editor), 0);
        assert_eq!(editor.rows_px(window), Some(before));
    }
}
