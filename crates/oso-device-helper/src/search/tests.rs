//! The search over a made-up screen whose clock goes on with each question.
//!
//! Must not depend on: a framework of Apple's, or the time of the day.

use std::time::{Duration, Instant};

use super::{
    ELEMENTS, Element, FIRST, Fault, Found, Frame, Id, Says, Service, WHOLE, Wait, role, search,
    still, subrole, traits,
};

mod names;
mod typing;

/// What the made-up app does as its time goes on.
type Changes = Box<dyn FnMut(&mut Vec<(Id, Element)>, Duration) + Send>;

/// Makes another thing of one.
type Change = fn(&mut Element);

/// What lies later in the list is on top.
struct MadeUp {
    all: Vec<(Id, Element)>,
    /// Its parts of other processes, which only points find.
    apart: Vec<(Id, Element)>,
    size: (f64, f64),
    start: Instant,
    now: Instant,
    takes: Duration,
    /// The question of this number has no answer.
    silent: Option<usize>,
    /// What the first question takes more than the others.
    first: Duration,
    asked: usize,
    changes: Changes,
    /// The names and values of its elements, and which were asked for: with the value or not.
    words: Vec<(Id, &'static str, &'static str)>,
    said: Vec<(Id, bool)>,
    /// The one whose value goes on.
    cut: Option<Id>,
}

fn id(object: u64) -> Id {
    Id { process: 1, object }
}

fn thing(role: u64, sides: [f64; 4]) -> Element {
    let [x, y, width, height] = sides;
    Element {
        frame: Frame {
            x,
            y,
            width,
            height,
        },
        role,
        subrole: 0,
        traits: 0,
        enabled: true,
        remote: false,
        children: Vec::new(),
    }
}

impl MadeUp {
    /// An app of 320 by 640 with these in it, numbered from 1.
    fn new(things: Vec<Element>) -> Self {
        let mut app = thing(1, [0.0, 0.0, 320.0, 640.0]);
        app.children = (1..=things.len() as u64).map(id).collect();
        let now = Instant::now();
        let all = [app].into_iter().chain(things).zip(0..);
        Self {
            all: all.map(|(element, at)| (id(at), element)).collect(),
            apart: Vec::new(),
            size: (320.0, 640.0),
            start: now,
            now,
            takes: Duration::from_millis(1),
            silent: None,
            first: Duration::ZERO,
            asked: 0,
            changes: Box::new(|_, _| {}),
            words: Vec::new(),
            said: Vec::new(),
            cut: None,
        }
    }

    fn asks(&mut self, wait: Wait<'_>) -> Result<(), Fault> {
        if (wait.stopped)() {
            return Err(Fault::Stopped);
        }
        self.asked += 1;
        self.now += self.takes;
        if self.asked == 1 {
            self.now += self.first;
        }
        if self.silent == Some(self.asked) || self.now > wait.until {
            self.now = wait.until;
            return Err(Fault::Silent);
        }
        (self.changes)(&mut self.all, self.now - self.start);
        Ok(())
    }

    fn finds(&mut self) -> Result<Found, Fault> {
        search(self, &|| false)
    }

    /// The left and the top of each place found, in points, and whether it is a field.
    fn places(&mut self) -> Vec<(i32, i32, bool)> {
        corners(&self.finds().unwrap(), self.size)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "whole points of a small screen"
)]
fn corners(found: &Found, (width, height): (f64, f64)) -> Vec<(i32, i32, bool)> {
    let part = |at: u16, side: f64| (f64::from(at) / f64::from(u16::MAX) * side).round() as i32;
    let places = found.places().into_iter();
    places
        .map(|place| {
            let at = place.corner();
            (part(at.x, width), part(at.y, height), place.is_field())
        })
        .collect()
}

impl Service for MadeUp {
    fn size(&self) -> (f64, f64) {
        self.size
    }

    fn now(&self) -> Instant {
        self.now
    }

    fn front(&mut self, wait: Wait<'_>) -> Result<Option<Id>, Fault> {
        self.asks(wait)?;
        Ok(self.all.first().map(|(id, _)| *id))
    }

    fn element(&mut self, id: Id, wait: Wait<'_>) -> Result<Option<Element>, Fault> {
        self.asks(wait)?;
        let mut all = self.all.iter().chain(&self.apart);
        Ok(all.find(|(its, _)| *its == id).map(|(_, it)| it.clone()))
    }

