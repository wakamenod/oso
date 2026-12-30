//! A text for a field over a made-up device: its focus, its keyboards with the globe key and that key's menu,
//! and who stops it (ADR 0357, step 8).
//!
//! Must not depend on: a framework of Apple's, or the time of the day.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use oso_device::message::{Finger, Point, TextOver, Typed};

use super::super::names::{Kept, names};
use super::super::typing::{Hand, Stops, types};
use super::{Element, Fault, Id, MadeUp, Says, Service, Wait, id, role, subrole, thing, traits};

/// The numbers of what is on the screen: two fields, the globe key, the sheet's button, the menu's entries
/// and the first key.
const MAIL: u64 = 1;
const PASSWORD: u64 = 2;
const GLOBE: u64 = 10;
const SHEET: u64 = 11;
const ENTRY: u64 = 20;
const KEY: u64 = 30;

const RETURN: u8 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Board {
    Kana,
    Romaji,
    /// A romaji one whose delete key has an English name.
    RomajiOfEnglish,
    English,
    /// English letters, and a delete key with another name.
    Other,
    /// A sheet lies over the keys.
    Sheet,
    None,
}

impl Board {
    fn keys(self) -> &'static [&'static str] {
        match self {
            Self::Kana => &["あ", "か", "さ", "削除"],
            Self::Romaji => &["q", "w", "e", "r", "t", "y", "ー", "削除"],
            Self::RomajiOfEnglish => &["q", "w", "e", "r", "t", "y", "ー", "delete"],
            Self::English => &["q", "w", "e", "r", "t", "y", "delete"],
            Self::Other => &["q", "w", "e", "r", "t", "y", "löschen"],
            Self::Sheet | Self::None => &[],
        }
    }
}

struct Phone {
    app: MadeUp,
    board: Board,
    /// The one a tap on the globe key leads to.
    before: Board,
    /// The one the menu's entry leads to.
    english: Board,
    globe: bool,
    /// What the menu has, once the globe key is held.
    menu: &'static [&'static str],
    held: Option<Instant>,
    opened: bool,
    /// Which field has the focus.
    focus: Option<u64>,
    /// After so many keys the focus goes there.
    moves: Option<(usize, Option<u64>)>,
    /// After so many keys the text is not wanted any more, or the person comes.
    ends: Option<(usize, bool)>,
    /// The person comes once a finger did so much.
    comes: Option<usize>,
    /// The keyboard tells its last key and stands still only from then on.
    comes_up: Duration,
    /// After so many keys a question has no answer.
    silent: Option<usize>,
    person: bool,
    text: bool,
    /// What a key takes.
    slow: Duration,
    typed: Vec<(Board, u8)>,
    fingers: Vec<(Finger, Option<u64>)>,
}

#[derive(Clone)]
struct Shared(Arc<Mutex<Phone>>);

