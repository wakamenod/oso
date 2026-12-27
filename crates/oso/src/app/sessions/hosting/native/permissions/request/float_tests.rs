//! The blank row between two questions in their float (ADR 0353): point leaves it whatever put it there,
//! and a question is read by its own rows alone.
//!
//! Must not depend on: the app; the tests open the float in an editor.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::FrameSize;

use super::{Floated, leave_blank, place, row_start};
use crate::sessions::driver::event::ask::Choices;
use crate::sessions::native::request::float::{Float, Row, Says, float};
use crate::sessions::native::request::picks::Picks;

#[path = "float_tall_tests.rs"]
mod tall;

/// Three questions of two options, each five rows with the blank one after it but the last's.
fn picks() -> Picks {
    let asked = |question: &str| Choices {
        question: question.to_owned(),
        header: String::new(),
        options: vec![("Yes".into(), String::new()), ("No".into(), String::new())],
        multi: false,
        others: Vec::new(),
    };
    Picks::new(["First?", "Second?", "Third?"].map(asked).into())
}

/// The float of [`picks`] in a frame of `rows`, and what it shows.
fn opened(rows: usize) -> (Editor, BufferId, Float) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows, columns: 100 });
    let id = editor.add_internal_buffer("*questions: s*", Mode::Questions);
    editor.set_wraps(id, false);
    let shown = float(&picks(), Says::default(), 60);
    editor.set_internal_text(id, &shown.shown.text);
    editor
        .open_request_float(id, place(shown.rows.len()))
        .unwrap();
    (editor, id, shown)
}

fn point(editor: &Editor) -> usize {
    let window = editor.window();
    let cursor = window.selections.primary().cursor;
    editor.shown(window).text().offset_to_point(cursor).row
}

fn put(editor: &mut Editor, shown: &Float, row: usize) {
    let at = row_start(&shown.shown.text, row);
    editor.current_mut().0.selections.move_primary(at);
}

const BLANKS: [usize; 2] = [4, 9];

/// A press, a key or a search that puts point on a blank row: it goes to the question after it, and
/// from any other row it does not move.
#[test]
fn point_leaves_a_blank_row_and_no_other() {
    let (mut editor, _, shown) = opened(40);
    let blank = |row| shown.rows[row] == Row::Blank;
    let rows: Vec<usize> = (0..shown.rows.len()).filter(|&row| blank(row)).collect();
    assert_eq!(rows, BLANKS);
    for row in 0..shown.rows.len() {
        put(&mut editor, &shown, row);
        assert_eq!(leave_blank(&mut editor, &shown), blank(row), "{row}");
        assert_eq!(point(&editor), row + usize::from(blank(row)));
        assert!(!leave_blank(&mut editor, &shown), "{row}: it stays");
    }
}

/// Scrolled either way a row at a time, in a float of any height: point is on no blank row, and the
/// view reaches both ends, never moved back.
#[test]
fn point_rests_on_no_blank_row_as_the_float_scrolls() {
    let mut heights = Vec::new();
    for rows in 5..24 {
        let (mut editor, _, shown) = opened(rows);
        let Some(inner) = editor.buffer_float_layout().map(|at| at.inner) else {
            continue;
        };
        heights.push(inner.rows);
        let last = shown.rows.len() - inner.rows.min(shown.rows.len());
        for (by, end) in [(1, last), (-1, 0)] {
            for _ in 0..shown.rows.len() {
                editor.scroll_buffer_float(by);
                let top = |editor: &Editor| {
                    let window = editor.window();
                    window.top_row(&editor.shown(window).display())
                };
                let before = top(&editor);
                leave_blank(&mut editor, &shown);
                assert_eq!(top(&editor), before, "{rows}: the view stays");
                assert_ne!(shown.rows[point(&editor)], Row::Blank, "{rows}");
            }
            let window = editor.window();
            let top = window.top_row(&editor.shown(window).display());
            assert_eq!(top, end, "{rows} by {by}");
        }
    }
    assert!(heights.iter().any(|&rows| rows < 4), "{heights:?}");
}

