//! Point in `*Spaces*` while a session works: the spinner's frames set the list's text again
//! under the person, so each test puts a frame after every key.
//!
//! Must not depend on: a window, the worker's thread or the clock's exact value.

use std::time::Instant;

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::display_map::Block;
use oso_core::editor::Editor;
use oso_core::frame::{FrameSize, PixelGrid};
use oso_core::key::KeySequence;
use oso_core::window::{Screen, WindowId};

use super::room::Rooms;
use super::{put_rows, shows_any};
use crate::app::sessions::watch::tests::entry;
use crate::dispatch::Dispatcher;
use crate::sessions::list::{Entry, Group, Key, Line, List, Rendered};
use crate::sessions::state::{Reason, State};

/// `*Spaces*` in the side window, selected, as the app shows it.
struct Pane {
    editor: Editor,
    dispatcher: Dispatcher,
    side: WindowId,
    buffer: BufferId,
    lines: Vec<Line>,
}

impl Pane {
    fn showing(rendered: &Rendered) -> Self {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "a"));
        editor.set_frame_size(FrameSize {
            rows: 60,
            columns: 160,
        });
        let buffer = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
        let side = editor.show_side_window(buffer, 44);
        let mut pane = Self {
            editor,
            dispatcher: Dispatcher::new(),
            side,
            buffer,
            lines: Vec::new(),
        };
        pane.draw(rendered);
        pane.editor.select_window(side);
        pane
    }

    /// The list made again, as the app does with each of the spinner's frames.
    fn draw(&mut self, rendered: &Rendered) {
        let scroll = self.editor.window_by_id(self.side).unwrap().scroll();
        let at = (self.side, self.buffer);
        let rooms = Rooms::default().scaled(1.0).at(rendered.rooms.clone());
        put_rows(
            &mut self.editor,
            at,
            &self.lines,
            (rendered, &rooms),
            scroll,
        );
        self.lines.clone_from(&rendered.lines);
    }

    fn keys(&mut self, keys: &str) {
        let keys: KeySequence = keys.parse().unwrap();
        self.dispatcher.handle_keys(&mut self.editor, keys.0);
    }

    /// The line point is on, from 0.
    fn line(&self) -> usize {
        let at = self.editor.window().selections.primary().cursor;
        self.line_of(at)
    }

    /// The line the mark is on, if there is one.
    fn mark(&self) -> Option<usize> {
        let mark = self.editor.window().selections.primary().mark;
        mark.map(|at| self.line_of(at))
    }

    fn line_of(&self, offset: usize) -> usize {
        self.editor.current().1.text().offset_to_point(offset).row
    }
}

/// A clock runs for a mark while its row shows, and a room between two rows leaves the window fewer
/// of them: none runs for one just below the view.
#[test]
fn a_row_is_in_view_as_the_frame_draws_it_with_room_between_rows() {
    let lines: Vec<Line> = (0..40).map(session).collect();
    let mut pane = Pane::showing(&naming(&lines, "·"));
    pane.editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    pane.editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 160,
    });
    let shown = |pane: &Pane| -> Vec<usize> {
        let shows = |line: &usize| shows_any(&pane.editor, pane.side, &[*line]);
        (0..40).filter(shows).collect()
    };
    let rows = pane.editor.window_by_id(pane.side).unwrap().size().rows;
    assert_eq!(shown(&pane), (0..rows).collect::<Vec<_>>());
    // Five rooms of 8 pixels take two rows' place.
    let rooms: Vec<Block> = (0..5)
        .map(|line| Block {
            line,
            height: 8,
            key: 1,
        })
        .collect();
    pane.editor.set_blocks(pane.buffer, 0..40, &rooms);
    assert_eq!(shown(&pane), (0..rows - 2).collect::<Vec<_>>());
}

/// A list that only names its lines, each a row of its own text.
fn naming(lines: &[Line], frame: &str) -> Rendered {
    let mut text = String::new();
    for line in lines {
        if *line != Line::Blank {
            text.push_str(&format!("{frame} {line:?}"));
        }
        text.push('\n');
    }
    Rendered {
        text,
        lines: lines.to_vec(),
        ..Rendered::default()
    }
}

fn session(key: u64) -> Line {
    Line::Session(Key::Hosted(key))
}

fn group(rank: u8) -> Line {
    Line::Header(Group::State(rank))
}

/// Four open groups, two sessions that take a second line among them, and a folded group at the
/// end.
fn entries() -> Vec<Entry> {
    vec![
        entry(1, State::NeedsInput(Reason::Permission), false),
        entry(2, State::NeedsInput(Reason::Question), false),
        entry(3, State::Working, false),
        entry(4, State::Working, false),
        entry(5, State::Done, false),
        entry(6, State::Idle, false),
        entry(7, State::Done, true),
    ]
}