    fn says(&mut self, id: Id, value: bool, wait: Wait<'_>) -> Result<Says, Fault> {
        self.asks(wait)?;
        self.said.push((id, value));
        let its = self.words.iter().find(|(its, ..)| *its == id);
        Ok(its.map_or_else(Says::default, |(_, name, its)| Says {
            name: (*name).to_owned(),
            values: value.then(|| (*its).to_owned()).into_iter().collect(),
            cut: value && self.cut == Some(id),
        }))
    }

    fn at(&mut self, x: f64, y: f64, wait: Wait<'_>) -> Result<Option<Id>, Fault> {
        self.asks(wait)?;
        let mut all = self.all.iter().chain(&self.apart).rev();
        Ok(all.find(|(_, it)| it.frame.has((x, y))).map(|(id, _)| *id))
    }
}

fn button(x: f64, y: f64) -> Element {
    thing(role::BUTTON, [x, y, 60.0, 40.0])
}

#[test]
fn what_can_be_pressed_is_found_and_nothing_else() {
    let with = |change: Change| {
        let mut it = button(200.0, 500.0);
        change(&mut it);
        it
    };
    let is = |element: Element| MadeUp::new(vec![element]).places();
    for kind in [
        role::BUTTON,
        role::CHECK_BOX,
        role::LINK,
        role::RADIO_BUTTON,
        role::POP_UP_BUTTON,
    ] {
        assert_eq!(is(thing(kind, [8.0, 8.0, 40.0, 40.0])), [(8, 8, false)]);
    }
    for kind in [role::TEXT_FIELD, role::TEXT_AREA] {
        assert_eq!(is(thing(kind, [8.0, 8.0, 40.0, 40.0])), [(8, 8, true)]);
    }
    // By its finer kind, or by a trait, though its kind says less.
    let more: [(Change, bool); 6] = [
        (|it| (it.role, it.subrole) = (4, subrole::TAB_BUTTON), false),
        (|it| (it.role, it.subrole) = (4, subrole::SWITCH), false),
        (
            |it| (it.role, it.subrole) = (4, subrole::SEARCH_FIELD),
            true,
        ),
        (
            |it| (it.role, it.subrole) = (4, subrole::SECURE_TEXT_FIELD),
            true,
        ),
        (|it| (it.role, it.traits) = (7, traits::BUTTON), false),
        (|it| (it.role, it.traits) = (6, traits::LINK), false),
    ];
    for (change, field) in more {
        assert_eq!(is(with(change)), [(200, 500, field)]);
    }
    let not: [Change; 10] = [
        |it| it.role = 14,
        |it| it.role = role::SLIDER,
        |it| it.enabled = false,
        |it| it.remote = true,
        |it| it.traits = traits::NOT_ENABLED,
        |it| it.traits = traits::KEYBOARD_KEY,
        |it| it.frame.width = 3.9,
        |it| it.frame.y = 640.0,
        |it| it.frame.x = f64::NAN,
        |it| it.frame.height = f64::INFINITY,
    ];
    for (at, change) in not.into_iter().enumerate() {
        assert_eq!(is(with(change)), [], "{at}");
    }
}

#[test]
fn places_go_from_the_top_to_the_bottom_and_two_at_one_place_are_one() {
    let mut row = thing(role::BUTTON, [0.0, 100.0, 320.0, 44.0]);
    row.children = vec![id(5)];
    let found = MadeUp::new(vec![
        button(200.0, 500.0),
        button(100.0, 300.0),
        button(10.0, 300.0),
        row,
        // In the row, as large as it, and text on top of it.
        thing(role::BUTTON, [0.0, 100.0, 320.0, 44.0]),
    ])
    .places();
    let sorted = [
        (0, 100, false),
        (10, 300, false),
        (100, 300, false),
        (200, 500, false),
    ];
    assert_eq!(found, sorted);
}

#[test]
fn what_is_partly_off_the_screen_is_pressed_in_the_part_that_shows() {
    let mut app = MadeUp::new(vec![thing(role::BUTTON, [280.0, 600.0, 200.0, 200.0])]);
    let found = app.finds().unwrap();
    let [place] = found.places()[..] else {
        panic!("{:?}", found.places());
    };
    let at = place.middle();
    // The middle of 280 to 320, and of 600 to 640.
    assert_eq!((at.x, at.y), (61439, 63487));
}

#[test]
fn a_part_of_another_process_is_found_by_its_points() {
    let mut hosted = thing(5, [0.0, 320.0, 320.0, 320.0]);
    hosted.remote = true;
    let mut app = MadeUp::new(vec![button(10.0, 10.0), hosted]);
    // As small as nothing is missed, between the points.
    let its = Id {
        process: 2,
        object: 7,
    };
    app.apart = vec![(its, thing(role::BUTTON, [145.0, 337.0, 32.0, 32.0]))];
    assert_eq!(app.places(), [(10, 10, false), (145, 337, false)]);
}