/// A question is read once each of its own rows was in view: neither the blank row beside it nor
/// another question's rows count for it, and it does not wait for them.
#[test]
fn a_question_is_read_by_its_own_rows_alone() {
    let read = |views: &[(usize, usize)]| {
        let shown = float(&picks(), Says::default(), 60);
        let mut floated = Floated::default();
        floated.wrote(Says::default(), 60, shown);
        for &view in views {
            floated.look(view, 3, |_, _| false);
        }
        [0, 1, 2].map(|question| floated.read(question))
    };
    // The first's rows are 0..4, the second's 5..9 and the third's 10..14.
    assert_eq!(read(&[(0, 3)]), [false; 3], "but its last row");
    assert_eq!(
        read(&[(0, 4)]),
        [true, false, false],
        "without the blank row"
    );
    assert_eq!(
        read(&[(1, 8)]),
        [false, true, false],
        "but the first's first"
    );
    assert_eq!(read(&[(4, 4)]), [false; 3], "the blank row is none of its");
    assert_eq!(
        read(&[(4, 1), (6, 3)]),
        [false; 3],
        "nor in its first's place"
    );
    assert_eq!(
        read(&[(5, 2), (7, 2)]),
        [false, true, false],
        "in two views"
    );
    assert_eq!(read(&[(0, 15)]), [true; 3]);
    // One row of it under something is not read, whatever of the blank one is.
    let shown = float(&picks(), Says::default(), 60);
    let mut floated = Floated::default();
    floated.wrote(Says::default(), 60, shown);
    floated.look((0, 15), 3, |at, _| at == 8 || BLANKS.contains(&at));
    assert_eq!([0, 1, 2].map(|at| floated.read(at)), [true, false, true]);
}

/// A key that only moves the mark has the float written again, so that `›` and the band go with it;
/// what was read of it stays.
#[test]
fn a_moved_mark_has_the_float_written_again_and_unreads_nothing() {
    let (mut picks, says) = (picks(), Says::default());
    let mut floated = Floated::default();
    assert!(!floated.says(says, 60, picks.spot()), "never written");
    floated.wrote(says, 60, float(&picks, says, 60));
    floated.look((0, 15), 3, |_, _| false);
    assert!(floated.says(says, 60, picks.spot()));
    assert!(!floated.says(says, 61, picks.spot()));
    assert!(!floated.says(Says { unread: true }, 60, picks.spot()));
    let mut marked = Vec::new();
    while picks.move_spot(1) {
        assert!(!floated.says(says, 60, picks.spot()), "{:?}", picks.spot());
        floated.wrote(says, 60, float(&picks, says, 60));
        assert!(floated.says(says, 60, picks.spot()));
        let drawn = floated.drawn().unwrap();
        let row = drawn.shown.text.lines().nth(drawn.marked.start).unwrap();
        assert!(row.starts_with('›'), "{row:?}");
        marked.push(drawn.marked.start);
        assert!(floated.all_read(3));
    }
    // Every option, `Other…` and the send, and neither a question's text nor a blank row.
    assert_eq!(marked, [2, 3, 6, 7, 8, 11, 12, 13, 14]);
}

/// A mark that moves reads nothing by itself: the float has the same rows but for `›`, so what was in
/// view of it still was, and a question lacks the rows it lacked.
#[test]
fn a_mark_that_moves_alone_reads_no_question() {
    let (mut picks, says) = (picks(), Says { unread: true });
    let mut floated = Floated::default();
    let first = float(&picks, says, 60);
    let rows = |float: &Float| -> Vec<String> {
        let rows = float.shown.text.split('\n');
        rows.map(|row| row.replacen('›', " ", 1)).collect()
    };
    let same = (rows(&first), first.rows.clone());
    floated.wrote(says, 60, first);
    // All of the first question's rows but its last, and none of the others'.
    floated.look((0, 3), 3, |_, _| false);
    let read = |floated: &Floated| [0, 1, 2].map(|question| floated.read(question));
    while picks.move_spot(1) {
        let written = float(&picks, says, 60);
        assert_eq!((rows(&written), written.rows.clone()), same);
        floated.wrote(says, 60, written);
        assert_eq!(read(&floated), [false; 3], "{:?}", picks.spot());
        // Looked at again where it was.
        floated.look((0, 3), 3, |_, _| false);
        assert_eq!(read(&floated), [false; 3], "{:?}", picks.spot());
    }
    // The row it lacked is all it lacks.
    floated.look((3, 1), 3, |_, _| false);
    assert_eq!(read(&floated), [true, false, false]);
}

/// The mark's row, put in view as the app does after each move, and what of the float is in view.
fn follow(editor: &mut Editor, shown: &Float, row: usize) -> (usize, usize) {
    put(editor, shown, row);
    editor.follow_cursor();
    in_view(editor)
}

