//! The title of a call's questions on the first row of their float, inside its frame (ADR 0353).
//!
//! Must not depend on: key presses or commands; a frame only reads the words it is given.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatRegions};
use oso_core::minibuffer::cells_of;
use oso_render::{Face, Span};

use super::super::beneath::Asked;
use super::super::float::inside;
use super::{Edges, ROW_GAP, cells, row_of};

/// What the key that sends the answers does, in the words its float's last row says it with.
const SENDS: &str = "send";

/// What the keys' row of a call's questions' float says of its answers.
#[derive(Default)]
pub(super) struct Answers<'a> {
    /// How many questions have one, at the row's right, and where that is, if it is there.
    pub(super) count: Option<Span<'a>>,
    pub(super) at: Option<CellRect>,
    /// The chip of the key that sends them, once it does.
    pub(super) ready: Option<(CellRect, Face)>,
}

/// Whether buffer `id` is a call's questions' float's.
pub(super) fn questions(editor: &Editor, id: BufferId) -> bool {
    editor
        .buffer(id)
        .is_some_and(|buffer| buffer.mode() == Mode::Questions)
}

impl<'a> Edges<'a> {
    /// Its title, `asked`, on the first row inside the frame at `regions`, and none on its edge: none
    /// where the float has no row of padding for it.
    pub(super) fn title_inside(&mut self, asked: &'a str, regions: &FloatRegions) {
        self.title = [Span {
            text: asked,
            face: Face::RequestTitle,
        }];
        let columns = cells(&self.title);
        self.first = inside::title_row(regions)
            .filter(|_| columns > 0)
            .map(|row| row_of(regions.inner, row, regions.inner.column, columns));
        self.asked = true;
    }

    /// At the right of its keys' row, how many questions have an answer, or how many rows a narrowed
    /// list has (ADR 0253), where the keys leave room for it; and once every question was read and
    /// has one, the key that sends them on a chip (ADR 0353).
    pub(super) fn say_left(&mut self, asked: &'a Asked, regions: &FloatRegions) {
        let Some(keys) = self.on_row else {
            return;
        };
        let (inner, columns) = (regions.inner, cells_of(&asked.count));
        let end = inner.column + inner.columns;
        if columns > 0 && keys.column + keys.columns + ROW_GAP + columns <= end {
            self.answers.count = Some(Span {
                text: &asked.count,
                face: Face::Prompt,
            });
            self.answers.at = Some(row_of(inner, keys.row, end - columns, columns));
        }
        if !self.asked {
            return;
        }
        let mut column = keys.column;
        for at in (0..self.key_spans).step_by(4) {
            let key = cells(&self.keys[at..=at]);
            if asked.ready && self.keys[at + 2].text == SENDS {
                self.keys[at].face = Face::MenuKey;
                self.answers.ready = Some((row_of(inner, keys.row, column, key), Face::MenuKey));
            }
            column += cells(&self.keys[at..at + 4]);
        }
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Mode;
    use oso_core::editor::Editor;
    use oso_core::frame::{Bound, FloatPlace, FrameSize, Percent};
    use oso_render::Face;

    use super::super::{EdgeKeys, Edges};
    use super::Asked;
    use crate::dispatch::Dispatcher;

    /// A questions' float in a frame of `columns`, its keys' row as `asked` has it: what its right
    /// says and the cells it starts at, how many cells of keys are before it, and the words on chips.
    fn keys_row(columns: usize, asked: &Asked) -> (Option<(String, usize)>, usize, Vec<String>) {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows: 40, columns });
        let id = editor.add_internal_buffer("*questions: s*", Mode::Questions);
        editor.set_internal_text(id, " Which?\n› ○  1 A\n");
        let bound = |max| Bound {
            max,
            share: Percent::new(100),
            least: 1,
        };
        let place = FloatPlace::Centred {
            columns: bound(78),
            rows: bound(2),
        };
        editor.open_request_float(id, place).unwrap();
        let regions = editor.buffer_float_layout().unwrap();
        let mut keys = EdgeKeys::default();
        keys.update(&editor, &Dispatcher::new(), None);
        let edges = Edges::of(&editor, (&keys, asked), false).unwrap();
        let left = (edges.answers.at).map(|at| {
            assert_eq!(Some(at.row), regions.keys_row());
            assert_eq!(
                at.column + at.columns,
                regions.inner.column + regions.inner.columns
            );
            (
                edges.answers.count.as_ref().unwrap().text.to_owned(),
                at.column,
            )
        });
        let chips = (edges.keys.iter())
            .filter(|key| key.face == Face::MenuKey)
            .map(|key| key.text.to_owned())
            .collect();
        let (_, _, framed) = Edges::frame(Some(&edges), false);
        assert_eq!(
            framed.len(),
            usize::from(asked.ready && edges.answers.ready.is_some())
        );
        (
            left,
            edges.on_row.map_or(0, |at| at.column + at.columns),
            chips,
        )
    }

    fn asked(count: &str, ready: bool) -> Asked {
        Asked {
            count: count.to_owned(),
            ready,
            ..Asked::default()
        }
    }

    /// The key that sends is on a chip once every question was read and has an answer, and no other
    /// key is ever.
    #[test]
    fn the_key_that_sends_is_on_a_chip_once_all_is_ready() {
        assert_eq!(keys_row(120, &asked("", false)).2, Vec::<String>::new());
        assert_eq!(keys_row(120, &asked("", true)).2, ["C-c C-c"]);
    }

    /// How many have an answer stands at the right of the keys' row, a gap after the keys, and in no
    /// float with less room.
    #[test]
    fn the_count_is_at_the_right_of_the_keys_where_it_has_room() {
        let count = "1 of 2 answered";
        let (left, _, _) = keys_row(120, &asked(count, false));
        assert_eq!(left.unwrap().0, count);
        assert_eq!(keys_row(120, &asked("", false)).0, None, "one question");
        let (mut with, mut without) = (0, 0);
        for columns in 20..120 {
            match keys_row(columns, &asked(count, false)) {
                (Some((_, at)), keys, _) => {
                    assert!(keys < at, "{columns}");
                    with += 1;
                }
                (None, ..) => without += 1,
            }
        }
        assert!(with > 0 && without > 0, "{with} {without}");
    }
}