#[test]
fn what_is_covered_in_its_middle_is_left_out_and_text_in_a_button_covers_nothing() {
    let mut labelled = button(10.0, 100.0);
    labelled.children = vec![id(4)];
    let mut app = MadeUp::new(vec![
        button(10.0, 10.0),
        labelled,
        // Over the first one.
        thing(14, [20.0, 20.0, 100.0, 60.0]),
        thing(14, [15.0, 105.0, 50.0, 30.0]),
    ]);
    // What is in the button is not also right in the app.
    app.all[0].1.children.pop();
    let found = app.finds().unwrap();
    assert_eq!(corners(&found, app.size), [(10, 100, false)]);
    assert!(found.whole && !found.moved);
}

#[test]
fn an_element_that_comes_back_by_another_number_is_known_by_its_place_and_kind() {
    let mut app = MadeUp::new(vec![button(10.0, 10.0)]);
    // On top of it lies its twin, which has another number; and later something else does.
    let twin = |role| {
        let its = Id {
            process: 1,
            object: 99,
        };
        vec![(its, thing(role, [10.0, 10.0, 60.0, 40.0]))]
    };
    app.apart = twin(role::BUTTON);
    let found = app.finds().unwrap();
    assert_eq!(found.places().len(), 1);
    assert_eq!(still(&mut app, &found, 0, &|| false), Ok(true));
    app.apart = twin(14);
    assert_eq!(still(&mut app, &found, 0, &|| false), Ok(false));
}

#[test]
fn a_ring_of_elements_and_a_deep_or_a_long_one_end() {
    let mut round = button(10.0, 10.0);
    round.children = vec![id(0), id(1)];
    assert_eq!(MadeUp::new(vec![round]).places().len(), 1);

    let mut deep: Vec<_> = (0..200)
        .map(|at: u32| {
            let mut it = thing(5, [0.0, 0.0, 1.0, 1.0]);
            it.children = vec![id(u64::from(at) + 2)];
            it
        })
        .collect();
    // It is too deep for the way down, and the points find it.
    deep.push(button(10.0, 10.0));
    let mut app = MadeUp::new(deep);
    app.all[0].1.children.truncate(1);
    app.takes = Duration::from_micros(100);
    assert_eq!(app.places(), [(10, 10, false)]);
    let found = app.finds().unwrap();
    assert!(found.seen.len() < 100, "{}", found.seen.len());

    let mut app = MadeUp::new(vec![thing(14, [0.0, 0.0, 9.0, 9.0]); 2000]);
    app.takes = Duration::from_micros(100);
    let found = app.finds().unwrap();
    assert!(found.whole && found.seen.len() <= ELEMENTS + 2);
}

#[test]
fn a_search_cut_short_says_so_and_is_coarse_everywhere() {
    let mut app = MadeUp::new(vec![]);
    let its = |object| Id { process: 2, object };
    app.apart = vec![
        (its(1), thing(role::BUTTON, [0.0, 0.0, 64.0, 64.0])),
        (its(2), thing(role::BUTTON, [256.0, 576.0, 64.0, 64.0])),
    ];
    // A quarter of its 200 points in the first second, and no more than a few beyond.
    app.takes = Duration::from_millis(16);
    let found = app.finds().unwrap();
    assert!(!found.whole);
    assert_eq!(
        corners(&found, app.size),
        [(0, 0, false), (256, 576, false)]
    );
    assert!(app.now - app.start <= WHOLE + app.takes * 2);

    // So many that not each gets its second look.
    let all = (0..80).map(|at| button(f64::from(at % 5) * 64.0, f64::from(at / 5) * 40.0));
    let mut app = MadeUp::new(all.collect());
    app.takes = Duration::from_millis(9);
    let found = app.finds().unwrap();
    assert!(!found.whole && !found.moved);
    assert!(found.places().len() > 10 && found.places().len() < 80);
    assert!(app.now - app.start <= WHOLE + app.takes * 2);
}

#[test]
fn a_service_that_goes_silent_gives_nothing_or_what_was_sure_by_then() {
    // The app in front and the app, both twice, the button, and then a point.
    for silent in 1..=6 {
        let mut app = MadeUp::new(vec![button(10.0, 10.0)]);
        app.silent = Some(silent);
        assert_eq!(app.finds().err(), Some(Fault::Silent), "{silent}");
        assert_eq!(app.asked, silent, "nothing is asked after it");
    }
    let two = || MadeUp::new(vec![button(10.0, 10.0), button(10.0, 100.0)]);
    let mut app = two();
    app.finds().unwrap();
    // The last two questions are the second look at the second one.
    let mut again = two();
    again.silent = Some(app.asked);
    let found = again.finds().unwrap();
    assert_eq!(corners(&found, again.size), [(10, 10, false)]);
    assert!(!found.whole);
}

