//! `TAB` at every cursor of the selected window: spaces up to the next tab stop (ADR 0056,
//! ADR 0101), or a TAB in a Makefile (ADR 0349) and where one parts the fields of a table (ADR 0384).
//!
//! Must not depend on: `command` or `keymap`; the command calls this.

use super::Editor;
use super::indent::keeps_recipe_tabs;
use crate::buffer::{Buffer, EditError, Replacement};

impl Editor {
    /// Inserts spaces at every cursor of the selected window up to the next tab stop, as
    /// one edit; in a Makefile a TAB, which its recipes need (ADR 0349), and one in CSV mode where the separator is a
    /// tab (ADR 0384). A cursor on the line of the one before takes its column from where the
    /// one before now ends, which the display map tells without reading what lies between,
    /// in O(log n) (ADR 0101). A read-only buffer refuses it and nothing changes.
    pub fn tab_to_tab_stop(&mut self) -> Result<(), EditError> {
        let (window, buffer) = self.current();
        if keeps_recipe_tabs(buffer) || buffer.tab_parts_fields() {
            let edits: Vec<_> = window
                .selections
                .iter()
                .map(|selection| Replacement {
                    range: selection.cursor..selection.cursor,
                    text: "\t",
                })
                .collect();
            let id = window.buffer();
            return self.apply_edits(id, &edits);
        }
        let spaces = " ".repeat(buffer.tab_width().get() as usize);
        let cursors = window.selections.iter().map(|selection| selection.cursor);
        let edits: Vec<_> = to_tab_stops(buffer, cursors)
            .into_iter()
            .map(|(at, count)| Replacement {
                range: at..at,
                text: &spaces[..count],
            })
            .collect();
        let id = window.buffer();
        self.apply_edits(id, &edits)
    }
}

/// How many spaces each of `cursors`, ascending, of `buffer` inserts to reach the next tab stop,
/// with where it is. A cursor on the line of the one before takes its column from where the one
/// before now ends, which the display map tells without reading what lies between, in
/// O(log n) (ADR 0101).
pub(super) fn to_tab_stops(
    buffer: &Buffer,
    cursors: impl IntoIterator<Item = usize>,
) -> Vec<(usize, usize)> {
    let display = buffer.display();
    let tab_width = buffer.tab_width();
    let mut spaces = Vec::new();
    // The cursor before this one, its line, and the column it ends at.
    let mut earlier: Option<(usize, usize, usize)> = None;
    for at in cursors {
        let line = buffer.text().offset_to_point(at).row;
        // What lies between keeps its cells, but a tab reaches the next stop from where it
        // now starts, which TabMap tells without reading what lies between, counting from
        // the line's start (ADR 0101).
        let column = match earlier {
            Some((from, row, column)) if row == line => display.column_after(from, column, at),
            // The buffer line's column, as Emacs's `current-column`, folds or not (ADR 0229).
            _ => display.buffer_point(at).column,
        };
        let stop = tab_width.next_stop(column);
        spaces.push((at, stop - column));
        earlier = Some((at, line, stop));
    }
    spaces
}

#[cfg(test)]
mod tests {
    use super::super::edit_tests::{cursors, editor_with, set_at, text};
    use crate::buffer::{Buffer, EditError, ReadOnly};
    use crate::editor::Editor;

    /// A tab stop is reached from the buffer line's column, as Emacs's `current-column`
    /// gives it under a fold, not from where the placeholder leaves the display line
    /// (ADR 0229).
    #[test]
    fn a_tab_stop_after_a_fold_counts_the_buffer_lines_columns() {
        let mut buffer = Buffer::from_text("t", "* A\nbody\nab");
        assert!(buffer.fold(3..10, " ▼"));
        let width = buffer.tab_width();
        // After `b`: column 2 of its buffer line, 6 of the display line.
        assert_eq!(
            super::to_tab_stops(&buffer, [11]),
            [(11, width.next_stop(2) - 2)]
        );
    }

    fn columns(editor: &Editor) -> Vec<usize> {
        let (window, buffer) = editor.current();
        let display = buffer.display();
        let selections = window.selections.iter();
        selections
            .map(|selection| display.offset_to_display_point(selection.cursor).column)
            .collect()
    }

    #[test]
    fn each_cursor_reaches_its_stop_counting_what_earlier_ones_insert() {
        let cases: [(&str, &[usize], &[usize]); 6] = [
            ("abcdef", &[1, 3], &[8, 16]),
            ("abcdef", &[0, 1, 2], &[8, 16, 24]),
            // Wide characters take their cells, whatever their bytes.
            ("日本語の文章", &[0, 6, 18], &[8, 16, 32]),
            // A tab between them still reaches a stop, from where it now starts.
            ("a\tb", &[1, 3], &[8, 24]),
            // A cursor on another line starts from its own column.
            ("ab\ncd", &[1, 4], &[8, 8]),
            ("", &[0], &[8]),
        ];
        for (start, places, expected) in cases {
            let (mut editor, _) = editor_with(start);
            editor.windows[0].selections = set_at(places);
            editor.tab_to_tab_stop().unwrap();
            assert_eq!(columns(&editor), expected, "{start:?} at {places:?}");
        }

        let (mut editor, id) = editor_with("abcdef");
        editor.windows[0].selections = set_at(&[1, 3]);
        editor.tab_to_tab_stop().unwrap();
        let spaces = |n| " ".repeat(n);
        assert_eq!(
            text(&editor, id),
            format!("a{}bc{}def", spaces(7), spaces(6))
        );
        assert_eq!(cursors(&editor.windows[0]), [8, 16]);
    }

    #[test]
    fn a_read_only_buffer_refuses_it_and_nothing_changes() {
        let mut editor = Editor::with_buffer(Buffer::from_bytes("bad", b"a\xff"));
        let id = editor.window().buffer();
        let revision = editor.buffer(id).unwrap().revision();
        assert_eq!(
            editor.tab_to_tab_stop(),
            Err(EditError::ReadOnly(ReadOnly::InvalidUtf8))
        );
        assert_eq!(editor.buffer(id).unwrap().revision(), revision);
    }
}