/// Every line but the blank ones, in order.
fn rows(lines: &[Line]) -> Vec<usize> {
    let named = lines.iter().enumerate().filter(|(_, l)| **l != Line::Blank);
    named.map(|(at, _)| at).collect()
}

/// The lines point is on as `key` is pressed until it stays, a spinner's frame after each.
fn walk(pane: &mut Pane, key: &str) -> Vec<usize> {
    let (entries, t) = (entries(), Instant::now());
    let mut list = List::by_state();
    let mut at = vec![pane.line()];
    for frame in 0..60 {
        pane.keys(key);
        list.set_spin(Some(frame));
        pane.draw(&list.render(&entries, 44, t));
        if at.last() == Some(&pane.line()) {
            return at;
        }
        at.push(pane.line());
    }
    panic!("{key} never came to rest: {at:?}");
}

#[test]
fn c_n_and_c_p_reach_every_row_while_the_spinner_turns() {
    let mut list = List::by_state();
    list.set_spin(Some(0));
    let rendered = list.render(&entries(), 44, Instant::now());
    let all = rows(&rendered.lines);
    assert_eq!(rendered.lines.len() - all.len(), 1, "{}", rendered.text);
    assert_eq!(rendered.rooms.len(), 4, "{}", rendered.text);
    let two_lines = rendered.lines.windows(2).filter(|w| w[0] == w[1]).count();
    assert_eq!(two_lines, 2, "{}", rendered.text);
    for (down, up) in [("C-n", "C-p"), ("<down>", "<up>")] {
        let mut pane = Pane::showing(&rendered);
        assert_eq!(walk(&mut pane, down), all, "{down}\n{}", rendered.text);
        let back: Vec<usize> = all.iter().rev().copied().collect();
        assert_eq!(walk(&mut pane, up), back, "{up}\n{}", rendered.text);
    }
}

#[test]
fn n_and_p_reach_every_row_while_the_spinner_turns() {
    let mut list = List::by_state();
    list.set_spin(Some(0));
    let rendered = list.render(&entries(), 44, Instant::now());
    let mut first = rows(&rendered.lines);
    first.retain(|&at| at == 0 || rendered.lines[at] != rendered.lines[at - 1]);
    let mut pane = Pane::showing(&rendered);
    assert_eq!(walk(&mut pane, "n"), first);
    first.reverse();
    assert_eq!(walk(&mut pane, "p"), first);
}

#[test]
fn a_count_of_lines_never_rests_on_a_blank_row() {
    let lines = [Line::Blank, group(0), session(1), group(1), session(2)];
    let mut rendered = naming(&lines, "⠋");
    rendered.rooms = vec![2];
    let mut pane = Pane::showing(&rendered);
    assert_eq!(pane.line(), 1);
    pane.keys("C-u 2 C-n");
    assert_eq!(pane.line(), 3, "past the room, which is no line");
    pane.keys("C-p");
    assert_eq!(pane.line(), 2, "and back");
    pane.keys("C-u 9 C-n");
    assert_eq!(pane.line(), 4, "the last row, not the empty line after it");
    pane.keys("C-u 9 C-p");
    assert_eq!(pane.line(), 1, "the first row, not the blank above it");
}

/// Elsewhere a blank line is a line as any other.
#[test]
fn c_n_stops_on_a_blank_line_of_a_file() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "a\n\nb\n"));
    let mut dispatcher = Dispatcher::new();
    for at in [2, 3, 5] {
        dispatcher.handle_keys(&mut editor, "C-n".parse::<KeySequence>().unwrap().0);
        assert_eq!(editor.window().selections.primary().cursor, at);
    }
}

/// Puts point on line `on` of `was`, draws `now`, and says the line it is on then.
fn kept(was: &[Line], on: usize, now: &[Line]) -> usize {
    let mut pane = Pane::showing(&naming(was, "⠋"));
    let start = pane.editor.current().1.text().line_start(on);
    pane.editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(start);
    assert_eq!(pane.line(), on);
    pane.draw(&naming(now, "⠙"));
    pane.line()
}

#[test]
fn point_on_the_blank_row_goes_to_the_row_under_it() {
    let was = [Line::Blank, group(0), session(1), group(1)];
    assert_eq!(kept(&was, 0, &was), 1);
    let moved = [Line::Blank, group(1), group(0), session(1)];
    assert_eq!(kept(&was, 0, &moved), 1, "another one now");
}

#[test]
fn point_and_the_mark_stay_on_their_line_of_a_sessions_two() {
    let was = [Line::Blank, group(0), session(1), session(1), session(2)];
    let mut above = was.to_vec();
    above.insert(2, session(9));
    assert_eq!(kept(&was, 3, &was), 3);
    assert_eq!(kept(&was, 3, &above), 4, "a row came above");
    let one_line = [Line::Blank, group(0), session(1), session(2)];
    assert_eq!(kept(&was, 3, &one_line), 2, "its second line went");

    let mut pane = Pane::showing(&naming(&was, "⠋"));
    pane.keys("C-n C-n C-SPC C-n C-g");
    assert_eq!((pane.line(), pane.mark()), (4, Some(3)));
    pane.draw(&naming(&above, "⠙"));
    assert_eq!((pane.line(), pane.mark()), (5, Some(4)));
}