#[test]
fn an_app_that_is_slow_to_say_its_first_word_is_waited_for_and_then_searched_as_ever() {
    let mut app = MadeUp::new(vec![button(10.0, 10.0)]);
    app.first = Duration::from_millis(2400);
    let found = app.finds().unwrap();
    assert!(found.whole);
    assert_eq!(corners(&found, app.size), [(10, 10, false)]);
    // Its first word came late: the whole still ends in time, with what is found.
    let mut app = MadeUp::new(vec![button(10.0, 10.0)]);
    (app.first, app.takes) = (Duration::from_millis(3700), Duration::from_millis(16));
    let found = app.finds().unwrap();
    assert!(!found.whole);
    assert!(app.now - app.start <= FIRST);
    // One that never says any.
    let mut app = MadeUp::new(vec![button(10.0, 10.0)]);
    app.first = Duration::from_secs(9);
    assert_eq!(app.finds().err(), Some(Fault::Silent));
    assert_eq!((app.now - app.start, app.asked), (FIRST, 1));
}

#[test]
fn an_app_that_went_silent_after_its_first_word_is_not_waited_for_longer() {
    let mut app = MadeUp::new(vec![button(10.0, 10.0)]);
    app.silent = Some(5);
    assert_eq!(app.finds().err(), Some(Fault::Silent));
    assert!(app.now - app.start <= WHOLE + app.takes * 2);
}

#[test]
fn nothing_is_asked_once_nobody_wants_it() {
    let mut app = MadeUp::new(vec![button(10.0, 10.0)]);
    let asks = std::cell::Cell::new(0);
    let stopped = || {
        asks.set(asks.get() + 1);
        asks.get() > 3
    };
    assert_eq!(search(&mut app, &stopped).err(), Some(Fault::Stopped));
    assert_eq!(app.asked, 3);
}

/// The first button goes to these places at these times.
fn moves(places: &'static [(u64, f64)]) -> Changes {
    Box::new(move |all, now| {
        for &(from, y) in places {
            if now >= Duration::from_millis(from) {
                all[1].1.frame.y = y;
            }
        }
    })
}

#[test]
fn a_screen_that_moved_once_is_searched_again() {
    let two = || MadeUp::new(vec![button(10.0, 10.0), button(10.0, 300.0)]);
    let mut app = two();
    app.changes = moves(&[(100, 60.0)]);
    let found = app.finds().unwrap();
    assert_eq!(
        corners(&found, app.size),
        [(10, 60, false), (10, 300, false)]
    );
    assert!(found.whole && !found.moved);

    // Less than what counts is no movement.
    let mut app = two();
    app.changes = moves(&[(100, 13.0)]);
    let found = app.finds().unwrap();
    assert!(!found.moved);
    assert!(app.asked < 250, "searched once");

    // And again, just before the second look of the second time.
    let mut app = two();
    app.changes = moves(&[(100, 60.0), (300, 110.0)]);
    let found = app.finds().unwrap();
    assert_eq!(corners(&found, app.size), [(10, 300, false)]);
    assert!(found.moved);
    assert!(app.now - app.start <= WHOLE + app.takes * 2);
}

#[test]
fn a_thing_is_looked_at_again_before_its_tap() {
    let mut app = MadeUp::new(vec![button(10.0, 10.0), button(10.0, 300.0)]);
    let found = app.finds().unwrap();
    let look = |app: &mut MadeUp, at| still(app, &found, at, &|| false);
    assert_eq!(look(&mut app, 0), Ok(true));
    assert_eq!(look(&mut app, 2), Ok(false), "there is none");
    app.all[1].1.frame.x = 15.0;
    assert_eq!(look(&mut app, 0), Ok(false), "moved");
    assert_eq!(look(&mut app, 1), Ok(true));
    app.all.push((id(3), thing(14, [0.0, 280.0, 320.0, 100.0])));
    assert_eq!(look(&mut app, 1), Ok(false), "covered");
    app.all.remove(1);
    assert_eq!(look(&mut app, 0), Ok(false), "gone");
    app.silent = Some(app.asked + 1);
    let from = app.now;
    assert_eq!(look(&mut app, 1), Err(Fault::Silent));
    assert_eq!(app.now - from, Duration::from_millis(500));
}
