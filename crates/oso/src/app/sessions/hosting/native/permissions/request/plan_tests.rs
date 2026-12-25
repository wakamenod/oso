//! A plan's block in its window (ADR 0353, "A plan"): read as a call's, kept read and in place as it is
//! drawn anew, and new to the person's keys each time it is.
//!
//! Must not depend on: the app; the tests lay out an editor's windows.

use std::time::Instant;

use oso_core::frame::{CellRect, Way};
use oso_core::window::{DockSlot, Scroll};

use super::{KEY, Setup};
use crate::app::agent::QUIET;
use crate::app::draw::over::Over;
use crate::app::sessions::hosting::native::permissions::answer::{Current, Early};
use crate::app::sessions::hosting::native::permissions::request::keys::page_of;
use crate::app::sessions::hosting::native::permissions::request::plan::{lay, lay_shown};
use crate::app::sessions::hosting::native::permissions::request::{Waiting, head, put_block};
use crate::app::sessions::hosting::native::widths;
use crate::sessions::driver::event::ask::Plan;
use crate::sessions::native::asks::Form;
use crate::sessions::native::asks::tests::ask;
use crate::sessions::native::plan::Approving;
use crate::sessions::native::request::reading::{Left, Under};
use crate::sessions::native::tail::Part;

/// A plan of rows of each kind: a heading, a list, prose, and a table, whose box goes by the width.
const PLAN: &str = "# Read the loader\n\n- **Stop** at a bad date\n\n日付の誤りで止める。\n\n\
    | Step | What of it is done, in so many words that they wrap |\n|---|---|\n| one | the loader |\n";

/// A session whose plan waits, drawn at its rows' width as `show_request` does.
struct Plans {
    setup: Setup,
    plan: Approving,
    waiting: Waiting,
}

impl Plans {
    fn new(size: (usize, usize), text: &str) -> Self {
        let mut setup = Setup::new(size, "ls");
        let (text, cut, others) = (text.to_owned(), false, Vec::new());
        let mut plan = Approving::new(&Plan { text, cut, others }, 80);
        let native = setup.natives.map.get_mut(&KEY).unwrap();
        let _ = native.rows.set_width(size.1 - 1);
        let title = ((1, 1), size.1 - 1);
        plan.draw(title.1, true);
        put_block(
            &mut setup.editor,
            native,
            (plan.block(), plan.plan().text()),
            title,
        );
        let waiting = Waiting::new(KEY, title, false);
        setup.now = Instant::now();
        Self {
            setup,
            plan,
            waiting,
        }
    }

    /// It is as its window is now: whether it is new to the person.
    fn lay(&mut self, now: Instant) -> bool {
        let native = self.setup.natives.map.get_mut(&KEY).unwrap();
        lay(
            &mut self.setup.editor,
            native,
            (&mut self.plan, &mut self.waiting),
            now,
        )
    }

    /// Its rows are `width` cells wide from now on.
    fn width(&mut self, width: usize) {
        let native = self.setup.natives.map.get_mut(&KEY).unwrap();
        let _ = native.rows.set_width(width);
    }

    /// The frame under way is presented.
    fn seen(&mut self) {
        let view = self.setup.view(true);
        self.plan.plan_mut().look(&view, true);
    }

    fn left(&self) -> Option<Left> {
        self.plan.plan().left()
    }

    /// The transcript's text from the plan on, as its buffer has it.
    fn drawn(&self) -> String {
        let native = &self.setup.natives.map[&KEY];
        let text = (self.setup.editor.buffer(native.buffer).unwrap()).text();
        text.to_string()[native.part_place(Part::Body)].to_owned()
    }
}

#[test]
fn a_plan_is_read_from_its_line_and_the_composer() {
    for slot in [DockSlot::Request, DockSlot::Composer] {
        let mut plan = Plans::new((40, 80), PLAN);
        plan.setup.select(slot);
        assert_eq!(plan.left(), Some(Left::Unread(0)));
        assert!(!plan.plan.plan().reading().allows());
        plan.seen();
        assert_eq!(plan.left(), None, "{slot:?}");
        assert!(plan.plan.plan().reading().allows());
    }
}