fn board(app: &mut MadeUp, all: &[&'static str], first: u64) {
    for (at, name) in (0_u32..).zip(all) {
        let its = id(first + u64::from(at));
        let mut key = thing(role::BUTTON, [f64::from(at) * 34.0, 400.0, 33.0, 40.0]);
        if first == KEY {
            key.traits = traits::KEYBOARD_KEY;
        } else {
            (key.role, key.frame.y) = (14, 500.0);
        }
        app.all.push((its, key));
        app.words.push((its, name, ""));
    }
}

impl Phone {
    fn new(board: Board, focus: u64) -> Self {
        let mail = thing(role::TEXT_FIELD, [0.0, 40.0, 300.0, 40.0]);
        let mut password = thing(role::TEXT_FIELD, [0.0, 100.0, 300.0, 40.0]);
        password.subrole = subrole::SECURE_TEXT_FIELD;
        let mut app = MadeUp::new(vec![mail, password]);
        app.words = vec![(id(MAIL), "Mail", ""), (id(PASSWORD), "", "")];
        let mut its = Self {
            app,
            board,
            before: board,
            english: Board::English,
            globe: true,
            menu: &["キーボード設定…", "日本語かな", "English (Japan)"],
            held: None,
            opened: false,
            focus: Some(focus),
            moves: None,
            ends: None,
            comes: None,
            comes_up: Duration::ZERO,
            silent: None,
            person: false,
            text: false,
            slow: Duration::ZERO,
            typed: Vec::new(),
            fingers: Vec::new(),
        };
        its.draws();
        its
    }

    /// Puts what shows now on the screen.
    fn draws(&mut self) {
        let app = &mut self.app;
        app.all.truncate(3);
        app.words.truncate(2);
        for (its, element) in &mut app.all[1..] {
            let has = self.focus.is_some_and(|focus| *its == id(focus));
            element.traits = if has { traits::FOCUSED } else { 0 };
        }
        if self.opened {
            board(app, self.menu, ENTRY);
        } else {
            board(app, self.board.keys(), KEY);
        }
        let globe = self.globe && !matches!(self.board, Board::Sheet | Board::None);
        if globe && !self.opened {
            let mut key = thing(role::BUTTON, [8.0, 590.0, 60.0, 40.0]);
            key.traits = traits::KEYBOARD_KEY;
            app.all.push((id(GLOBE), key));
            app.words
                .push((id(GLOBE), "次のキーボード", "English (Japan)"));
        }
        if self.board == Board::Sheet {
            let sheet = thing(role::BUTTON, [20.0, 500.0, 280.0, 40.0]);
            app.all.push((id(SHEET), sheet));
            app.words.push((id(SHEET), "続ける", ""));
        }
        app.all[0].1.children = app.all[1..].iter().map(|(id, _)| *id).collect();
    }

    fn goes_on(&mut self) {
        self.draws_rising();
        let long = Duration::from_millis(500);
        if (self.held).is_some_and(|held| self.app.now - held >= long) && !self.opened {
            self.opened = true;
            self.draws();
        }
    }

    /// A keyboard that comes up: its keys are lower, and its delete key is not told.
    fn draws_rising(&mut self) {
        if self.comes_up.is_zero() || self.opened {
            return;
        }
        let left = self.comes_up.saturating_sub(self.app.now - self.app.start);
        if left.is_zero() {
            self.comes_up = Duration::ZERO;
        }
        self.draws();
        if left.is_zero() {
            return;
        }
        let last = id(KEY + self.board.keys().len() as u64 - 1);
        self.app.all.retain(|its| its.0 != last);
        for (its, key) in &mut self.app.all {
            if *its == id(GLOBE) {
                key.frame.y -= left.as_secs_f64() * 100.0;
            }
        }
        self.app.all[0].1.children.retain(|its| *its != last);
    }

    fn does(&mut self, finger: Finger, at: Point) {
        let part = |at: u16| f64::from(at) / f64::from(u16::MAX);
        let at = (part(at.x) * 320.0, part(at.y) * 640.0);
        let on = self.app.all[1..].iter().rev();
        let on = on
            .clone()
            .find(|(_, it)| it.frame.has(at))
            .map(|its| its.0.object);
        self.fingers.push((finger, on));
        if self.comes.is_some_and(|count| self.fingers.len() >= count) {
            self.person = true;
        }
        match finger {
            Finger::Down => self.held = (on == Some(GLOBE)).then_some(self.app.now),
            Finger::Moves => {}
            Finger::Up => {
                let entry = on.filter(|on| self.opened && (ENTRY..KEY).contains(on));
                let name = entry.and_then(|on| {
                    let words = self.app.words.iter().find(|its| its.0 == id(on));
                    words.map(|its| its.1)
                });
                if name.is_some_and(|name| name.starts_with("English")) {
                    self.board = self.english;
                } else if self.held.is_some() && !self.opened {
                    self.board = self.before;
                }
                (self.held, self.opened) = (None, false);
                self.draws();
            }
        }
    }

    fn presses(&mut self, code: u8) {
        self.typed.push((self.board, code));
        self.app.now += self.slow;
        let count = self.typed.len();
        if let Some((_, to)) = self.moves.filter(|(after, _)| *after == count) {
            self.focus = to;
            self.draws();
        }
        if self.silent == Some(count) {
            self.app.silent = Some(self.app.asked + 1);
        }
        match self.ends.filter(|(after, _)| *after == count) {
            Some((_, true)) => self.person = true,
            Some((_, false)) => self.text = true,
            None => {}
        }
    }
}

impl Shared {
    fn phone(&self) -> MutexGuard<'_, Phone> {
        self.0.lock().unwrap()
    }
}

