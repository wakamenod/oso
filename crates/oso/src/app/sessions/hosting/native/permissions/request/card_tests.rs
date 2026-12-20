//! What a window shows of a plan's card (ADR 0182, "Reading"): its rows as the plan's bytes, and what
//! keeps them from being read, as a call's: what lies over them, another window, a card cut short.
//!
//! Must not depend on: the app; the tests lay out an editor's windows.

use std::time::Instant;

use oso_core::buffer::Mode;
use oso_core::frame::CellRect;
use oso_core::window::DockSlot;

use super::{KEY, Setup};
use crate::app::draw::over::Over;
use crate::sessions::native::asks::Look;
use crate::sessions::native::asks::tests::ask;
use crate::sessions::native::card::{Card, Question};
use crate::sessions::native::request::reading::{Left, READ_AFTER, Under};

/// The rows of the plan, with a wide one last.
const PLAN: &str = "Read the loader.\nStop at a bad date.\n日付の誤りで止める。";

/// A session whose plan waits on its card, docked in the line's place, drawn for 78 cells.
fn plan() -> Setup {
    let mut setup = Setup::new((30, 80), "ls");
    let now = Instant::now();
    let asks = &mut setup.natives.permissions.asks;
    asks.push(ask(1, KEY, "p1", now));
    let (plan, cut) = (PLAN.to_owned(), false);
    let question = Question::new(Card::Plan { plan, cut });
    asks.look(now, |_| Look::Found(question.clone()));
    for ask in asks.unshown() {
        ask.shown = Some(now);
    }
    let question = asks.shown_mut(KEY).and_then(|ask| ask.question_mut());
    let shown = question.unwrap().shown(78, 20);
    setup.natives.permissions.drawn.push((KEY, (78, 20)));
    let card = setup.editor.add_internal_buffer("*card: s*", Mode::Card);
    setup.editor.set_internal_text(card, &shown.text);
    let host = setup.transcript;
    setup.editor.set_dock(host, DockSlot::Card, Some(card));
    setup.natives.map.get_mut(&KEY).unwrap().card = Some(card);
    setup
}

impl Setup {
    /// The question of the plan's card, once it was in front, as it is now, for half a second.
    fn card_seen(&mut self) -> &Question {
        let view = self.view(true);
        let now = self.now;
        self.now += 2 * READ_AFTER;
        let asks = &mut self.natives.permissions.asks;
        let question = (asks.shown_mut(KEY).and_then(|ask| ask.question_mut())).unwrap();
        question.reading.look(&view, true, now);
        question.reading.look(&view, true, now + READ_AFTER);
        question
    }
}

#[test]
fn a_plan_is_read_on_its_card_from_the_card_and_the_composer() {
    for slot in [DockSlot::Card, DockSlot::Composer] {
        let mut setup = plan();
        setup.select(slot);
        let view = setup.view(true);
        let rows: Vec<_> = view.rows.iter().map(|row| (row.start, row.at)).collect();
        assert_eq!(rows, [(0, 1), (17, 2), (37, 3)], "under its title");
        assert_eq!(setup.card_seen().left(), None, "{slot:?}");
    }
}

#[test]
fn rows_of_a_plan_under_a_message_the_search_card_or_the_key_list_are_not_read() {
    let setup = plan();
    let window = setup.editor.dock_window(setup.transcript, DockSlot::Card);
    let text = setup.editor.regions(window.unwrap()).unwrap().text;
    // Over the end of the second row's text.
    let cells = CellRect {
        row: text.row + 2,
        column: text.column + 15,
        rows: 1,
        columns: 30,
    };
    for (over, under, left) in [
        (Over::Toast(cells), Under::Message, Left::Message),
        (Over::SearchCard(cells), Under::Float, Left::Unread(17)),
        (Over::KeyList, Under::KeyList, Left::Moment),
    ] {
        let mut setup = plan();
        setup.over = vec![over];
        let covered = setup.view(true).rows[1].under;
        assert_eq!(covered, Some(under), "{over:?}");
        assert_eq!(setup.card_seen().left(), Some(left), "{over:?}");
        // Once it went, it is read after the wait.
        setup.over.clear();
        assert_eq!(setup.card_seen().left(), None, "{over:?}");
    }
}

#[test]
fn nothing_of_a_plan_is_read_unwatched_or_on_a_card_not_shown_whole() {
    let mut setup = plan();
    assert!(!setup.view(false).attended);
    // Drawn wider than its window: its rows are cut.
    setup.natives.permissions.drawn[0].1 = (120, 20);
    assert!(!setup.view(true).wraps);
    assert_eq!(setup.card_seen().left(), Some(Left::Unread(0)));
    // Its window too short for all of it.
    let mut setup = plan();
    let card = setup.natives.map[&KEY].card.unwrap();
    let text = setup.editor.buffer(card).unwrap().text().to_string();
    setup
        .editor
        .set_internal_text(card, &format!("{text}{}", "\n".repeat(80)));
    assert_eq!(setup.card_seen().left(), Some(Left::Unread(0)));
}