/// The first row of the float in view, and how many of its rows are.
fn in_view(editor: &Editor) -> (usize, usize) {
    let window = editor.window();
    let top = window.top_row(&editor.shown(window).display());
    (top, editor.buffer_float_layout().unwrap().inner.rows)
}

/// In a window of any height the mark's row is in view after each move, and after a resize to any
/// other height; and what is in view lies between the title's row and the keys'.
#[test]
fn the_marks_row_is_in_view_after_a_move_and_after_a_resize() {
    for from in 1..24 {
        for to in 1..24 {
            let (mut editor, _, shown) = opened(from);
            let mut picks = picks();
            loop {
                let row = shown.row_of(picks.spot()).unwrap();
                for height in [from, to, from] {
                    editor.set_frame_size(FrameSize {
                        rows: height,
                        columns: 100,
                    });
                    editor.follow_cursor();
                    if height == from {
                        follow(&mut editor, &shown, row);
                    } else {
                        assert_eq!(point(&editor), row, "a resize moves no mark");
                    }
                    let (top, rows) = in_view(&editor);
                    assert!((top..top + rows).contains(&row), "{from} to {to}: {row}");
                    let regions = editor.buffer_float_layout().unwrap();
                    let inner = regions.inner.row..regions.inner.row + rows;
                    let title = (inner.start > regions.outer.row).then(|| inner.start - 1);
                    let keys = regions.keys_row();
                    assert_eq!(title.is_some(), keys.is_some(), "both or neither");
                    assert!(title.is_none_or(|title| title == regions.outer.row));
                    assert!(keys.is_none_or(|keys| keys == inner.end));
                }
                if !picks.move_spot(1) {
                    break;
                }
            }
        }
    }
}

/// A row that lies under the title's row or the keys' was not seen: only the rows between them
/// count, in a window that got taller or shorter too.
#[test]
fn a_resize_counts_only_the_rows_between_the_title_and_the_keys() {
    let (mut editor, _, shown) = opened(12);
    let mut floated = Floated::default();
    floated.wrote(Says { unread: true }, 60, shown);
    let look = |editor: &Editor, floated: &mut Floated| {
        let view = in_view(editor);
        floated.look(view, 3, |_, _| false);
        (view, [0, 1, 2].map(|question| floated.read(question)))
    };
    // Six rows lie between the title's and the keys'; the second question's are rows 5 to 8.
    let (view, read) = look(&editor, &mut floated);
    assert_eq!((view, read), ((0, 6), [true, false, false]));
    let mut resize = |rows| {
        editor.set_frame_size(FrameSize { rows, columns: 100 });
        editor.follow_cursor();
        look(&editor, &mut floated)
    };
    // Shorter: nothing more is read, and nothing is forgotten.
    assert_eq!(resize(9), ((0, 3), [true, false, false]));
    // The second question's last row lies where the keys' row is: not seen until it is above it.
    assert_eq!(resize(14), ((0, 8), [true, false, false]));
    assert_eq!(resize(15), ((0, 9), [true, true, false]));
    // Room for all, the `Send` row too.
    assert_eq!(resize(30), ((0, 15), [true; 3]));
}

/// The questions' float as the app holds it, driven as the app drives it.
struct Held {
    editor: Editor,
    id: BufferId,
    picks: Picks,
    floated: Floated,
}