#[test]
fn rows_of_a_plan_under_what_a_frame_draws_over_them_are_not_read() {
    let plan = Plans::new((40, 80), PLAN);
    let text = plan.setup.editor.regions(plan.setup.carrier().unwrap());
    let text = text.unwrap().text;
    let row = plan.setup.view(true).rows[2];
    let cells = CellRect {
        row: text.row + row.at,
        column: text.column + 5,
        rows: 1,
        columns: 30,
    };
    for (over, under, left) in [
        (Over::Toast(cells), Under::Message, Left::Message),
        (
            Over::SearchCard(cells),
            Under::Float,
            Left::Unread(row.start),
        ),
        (Over::Below(cells), Under::Float, Left::Unread(row.start)),
        (Over::Pill(cells), Under::Float, Left::Unread(row.start)),
        (Over::KeyList, Under::KeyList, Left::Moment),
    ] {
        let mut plan = Plans::new((40, 80), PLAN);
        plan.setup.over = vec![over];
        assert_eq!(plan.setup.view(true).rows[2].under, Some(under), "{over:?}");
        plan.seen();
        assert_eq!(plan.left(), Some(left), "{over:?}");
        // Once it went, it is read by the next frame.
        plan.setup.over.clear();
        plan.seen();
        assert_eq!(plan.left(), None, "{over:?}");
    }
}

#[test]
fn nothing_of_a_plan_is_read_unwatched_or_in_rows_not_shown_whole() {
    let mut plan = Plans::new((40, 80), PLAN);
    assert!(!plan.setup.view(false).attended);
    // Not wrapped, a row wider than its window is cut.
    let long = "word ".repeat(60);
    let mut wide = Plans::new((40, 80), &long);
    let transcript = wide.setup.transcript;
    wide.setup.editor.set_wraps(transcript, false);
    wide.seen();
    assert_eq!(wide.left(), Some(Left::Unread(0)));
    // Longer than its window, what is below is not read.
    let long: String = (0..80).map(|at| format!("Step {at}.\n\n")).collect();
    plan = Plans::new((30, 80), &long);
    let native = &plan.setup.natives.map[&KEY];
    let window = plan.setup.carrier().unwrap();
    head::show(&mut plan.setup.editor, native, window);
    plan.seen();
    assert!(matches!(plan.left(), Some(Left::Unread(at)) if at > 0));
}

/// A plan drawn anew, or in rows of another width, under the hands of the person who is there takes no key
/// for a quiet wait, however long they had seen it as it was: what they answer is what they see.
#[test]
fn a_plan_drawn_anew_just_before_a_key_waits_again() {
    let table = PLAN;
    let prose = "Read the loader, and stop at a bad date.\n";
    for (what, text, change) in [
        ("a table at another width", table, 0),
        ("rows of another width", prose, 0),
        ("as written", table, 1),
        ("as written", prose, 1),
        ("no colours", table, 2),
    ] {
        let mut plan = Plans::new((40, 80), text);
        plan.seen();
        assert!(plan.plan.plan().reading().allows());
        let later = plan.waiting.came + 20 * QUIET;
        let transcript = plan.setup.transcript;
        let mut line = Current::new((KEY, transcript), true, true, plan.waiting.came);
        line.shown(true, plan.waiting.came);
        let early = |plan: &Plans, line: Current, ms| {
            let at = later + std::time::Duration::from_millis(ms);
            line.early((Some(plan.waiting.came), None), at)
        };
        assert!(!plan.lay(later), "nothing changed");
        assert_eq!(early(&plan, line, 1), None, "{what}");
        match change {
            0 => plan.width(60),
            1 => plan.plan.turn(),
            _ => plan.setup.editor.set_font_lock(false),
        }
        assert!(plan.lay(later), "{what}");
        line.shown(true, later);
        assert_eq!(early(&plan, line, 1), Some(Early::Wait), "{what}");
        assert_eq!(early(&plan, line, 499), Some(Early::Wait), "{what}");
        assert_eq!(early(&plan, line, 500), None, "{what}");
        assert!(!plan.lay(later + QUIET), "once");
        // Nor before a frame of it as it is now was presented.
        if change != 0 || text == table {
            assert!(!plan.plan.plan().reading().allows(), "{what}");
        }
        plan.seen();
        assert!(plan.plan.plan().reading().allows(), "{what}");
    }
}