impl Service for Shared {
    fn size(&self) -> (f64, f64) {
        self.phone().app.size()
    }

    fn now(&self) -> Instant {
        self.phone().app.now
    }

    fn front(&mut self, wait: Wait<'_>) -> Result<Option<Id>, Fault> {
        if (wait.stopped)() {
            return Err(Fault::Stopped);
        }
        self.phone().app.front(unstopped(wait))
    }

    fn element(&mut self, id: Id, wait: Wait<'_>) -> Result<Option<Element>, Fault> {
        if (wait.stopped)() {
            return Err(Fault::Stopped);
        }
        self.phone().app.element(id, unstopped(wait))
    }

    fn says(&mut self, id: Id, value: bool, wait: Wait<'_>) -> Result<Says, Fault> {
        if (wait.stopped)() {
            return Err(Fault::Stopped);
        }
        self.phone().app.says(id, value, unstopped(wait))
    }

    fn at(&mut self, x: f64, y: f64, wait: Wait<'_>) -> Result<Option<Id>, Fault> {
        if (wait.stopped)() {
            return Err(Fault::Stopped);
        }
        self.phone().app.at(x, y, unstopped(wait))
    }

    fn rests(&mut self, time: Duration, _: &dyn Fn() -> bool) {
        let mut phone = self.phone();
        phone.app.now += time;
        phone.goes_on();
    }
}