impl Held {
    /// The float of `picks`, opened in a frame of `rows`.
    fn open(picks: Picks, rows: usize) -> Self {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows, columns: 100 });
        let id = editor.add_internal_buffer("*questions: s*", Mode::Questions);
        editor.set_wraps(id, false);
        let mut held = Self {
            editor,
            id,
            picks,
            floated: Floated::default(),
        };
        held.show();
        held
    }

    /// As `C-c C-j` opens it: written once its width is known, and again as tall as its rows.
    fn show(&mut self) {
        self.editor.open_request_float(self.id, place(1)).unwrap();
        self.write(true);
        let rows = self.floated.drawn().unwrap().rows.len();
        (self.editor.open_request_float(self.id, place(rows))).unwrap();
        self.floated.drawn = None;
        self.write(true);
    }

    fn write(&mut self, to_mark: bool) {
        let at = (&mut self.editor, self.id);
        self.floated.write(at, &self.picks, to_mark).unwrap();
        let count = self.picks.asked().len();
        if (self.floated).look(in_view(&self.editor), count, |_, _| false) {
            self.floated.write_again();
            let at = (&mut self.editor, self.id);
            self.floated.write(at, &self.picks, to_mark).unwrap();
        }
    }

    /// After an event that may have moved point or the view.
    fn sync(&mut self) {
        self.floated.follow_point(&mut self.editor, &mut self.picks);
        self.write(false);
    }

    fn resize(&mut self, rows: usize, columns: usize) {
        self.editor.set_frame_size(FrameSize { rows, columns });
        self.sync();
    }

    fn mark(&self) -> usize {
        self.floated
            .drawn()
            .unwrap()
            .row_of(self.picks.spot())
            .unwrap()
    }

    fn mark_in_view(&self) -> bool {
        let (top, rows) = in_view(&self.editor);
        (top..top + rows).contains(&self.mark())
    }

    fn rows(&self) -> usize {
        self.floated.drawn().unwrap().rows.len()
    }
}

/// The row that is the first of `question`.
fn first(held: &Held, question: usize) -> usize {
    held.floated.drawn().unwrap().rows_of(question).start
}

/// Two questions with descriptions that wrap in a narrow float, the first multi-choice.
fn wrapping() -> Picks {
    let asked = |multi| Choices {
        question: "Which of these many days should the first version cover?".to_owned(),
        header: "Days".to_owned(),
        options: ["Weekdays", "Saturday", "Sunday", "Holidays"]
            .map(|label| {
                (
                    label.to_owned(),
                    "A copy of the table of that day.".to_owned(),
                )
            })
            .into(),
        multi,
        others: Vec::new(),
    };
    Picks::new(vec![asked(true), asked(false)])
}

/// The wheel down past every option and back up: the view moves by what the wheel turned and by
/// nothing else, `›` is on point's row wherever that is a row the mark goes to, and it is written so.
#[test]
fn the_wheel_alone_moves_the_view_and_the_mark_follows_point() {
    for (picks, height) in [
        (picks(), 9),
        (picks(), 12),
        (wrapping(), 10),
        (wrapping(), 7),
    ] {
        let mut held = Held::open(picks, height);
        let (_, rows) = in_view(&held.editor);
        let last = held.rows() - rows;
        assert!(last > 2, "it scrolls: {last}");
        let mut top = 0_usize;
        for by in [
            vec![1; last + 2],
            vec![-1; last + 2],
            vec![3; last],
            vec![-2; last],
        ]
        .concat()
        {
            held.editor.scroll_buffer_float(by);
            held.sync();
            top = top.saturating_add_signed(by).min(last);
            assert_eq!(in_view(&held.editor), (top, rows), "{height} by {by}");
            let drawn = held.floated.drawn().unwrap();
            let point = point(&held.editor);
            if let Some(spot) = drawn.spot_at(point) {
                assert_eq!(spot, held.picks.spot(), "{height} by {by}");
            }
            assert_eq!(drawn.marked.start, held.mark());
            assert_eq!(
                held.editor.shown(held.editor.window()).text().len(),
                drawn.shown.text.len()
            );
        }
        assert_eq!(top, 0);
    }
}

/// An option ticked and unticked after a scroll: the view stays.
#[test]
fn a_tick_leaves_the_view_where_it_was_scrolled_to() {
    for height in [7, 10, 14] {
        let mut held = Held::open(wrapping(), height);
        for by in [1, 2, 3] {
            held.editor.scroll_buffer_float(by);
            held.sync();
            for _ in 0..2 {
                if !held.mark_in_view() {
                    continue;
                }
                let before = in_view(&held.editor);
                held.picks.take();
                held.floated.write_again();
                held.write(true);
                assert_eq!(in_view(&held.editor), before, "{height} by {by}");
                assert_eq!(point(&held.editor), held.mark());
            }
        }
    }
}