/// What was read stays read as the plan is drawn for another width, as written and back; and its buffer
/// holds just what is drawn.
#[test]
fn a_plan_drawn_anew_keeps_what_was_read_and_is_what_the_buffer_holds() {
    let mut plan = Plans::new((40, 80), PLAN);
    let first = plan.drawn();
    plan.seen();
    for (width, turn) in [(50, false), (50, true), (79, true), (79, true)] {
        plan.width(width);
        if turn {
            plan.plan.turn();
        }
        plan.lay(Instant::now());
        assert_eq!(plan.drawn(), plan.plan.plan().text().text);
        let (read, of) = plan.plan.plan().reading().lines();
        assert_eq!(read, of, "{width} {turn}");
    }
    // Written and drawn again, at the width it had.
    plan.plan.turn();
    plan.lay(Instant::now());
    assert_eq!(plan.drawn(), first);
}

/// With two windows of different widths on the session there is one text, for the narrower: going from one
/// to the other draws nothing anew and forgets nothing of what was read.
#[test]
fn going_between_two_windows_draws_nothing_anew() {
    let mut plan = Plans::new((40, 160), PLAN);
    let wide = plan.setup.editor.window().id();
    plan.setup.editor.split_window(Way::Across, true).unwrap();
    // As after each event: the narrowest window's width is the rows'.
    let rows = |plan: &mut Plans| {
        let native = plan.setup.natives.map.get_mut(&KEY).unwrap();
        widths::lay(&mut plan.setup.editor, native, &[], &mut 0);
        native.rows.width()
    };
    let narrow = rows(&mut plan);
    assert!(narrow < 80, "{narrow}");
    assert!(plan.lay(Instant::now()));
    plan.seen();
    let (text, came) = (plan.drawn(), plan.waiting.came);
    let read = plan.plan.plan().reading().lines();
    let other = (plan.setup.editor.windows())
        .map(oso_core::window::Window::id)
        .find(|id| {
            *id != wide
                && plan
                    .setup
                    .editor
                    .window_by_id(*id)
                    .unwrap()
                    .docked()
                    .is_none()
        })
        .unwrap();
    for id in [other, wide, other] {
        plan.setup.editor.select_window(id);
        assert_eq!(rows(&mut plan), narrow);
        assert!(!plan.lay(Instant::now()));
        assert_eq!((plan.drawn(), plan.waiting.came), (text.clone(), came));
        assert_eq!(plan.plan.plan().reading().lines(), read);
    }
}

/// A window in the middle of a plan stays where it was in it, as written and back.
#[test]
fn a_window_stays_at_its_place_in_a_plan_drawn_anew() {
    let long: String = (0..200).map(|at| format!("- **Step** {at}.\n")).collect();
    let mut plan = Plans::new((30, 80), &long);
    let window = plan.setup.carrier().unwrap();
    let body = plan.setup.natives.map[&KEY].part_place(Part::Body).start;
    let line = |plan: &Plans| {
        let top = (plan.setup.editor.window_by_id(window).unwrap().scroll()).start;
        plan.drawn()[top - body..]
            .lines()
            .next()
            .unwrap()
            .to_owned()
    };
    let drawn = plan.drawn();
    let row = drawn[..drawn.find("Step 90.").unwrap()]
        .rfind('\n')
        .unwrap()
        + 1;
    let start = body + row;
    let top = Scroll { start, left: 0 };
    head::put(&mut plan.setup.editor, window, start, top);
    let before = line(&plan);
    assert!(before.contains("Step 90."), "{before}");
    plan.plan.turn();
    plan.lay(Instant::now());
    let written = line(&plan);
    assert!(written.contains("- **Step** 90."), "{written}");
    plan.plan.turn();
    plan.lay(Instant::now());
    assert_eq!(line(&plan), before);
}