/// The list's rooms, as its buffer has them: the line each is below, and its height.
fn rooms(pane: &Pane) -> Vec<(usize, u32)> {
    let display = pane.editor.buffer(pane.buffer).unwrap().display();
    (0..pane.lines.len())
        .map(|line| (line, display.block_height_below(line)))
        .filter(|(_, height)| *height > 0)
        .collect()
}

/// The spinner's frames set the text whole, which takes the rooms with it: they are back at once,
/// and the view and point where they were.
#[test]
fn the_rooms_and_the_view_stay_as_the_spinner_turns() {
    let (entries, t) = (entries(), Instant::now());
    let mut list = List::by_state();
    let first = list.render(&entries, 44, t);
    assert_eq!(first.rooms.len(), 4, "{}", first.text);
    let mut pane = Pane::showing(&first);
    pane.editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    pane.editor.set_frame_size(FrameSize {
        rows: 10,
        columns: 160,
    });
    let wanted: Vec<(usize, u32)> = first.rooms.iter().map(|line| (*line, 8)).collect();
    assert_eq!(rooms(&pane), wanted);
    pane.keys("C-u 9 C-n");
    let at = |pane: &Pane| {
        let mut screen = Screen::default();
        pane.editor.screen_of(pane.side, &mut screen);
        (pane.line(), screen.rows()[0].line, screen.vscroll())
    };
    let was = at(&pane);
    assert!(was.1 > 0, "scrolled: {was:?}");
    for frame in 0..12 {
        list.set_spin(Some(frame));
        pane.draw(&list.render(&entries, 44, t));
        assert_eq!(rooms(&pane), wanted);
        assert_eq!(at(&pane), was, "frame {frame}");
    }
}

/// A group that opens or folds has its rooms with it, and another scale makes each as tall anew.
#[test]
fn rooms_go_with_their_groups_and_take_the_windows_scale() {
    let mut list = List::by_state();
    let (entries, t) = (entries(), Instant::now());
    let mut pane = Pane::showing(&list.render(&entries, 44, t));
    let before = rooms(&pane);
    // The first two groups folded: no room between the two.
    for rank in [0, 1] {
        list.fold(&group([0, 2][rank]));
    }
    pane.draw(&list.render(&entries, 44, t));
    assert_eq!(rooms(&pane).len(), before.len() - 1);
    let set = Rooms::default().scaled(1.0).at(vec![1, 3]);
    for (scale, height) in [(2.0, 16), (1.5, 12), (1.0, 8)] {
        set.scaled(scale).set(&mut pane.editor, pane.buffer);
        assert_eq!(rooms(&pane), [(1, height), (3, height)]);
    }
    // Before the first frame no scale is known, and there is none.
    Rooms::default()
        .at(vec![1])
        .set(&mut pane.editor, pane.buffer);
    assert_eq!(rooms(&pane), []);
}

/// `M->` leaves point on the empty line after the last row, where no row is.
#[test]
fn point_after_the_last_row_goes_to_it_and_not_to_the_top() {
    let lines = [Line::Blank, group(0), session(1), session(2)];
    let mut pane = Pane::showing(&naming(&lines, "⠋"));
    pane.keys("M->");
    pane.draw(&naming(&lines, "⠙"));
    assert_eq!(pane.line(), 3);
}

/// The pane's hint names the keys that select it from any buffer, terminals among them (ADR
/// 0140, as amended on 2026-12-21): `C-u` inside the menu whose head runs `sessions`, or the
/// person's key for `sessions-select`, or `C-u` and a key of `sessions` outside menus, or
/// `M-x` with none bound.
#[test]
fn the_hint_names_the_keys_that_select_the_pane() {
    let dispatcher = Dispatcher::new();
    let built_in = super::enter_keys(
        |name| dispatcher.where_is_anywhere(name),
        dispatcher.menu_head_anywhere("sessions"),
    );
    assert_eq!(built_in, "C-c a C-u s");
    let bound = |select: &'static str, sessions: &'static str, menu: Option<(&str, &str)>| {
        let menu = menu.map(|(menu, head)| (menu.to_owned(), head.to_owned()));
        super::enter_keys(
            move |name| {
                if name == "sessions-select" {
                    select
                } else {
                    sessions
                }
                .to_owned()
            },
            menu,
        )
    };
    assert_eq!(bound("M-x sessions-select", "s-s", None), "C-u s-s");
    assert_eq!(bound("s-e", "C-c a s", Some(("C-c a", "s"))), "s-e");
    assert_eq!(
        bound("M-x sessions-select", "M-x sessions", None),
        "M-x sessions-select"
    );
}