/// The person's own words, on `Other…`'s row, change the text of that row or add rows under it: the
/// first row in view stays, but as far as it takes to have the mark's row in view.
#[test]
fn own_words_leave_the_view_and_the_mark_in_view() {
    let mut held = Held::open(wrapping(), 12);
    while held.picks.move_spot(1) {
        held.write(true);
    }
    held.picks.go_to(1);
    held.write(true);
    let (before, rows) = (in_view(&held.editor), held.rows());
    assert!(before.0 > 0, "scrolled");
    let words = "The days on which a train runs at all, and no other day. ".repeat(6);
    for (words, more) in [("Two days", false), (words.as_str(), true), ("", false)] {
        held.picks.set_own(0, words);
        held.floated.write_again();
        held.write(true);
        assert_eq!(held.rows() > rows, more, "{words}");
        assert!(held.mark_in_view(), "{words}");
        assert_eq!(point(&held.editor), held.mark());
        if !more {
            continue;
        }
        // Rows came above the mark: it is on the last row in view, and no row lower.
        let (top, rows) = in_view(&held.editor);
        assert!(top == before.0 || top + rows == held.mark() + 1, "{top}");
    }
}

/// `C-n` and `C-p` past the last and the first row in view bring the mark into view.
#[test]
fn a_moved_mark_comes_into_view_at_either_edge() {
    for height in 5..16 {
        let mut held = Held::open(wrapping(), height);
        for by in [1, -1] {
            while held.picks.move_spot(by) {
                held.write(true);
                assert!(held.mark_in_view(), "{height}: {:?}", held.picks.spot());
                assert_eq!(point(&held.editor), held.mark());
            }
        }
        // And from a view the wheel took away from it.
        held.editor.scroll_buffer_float(100);
        held.sync();
        held.picks.go_to(0);
        held.write(true);
        assert!(held.mark_in_view(), "{height}");
    }
}

/// The next request's questions, in the buffer the last one's were in and with as many rows, start at
/// their first row, with nothing of them read.
#[test]
fn the_next_requests_questions_start_at_their_first_row() {
    let mut held = Held::open(wrapping(), 10);
    held.editor.scroll_buffer_float(100);
    held.sync();
    assert!(in_view(&held.editor).0 > 0);
    let rows = held.rows();
    // Another call's: the app holds a new float for each request.
    (held.picks, held.floated) = (wrapping(), Floated::default());
    held.write(false);
    assert_eq!(
        (held.rows(), in_view(&held.editor).0),
        (rows, 0),
        "shown on"
    );
    assert_eq!(point(&held.editor), held.mark());
    held.editor.scroll_buffer_float(100);
    held.sync();
    held.editor.close_buffer_float();
    (held.picks, held.floated) = (wrapping(), Floated::default());
    held.show();
    assert_eq!((held.rows(), in_view(&held.editor).0), (rows, 0), "opened");
    assert_eq!(
        [0, 1].map(|question| held.floated.read(question)),
        [false; 2]
    );
}

/// Another width wraps the rows anew: the mark stays on its option, whose row is in view, if there is room
/// for it under its question.
#[test]
fn another_width_leaves_the_mark_on_its_option() {
    for by in 0..14 {
        for height in [7, 10, 16] {
            let mut held = Held::open(wrapping(), height);
            held.editor.scroll_buffer_float(by);
            held.sync();
            for columns in [40, 100, 24, 60, 30, 100] {
                let spot = held.picks.spot();
                held.resize(height, columns);
                assert_eq!(held.picks.spot(), spot, "{by} {height} {columns}");
                // Or the question it is in is taller than the float, and at its first row.
                let question = spot.question().map(|question| first(&held, question));
                let seen = held.mark_in_view() || Some(in_view(&held.editor).0) == question;
                assert!(seen, "{by} {height} {columns}");
            }
        }
    }
}

/// In a window of any height, what the mark is on is out of view once the view was scrolled off its
/// first row, and in view again once the mark's row is shown: so a key takes nothing unseen, and the
/// next one takes it (ADR 0353).
#[test]
fn what_a_key_would_take_is_out_of_view_until_its_row_is_shown() {
    let mut left = 0;
    for rows in 6..24 {
        let mut held = Held::open(wrapping(), rows);
        for spot in held.picks.spots() {
            held.picks.mark(spot);
            held.write(true);
            let out = |held: &Held| held.floated.out_of_view(&held.editor, spot);
            assert!(!out(&held), "{spot:?} in {rows}");
            for by in [100, -100] {
                held.editor.scroll_buffer_float(by);
                held.write(false);
                assert_eq!(out(&held), !held.mark_in_view(), "{spot:?} in {rows}");
                left += usize::from(out(&held));
                held.write(true);
                assert!(!out(&held), "{spot:?} back in {rows}");
            }
        }
    }
    assert!(left > 0, "a view left the mark");
}