/// Whether it is stopped was asked with the phone free, as who stops it asks the phone.
fn unstopped(wait: Wait<'_>) -> Wait<'_> {
    Wait {
        until: wait.until,
        stopped: &|| false,
    }
}

impl Hand for Shared {
    fn finger(&mut self, finger: Finger, at: Point, stopped: &dyn Fn() -> bool) -> bool {
        let stops = stopped();
        if !stops || finger == Finger::Up {
            self.phone().does(finger, at);
        }
        !stops || finger == Finger::Up
    }

    fn key(&mut self, key: Typed, stopped: &dyn Fn() -> bool) -> bool {
        let goes = !stopped();
        if goes {
            self.phone().presses(key.code());
        }
        goes
    }
}

/// `count` keys, the last of them Return with `enter`.
fn keys(count: u8, enter: bool) -> Vec<Typed> {
    let key = |code| Typed::new(code, 0).unwrap();
    let last = enter.then(|| key(RETURN));
    (0..count).map(|at| key(4 + at % 26)).chain(last).collect()
}

/// Has `keys` typed into the thing `at` of a look at `phone`, whose focus is there as after a tap.
fn typing(phone: Phone, at: u16, keys: &[Typed]) -> (TextOver, Shared) {
    let mut phone = Shared(Arc::new(Mutex::new(phone)));
    let kept: Kept = names(&mut phone, &|| false).unwrap().kept;
    let (mut hand, person, text) = (phone.clone(), phone.clone(), phone.clone());
    let stops = Stops {
        person: &|| person.phone().person,
        text: &|| text.phone().text,
    };
    let how = types(&mut phone, &mut hand, (&kept, at), keys, stops);
    (how, phone)
}

/// On which keyboards the keys were pressed, one after another, and how many.
fn typed(phone: &Shared) -> (Vec<Board>, usize) {
    let phone = phone.phone();
    let mut boards: Vec<_> = phone.typed.iter().map(|its| its.0).collect();
    let count = boards.len();
    boards.dedup();
    (boards, count)
}

fn fingers(phone: &Shared) -> Vec<(Finger, Option<u64>)> {
    phone.phone().fingers.clone()
}

const HELD: [(Finger, Option<u64>); 3] = [
    (Finger::Down, Some(GLOBE)),
    (Finger::Moves, Some(ENTRY + 2)),
    (Finger::Up, Some(ENTRY + 2)),
];
const TAPPED: [(Finger, Option<u64>); 2] = [(Finger::Down, Some(GLOBE)), (Finger::Up, Some(GLOBE))];

#[test]
fn a_text_goes_to_the_field_on_an_english_keyboard_with_no_other_touch() {
    for (field, at) in [(MAIL, 0), (PASSWORD, 1)] {
        let keys = keys(200, true);
        let (how, phone) = typing(Phone::new(Board::English, field), at, &keys);
        assert_eq!(how, TextOver::All);
        assert_eq!(typed(&phone), (vec![Board::English], 201));
        assert_eq!(fingers(&phone), []);
        let codes: Vec<_> = phone.phone().typed.iter().map(|its| its.1).collect();
        assert!(keys.iter().map(|key| key.code()).eq(codes));
    }
}

#[test]
fn with_another_keyboard_the_english_one_is_chosen_first_and_the_one_before_comes_back() {
    for board in [
        Board::Kana,
        Board::Romaji,
        Board::RomajiOfEnglish,
        Board::Other,
    ] {
        let (how, phone) = typing(Phone::new(board, MAIL), 0, &keys(12, false));
        assert_eq!(how, TextOver::All, "{board:?}");
        assert_eq!(typed(&phone), (vec![Board::English], 12), "{board:?}");
        assert_eq!(fingers(&phone), [&HELD[..], &TAPPED].concat());
        assert_eq!(phone.phone().board, board);
    }
}

#[test]
fn nothing_is_typed_unless_the_keys_say_that_they_are_the_english_ones() {
    // A keyboard that is not the English one, or tells nothing, after the switch.
    for (english, back) in [
        (Board::Romaji, true),
        (Board::RomajiOfEnglish, true),
        (Board::Other, true),
        (Board::Sheet, false),
        (Board::None, false),
    ] {
        let mut phone = Phone::new(Board::Kana, MAIL);
        phone.english = english;
        let (how, phone) = typing(phone, 0, &keys(3, true));
        assert_eq!(how, TextOver::NoEnglish, "{english:?}");
        assert_eq!(typed(&phone).1, 0, "{english:?}");
        let rest = if back { &TAPPED[..] } else { &[] };
        // Apple's sheet is not pressed.
        assert_eq!(fingers(&phone), [&HELD[..], rest].concat());
    }
    // One with no globe key, and none at all: nothing is touched.
    for board in [Board::Romaji, Board::Sheet, Board::None] {
        let mut phone = Phone::new(board, MAIL);
        phone.globe = false;
        phone.draws();
        let (how, phone) = typing(phone, 0, &keys(3, true));
        assert_eq!((how, typed(&phone).1), (TextOver::NoEnglish, 0));
        assert_eq!(fingers(&phone), []);
    }
    // A menu with no English one: the finger comes up where it was.
    let mut phone = Phone::new(Board::Kana, MAIL);
    phone.menu = &["キーボード設定…", "日本語かな"];
    let (how, phone) = typing(phone, 0, &keys(3, true));
    assert_eq!((how, typed(&phone).1), (TextOver::NoEnglish, 0));
    let ups = fingers(&phone)
        .iter()
        .filter(|its| its.0 == Finger::Up)
        .count();
    assert_eq!((fingers(&phone).len(), ups), (2, 1));
}

#[test]
fn without_the_focus_of_that_very_field_nothing_is_touched() {
    for focus in [None, Some(PASSWORD)] {
        let mut phone = Phone::new(Board::Kana, MAIL);
        phone.focus = focus;
        phone.draws();
        let (how, phone) = typing(phone, 0, &keys(3, true));
        assert_eq!((how, typed(&phone).1), (TextOver::NoFocus, 0));
        assert_eq!(fingers(&phone), []);
    }
    // Nor for what takes no text.
    let (how, phone) = typing(Phone::new(Board::English, MAIL), 2, &keys(3, true));
    assert_eq!((how, typed(&phone).1), (TextOver::NoFocus, 0));
}

#[test]
fn a_focus_that_goes_elsewhere_ends_the_text_and_leaves_the_keyboard() {
    for to in [None, Some(MAIL), Some(PASSWORD)] {
        // At once in a password field, and at the next tenth key in another, or before Return.
        for (field, at, after, count, all) in [
            (PASSWORD, 1, 3, 30, 3),
            (MAIL, 0, 3, 30, 10),
            (MAIL, 0, 13, 15, 15),
        ] {
            if to == Some(field) {
                continue;
            }
            let mut phone = Phone::new(Board::Kana, field);
            phone.moves = Some((after, to));
            let (how, phone) = typing(phone, at, &keys(count, true));
            assert_eq!((how, typed(&phone).1), (TextOver::Partly, all));
            assert_eq!(fingers(&phone), HELD, "no way back");
        }
    }
}

#[test]
fn a_text_that_stops_halfway_puts_the_keyboard_back_unless_the_person_came() {
    for (person, back) in [(false, true), (true, false)] {
        let mut phone = Phone::new(Board::Kana, MAIL);
        phone.ends = Some((5, person));
        let (how, phone) = typing(phone, 0, &keys(30, true));
        assert_eq!((how, typed(&phone).1), (TextOver::Partly, 5));
        let rest = if back { &TAPPED[..] } else { &[] };
        assert_eq!(fingers(&phone), [&HELD[..], rest].concat());
        let board = if back { Board::Kana } else { Board::English };
        assert_eq!(phone.phone().board, board);
    }
}

#[test]
fn a_person_who_comes_during_the_switch_ends_it_with_the_finger_up() {
    for count in [1, 2, 3] {
        let mut phone = Phone::new(Board::Kana, MAIL);
        phone.comes = Some(count);
        let (how, phone) = typing(phone, 0, &keys(3, false));
        assert_eq!((how, typed(&phone).1), (TextOver::Partly, 0), "{count}");
        let fingers = fingers(&phone);
        assert_eq!(fingers.last().unwrap().0, Finger::Up);
        let count = |finger| fingers.iter().filter(|its| its.0 == finger).count();
        assert_eq!((count(Finger::Down), count(Finger::Up)), (1, 1));
    }
}

#[test]
fn a_text_ends_after_its_time_or_with_no_answer() {
    let mut phone = Phone::new(Board::English, MAIL);
    phone.slow = Duration::from_secs(5);
    let (how, phone) = typing(phone, 0, &keys(30, false));
    assert_eq!((how, typed(&phone).1), (TextOver::Partly, 9));

    let mut phone = Phone::new(Board::English, MAIL);
    phone.silent = Some(3);
    let (how, phone) = typing(phone, 0, &keys(30, false));
    assert_eq!((how, typed(&phone).1), (TextOver::Partly, 10));
}

#[test]
fn a_keyboard_that_still_comes_up_is_not_touched() {
    for (board, touches) in [(Board::English, 0), (Board::Kana, 5)] {
        let mut phone = Phone::new(board, MAIL);
        phone.comes_up = Duration::from_millis(900);
        phone.draws_rising();
        let start = phone.app.start;
        let (how, phone) = typing(phone, 0, &keys(3, false));
        assert_eq!((how, typed(&phone).1), (TextOver::All, 3), "{board:?}");
        assert_eq!(fingers(&phone).len(), touches, "{board:?}");
        assert!(phone.phone().app.now - start >= Duration::from_millis(900));
    }
}