/// The question before a plan not all read is approved, open as the plan is drawn anew, waits anew too:
/// a `y` pressed just after answers nothing.
#[test]
fn a_question_open_as_the_plan_is_drawn_anew_waits_again() {
    let Plans { setup, waiting, .. } = Plans::new((40, 80), PLAN);
    let Setup {
        mut editor,
        mut natives,
        ..
    } = setup;
    let asked = Instant::now();
    let mut ask = ask(1, KEY, "p1", asked);
    let (text, cut, others) = (PLAN.to_owned(), false, Vec::new());
    let mut plan = Approving::new(&Plan { text, cut, others }, 80);
    let width = natives.map[&KEY].rows.width();
    plan.draw(width, true);
    ask.asked = Some(Form::Plan(Box::new(plan)));
    ask.shown = Some(asked);
    natives.permissions.asks.push(ask);
    natives.permissions.requests.waiting.push(waiting);
    let prompt = editor.ask("Approve?", "keyboard-quit").unwrap();
    let plans = &mut natives.permissions.plans;
    plans.asked_before(prompt, (KEY, "p1"), asked);
    let later = asked + 20 * QUIET;
    assert!(!lay_shown(&mut editor, &mut natives, KEY, later));
    assert!(natives.permissions.plans.question_answers(later));
    let _ = natives.map.get_mut(&KEY).unwrap().rows.set_width(50);
    assert!(lay_shown(&mut editor, &mut natives, KEY, later));
    let plans = &natives.permissions.plans;
    assert!(!plans.question_answers(later + QUIET / 2));
    assert!(plans.question_answers(later + QUIET));
}

/// A plan's headings have no room below them and are not larger, as those of a reply are (ADR 0354): each
/// row of it is one row of the keys' and the reading's count, and one cell high.
#[test]
fn a_plans_headings_have_no_room_and_the_texts_size() {
    let mut plan = Plans::new((60, 80), "# One\n\nWords.\n\n## Two\nMore.");
    for turn in [false, true] {
        if turn {
            plan.plan.turn();
            plan.lay(Instant::now());
        }
        let body = plan.setup.natives.map[&KEY].part_place(Part::Body);
        let mut screen = oso_core::window::Screen::default();
        let window = plan.setup.carrier().unwrap();
        plan.setup.editor.screen_of(window, &mut screen);
        let mut rows = (screen.rows().iter()).filter(|row| row.start >= body.start);
        assert!(rows.clone().count() >= 6);
        assert!(rows.all(|row| row.block.is_none() && !row.scaled));
        assert!(plan.plan.plan().text().headings.is_empty());
    }
}

/// `SPC` pages by the rows in view, so that the first row not read is always among the next page's.
#[test]
fn page_by_page_no_row_of_a_plan_is_passed_over() {
    let steps: String = (0..90).map(|at| format!("Step {at}.\n")).collect();
    let mut plan = Plans::new((30, 80), &steps);
    let window = plan.setup.carrier().unwrap();
    let start = plan.setup.natives.map[&KEY].part_place(Part::Title).start;
    head::show_at(&mut plan.setup.editor, window, start);
    let (id, page) = page_of(&plan.setup.editor, plan.setup.transcript).unwrap();
    assert_eq!(id, window);
    let page = isize::try_from(page).unwrap();
    let mut last = 0;
    for _ in 0..3 {
        plan.seen();
        let rows = plan.setup.view(true).rows;
        let whole = rows.iter().filter(|row| row.under.is_none()).count();
        assert!(rows[0].start <= last, "{} after {last}", rows[0].start);
        last = rows[whole - 1].end;
        assert_eq!(plan.left(), Some(Left::Unread(last)));
        assert!(plan.setup.editor.scroll_view(window, page));
    }
}
