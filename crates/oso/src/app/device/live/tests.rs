//! Tests of the frames' thread with made-up pictures: what it writes, what it tells and when it
//! waits, and the words of each end.
//!
//! Must not depend on: a helper's process, a GPU or an Xcode.

use std::sync::{Arc, Mutex};

use oso_device::client::{Elements, Handed, Names, Typing};
use oso_device::message::{Point, Words};

use super::super::which::Udid;
use super::pictures::{See, helper};
use super::*;

const PHONE: &str = "0A1B2C3D-0000-4000-8000-00000000000A";
const LONG: Duration = Duration::from_secs(60);

pub(super) fn phone() -> DeviceId {
    DeviceId::Simulator(Udid::parse(PHONE).unwrap())
}

/// A made-up picture: its state, and its newest frame's version.
#[derive(Clone)]
pub(super) struct MadeUp(
    Arc<Mutex<(State, Option<u64>)>>,
    pub(super) Arc<Mutex<Hands>>,
);

/// Among what it got, the question whether that went on.
pub(super) const ASKED: (Option<Finger>, u16) = (None, u16::MAX);

/// Whether it takes touches, and what it got: a finger and how far from the left, or a button.
#[derive(Default)]
pub(super) struct Hands {
    takes: Option<bool>,
    got: Vec<(Option<Finger>, u16)>,
    /// The sizes it was to show in.
    fits: Vec<(u32, u32)>,
    /// The keys it was given and that the helper is not done with, and how often it was told to
    /// forget.
    keys: Vec<Typed>,
    waits: u64,
    forgets: usize,
    /// How its searches do.
    pub(super) searches: super::elements::tests::Searches,
    /// How an agent's looks do.
    pub(super) looks: super::looks::tests::Looks,
    /// What came of the question whether its touches went on; `None` if it cannot be asked.
    pub(super) handed: Option<Handed>,
    /// Its helper reads nothing until this ends.
    held: Option<Receiver<()>>,
}

impl MadeUp {
    pub(super) fn new(state: State, newest: Option<u64>) -> Self {
        Self(Arc::new(Mutex::new((state, newest))), Arc::default())
    }

    /// What it got so far.
    pub(super) fn got(&self) -> Vec<(Option<Finger>, u16)> {
        self.1.lock().unwrap().got.clone()
    }

    pub(super) fn is(&self, state: State, newest: Option<u64>) {
        *self.0.lock().unwrap() = (state, newest);
    }
}

impl Pictures for MadeUp {
    fn state(&self) -> State {
        self.0.lock().unwrap().0.clone()
    }

    fn newest(&self, look: &mut See<'_>) {
        if let Some(version) = self.0.lock().unwrap().1 {
            look(version, (1, 1), 4, &[u8::try_from(version).unwrap(); 4]);
        }
    }

    fn hands(&self) -> Option<bool> {
        self.1.lock().unwrap().takes
    }

    fn fit(&self, size: (u32, u32)) {
        self.1.lock().unwrap().fits.push(size);
    }

    fn touch(&self, finger: Finger, at: Point) {
        let held = self.1.lock().unwrap().held.take();
        if let Some(held) = held {
            let _ = held.recv();
        }
        self.1.lock().unwrap().got.push((Some(finger), at.x));
    }

    fn press(&self, button: Button) {
        self.1.lock().unwrap().got.push((None, button as u16));
    }

    fn key(&self, key: Typed) {
        let mut hands = self.1.lock().unwrap();
        hands.keys.push(key);
        hands.waits += 1;
    }

    fn keys_wait(&self) -> u64 {
        self.1.lock().unwrap().waits
    }

    fn forget_keys(&self) {
        let mut hands = self.1.lock().unwrap();
        hands.waits = 0;
        hands.forgets += 1;
    }

    fn find_elements(&self) -> Option<u32> {
        self.1.lock().unwrap().searches.find()
    }

    fn elements(&self, search: u32) -> Option<Elements> {
        self.1.lock().unwrap().searches.elements(search)
    }

    fn look_at(&self, search: u32, at: u16) -> bool {
        self.1.lock().unwrap().searches.look_at(search, at)
    }

    fn look(&self, search: u32) -> Option<elements::Look> {
        self.1.lock().unwrap().searches.look(search)
    }

    fn leave_elements(&self, search: u32) {
        self.1.lock().unwrap().searches.left.push(search);
    }

    fn find_names(&self) -> Option<u32> {
        self.1.lock().unwrap().looks.find()
    }

    fn names(&self, look: u32) -> Option<Names> {
        self.1.lock().unwrap().looks.names(look)
    }

    fn look_at_name(&self, look: u32, at: u16) -> bool {
        self.1.lock().unwrap().looks.look_at(look, at)
    }

    fn name_look(&self, look: u32) -> Option<elements::Look> {
        self.1.lock().unwrap().looks.still(look)
    }

    fn leave_names(&self, look: u32) {
        self.1.lock().unwrap().looks.left.push(look);
    }

    fn type_into(&self, look: u32, at: u16, keys: &[Typed]) -> bool {
        (self.1.lock().unwrap().looks).type_into(look, at, keys.len())
    }

    fn typing(&self, look: u32) -> Option<Typing> {
        self.1.lock().unwrap().looks.typing(look)
    }

    fn stop_typing(&self, _: u32, person: bool) {
        self.1.lock().unwrap().looks.stops.push(person);
    }

    fn ask_handed(&self) -> Option<u32> {
        let mut hands = self.1.lock().unwrap();
        hands.got.push(ASKED);
        hands.handed.map(|_| 5)
    }

    fn handed(&self, number: u32) -> Handed {
        assert_eq!(number, 5);
        self.1.lock().unwrap().handed.unwrap()
    }
}

/// A thread with a device that shows, whose images are the first byte of each frame.
pub(super) struct Test {
    pub(super) orders: Sender<Order<u8>>,
    pub(super) picture: MadeUp,
    /// How many buffers are free.
    free: Arc<Mutex<usize>>,
    pub(super) told: Receiver<(u64, Came<u8>)>,
    /// What looks saw, by their numbers.
    pub(super) saw: Receiver<(u64, Result<Sight, Blind>)>,
    forgets: Forgets,
}

impl Test {
    pub(super) fn new() -> Self {
        let picture = MadeUp::new(State::Starting, None);
        let its = picture.clone();
        let test = Self::with(picture, move || {
            let its = its.clone();
            Box::new(move |_, _| Ok(Box::new(its.clone())))
        });
        test.show(1);
        test
    }

    pub(super) fn with(picture: MadeUp, start: impl FnOnce() -> Start + Send + 'static) -> Self {
        let (orders, queue) = channel();
        let (say, told) = channel();
        let (sees, saw) = channel();
        let forgets = Forgets::default();
        let its = Arc::clone(&forgets);
        std::thread::spawn(move || {
            let tell = Box::new(move |id, run, came| {
                assert_eq!(id, phone());
                let _ = say.send((run, came));
            });
            let seen = Box::new(move |id, number, sight| {
                assert_eq!(id, phone());
                let _ = sees.send((number, sight));
            });
            Serving::new(start(), (tell, seen), its).run(&queue);
        });
        Self {
            orders,
            picture,
            free: Arc::new(Mutex::new(3)),
            told,
            saw,
            forgets,
        }
    }

    pub(super) fn show(&self, run: u64) {
        let free = Arc::clone(&self.free);
        let write = Box::new(move |_, _, rows: &[u8]| {
            let mut free = free.lock().unwrap();
            *free = free.checked_sub(1).ok_or(NotWritten::NoneFree)?;
            Ok(rows[0])
        });
        let id = phone();
        self.orders.send(Order::Show { id, run, write }).unwrap();
    }

    pub(super) fn is(&self, state: State, newest: Option<u64>) {
        self.picture.is(state, newest);
        self.orders.send(Order::Look).unwrap();
    }

    fn frame(&self) -> (u64, u8) {
        match self.told.recv_timeout(LONG).unwrap() {
            (run, Came::Frame(byte)) => (run, byte),
            other => panic!("{other:?}"),
        }
    }

    pub(super) fn touch(&self, run: u64, finger: Finger, x: u16) {
        let (id, at) = (phone(), Point { x, y: 0 });
        let sent = Sent {
            id,
            run,
            finger,
            at,
        };
        self.orders.send(Order::Touch(sent)).unwrap();
    }

    /// Sends the key of `code` with this number, as after `of` take-backs.
    fn key(&self, run: u64, code: u8, (number, of): (u64, u64)) {
        let (id, key) = (phone(), Typed::new(code, 0).unwrap());
        let order = Order::Key {
            id,
            run,
            key,
            number,
            of,
        };
        self.orders.send(order).unwrap();
    }

    /// The helper is done with all but `waits` keys.
    fn done_but(&self, waits: u64) {
        self.picture.1.lock().unwrap().waits = waits;
        self.orders.send(Order::Look).unwrap();
    }

    fn keys_told(&self) -> u64 {
        match self.told.recv_timeout(LONG).unwrap() {
            (_, Came::Keys(upto)) => upto,
            other => panic!("{other:?}"),
        }
    }

    /// Waits until the thread has done all that was asked so far.
    fn settled(&self, keys: usize) {
        while self.picture.1.lock().unwrap().keys.len() < keys {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// What the device got, once the thread has done all that was asked.
    pub(super) fn got(self) -> Vec<(Option<Finger>, u16)> {
        let hands = Arc::clone(&self.picture.1);
        assert!(self.is_quiet());
        std::mem::take(&mut hands.lock().unwrap().got)
    }

    /// Whether nothing is told, once the thread has done all that was asked.
    fn is_quiet(&self) -> bool {
        self.orders.send(Order::Leave).unwrap();
        // It ends with the thread, whose end closes it.
        self.told.recv_timeout(LONG) == Err(RecvTimeoutError::Disconnected)
    }
}

impl PartialEq for Came<u8> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Came::Frame(a), Came::Frame(b)) => a == b,
            (Came::Hands(a), Came::Hands(b)) => a == b,
            (Came::Keys(a), Came::Keys(b)) => a == b,
            (Came::Stopped, Came::Stopped) => true,
            (Came::Ended(a), Came::Ended(b)) => a == b,
            _ => false,
        }
    }
}

#[test]
fn a_frame_is_written_once_and_the_newest_waits_for_a_buffer() {
    let test = Test::new();
    test.is(State::Live, Some(1));
    assert_eq!(test.frame(), (1, 1));
    *test.free.lock().unwrap() = 0;
    // The same again is not written, and of those that find no buffer the last is.
    test.is(State::Live, Some(1));
    test.is(State::Live, Some(2));
    test.is(State::Live, Some(3));
    // Nobody says that one is free: the thread looks by itself.
    std::thread::sleep(LOOK * 2);
    *test.free.lock().unwrap() = 3;
    assert_eq!(test.frame(), (1, 3));
    assert_eq!(*test.free.lock().unwrap(), 2, "one was written");
    assert!(test.is_quiet());
}

#[test]
fn a_helper_that_starts_again_is_told_once_and_its_old_frame_is_not_shown_again() {
    let test = Test::new();
    test.is(State::Live, Some(1));
    assert_eq!(test.frame(), (1, 1));
    test.is(State::Starting, Some(1));
    assert_eq!(test.told.recv_timeout(LONG), Ok((1, Came::Stopped)));
    test.is(State::Starting, Some(1));
    test.is(State::Live, Some(2));
    assert_eq!(test.frame(), (1, 2));
    assert!(test.is_quiet());
}

#[test]
fn an_end_is_told_once_and_a_hidden_device_tells_nothing() {
    let test = Test::new();
    test.is(State::Ended(End::Off), None);
    let off = Came::Ended(Ended::Helper(End::Off));
    assert_eq!(test.told.recv_timeout(LONG), Ok((1, off)));
    test.is(State::Live, Some(1));
    // Shown again it has a run of its own.
    test.show(2);
    assert_eq!(test.frame(), (2, 1));
    test.orders.send(Order::Hide(phone())).unwrap();
    test.is(State::Live, Some(2));
    assert!(test.is_quiet());
}

#[test]
fn whether_a_device_takes_touches_is_told_when_it_changes() {
    let test = Test::new();
    for takes in [Some(true), Some(false), None] {
        test.picture.1.lock().unwrap().takes = takes;
        test.orders.send(Order::Look).unwrap();
        test.orders.send(Order::Look).unwrap();
        assert_eq!(test.told.recv_timeout(LONG), Ok((1, Came::Hands(takes))));
    }
    assert!(test.is_quiet());
}

#[test]
fn of_a_flood_of_moves_only_the_last_waits_and_no_end_is_lost() {
    let test = Test::new();
    let (go, held) = channel();
    test.picture.1.lock().unwrap().held = Some(held);
    // The device's helper reads nothing for a while, and the pointer goes on.
    test.touch(1, Finger::Down, 1);
    for x in 2..=5000 {
        test.touch(1, Finger::Moves, x);
        if x % 100 == 0 {
            test.orders.send(Order::Look).unwrap();
        }
    }
    test.touch(1, Finger::Up, 5001);
    test.touch(1, Finger::Down, 6000);
    for x in 6001..=7000 {
        test.touch(1, Finger::Moves, x);
    }
    let press = Order::Press(phone(), 1, Button::Lock);
    test.orders.send(press).unwrap();
    test.touch(1, Finger::Moves, 7001);
    go.send(()).unwrap();
    let got = test.got();
    // The first moves may have gone before the thread was held, one by one at most.
    let of = |finger| got.iter().filter(|(of, _)| *of == finger).count();
    assert_eq!((of(Some(Finger::Down)), of(Some(Finger::Up))), (2, 1));
    assert!(of(Some(Finger::Moves)) <= 6, "{} moves", got.len());
    let at = |what: (Option<Finger>, u16)| got.iter().position(|got| *got == what);
    let order = [
        at((Some(Finger::Down), 1)),
        at((Some(Finger::Moves), 5000)),
        at((Some(Finger::Up), 5001)),
        at((Some(Finger::Down), 6000)),
        at((Some(Finger::Moves), 7000)),
        at((None, Button::Lock as u16)),
        at((Some(Finger::Moves), 7001)),
    ];
    assert!(order.is_sorted() && order[0].is_some(), "{got:?}");
}

#[test]
fn a_touch_of_a_run_that_is_over_or_of_another_goes_nowhere() {
    let test = Test::new();
    test.touch(1, Finger::Down, 1);
    test.show(2);
    test.touch(1, Finger::Up, 2);
    test.touch(9, Finger::Down, 3);
    test.orders
        .send(Order::Press(phone(), 1, Button::Home))
        .unwrap();
    test.touch(2, Finger::Down, 4);
    for run in [1, 2] {
        let size = (300 + u32::try_from(run).unwrap(), 600);
        (test.orders.send(Order::Fit(phone(), run, size))).unwrap();
    }
    test.orders.send(Order::Hide(phone())).unwrap();
    test.touch(2, Finger::Up, 5);
    let down = Some(Finger::Down);
    let picture = test.picture.clone();
    assert_eq!(test.got(), [(down, 1), (down, 4)]);
    assert_eq!(picture.1.lock().unwrap().fits, [(302, 600)], "a size too");
}

#[test]
fn a_frame_the_gpu_does_not_take_ends_it() {
    let picture = MadeUp::new(State::Live, Some(1));
    let its = picture.clone();
    let test = Test::with(picture, move || {
        Box::new(move |_, _| Ok(Box::new(its.clone())))
    });
    for refused in [NotWritten::Refused, NotWritten::Gone] {
        let write = Box::new(move |_, _, _: &[u8]| Err(refused));
        let (id, run) = (phone(), 1);
        test.orders.send(Order::Show { id, run, write }).unwrap();
        let ended = Came::Ended(Ended::NoBuffer);
        assert_eq!(test.told.recv_timeout(LONG), Ok((1, ended)));
    }
}

#[test]
fn a_build_with_no_helper_says_so_to_nobody() {
    // The real way of starting one: no helper is beside a test's program.
    assert!(helper().is_none());
    let picture = MadeUp::new(State::Starting, None);
    let (news, _queue) = channel::<Order<u8>>();
    let test = Test::with(picture, move || helpers(news));
    for run in [1, 2] {
        test.show(run);
        let ended = Came::Ended(Ended::NoHelper);
        assert_eq!(test.told.recv_timeout(LONG), Ok((run, ended)));
    }
    assert_eq!(why(&Ended::NoHelper), None);
}

#[test]
fn each_end_has_its_words() {
    let words = |text| Words::new(text);
    let broken = |why| Ended::Helper(End::Broken(why));
    for (ended, says) in [
        (Ended::Helper(End::Off), None),
        (Ended::Helper(End::Gone), None),
        (
            Ended::Helper(End::Missing(words("SimScreen"))),
            Some("this Xcode has no SimScreen"),
        ),
        (
            Ended::Helper(End::Mismatch),
            Some("oso was updated, and needs a restart for it"),
        ),
        (
            Ended::Helper(End::NotStarted("denied".into())),
            Some("its helper did not start: denied"),
        ),
        (broken(Why::Said(words("no service"))), Some("no service")),
        (broken(Why::NoFrame), Some("no frame came in 5 s")),
        (broken(Why::Died), Some("its helper ended by itself")),
        (
            broken(Why::Wrong),
            Some("its helper said what oso does not understand"),
        ),
        (
            broken(Why::NoMemory),
            Some("there is no memory for its frames"),
        ),
    ] {
        let says = says.map(|says| format!("No live picture: {says}"));
        assert_eq!(why(&ended), says, "{ended:?}");
    }
}

#[test]
fn how_far_the_helper_is_with_the_keys_is_told_by_their_numbers() {
    let test = Test::new();
    for number in 1..=3 {
        test.key(1, 4, (number, 0));
    }
    test.settled(3);
    test.done_but(1);
    // The looks before may have told less.
    while test.keys_told() < 2 {}
    // It says it is done with more than there were: no more than the last is told.
    test.done_but(0);
    assert_eq!(test.keys_told(), 3);
    test.done_but(0);
    assert!(test.is_quiet());
}

/// The device lost the keys and has them again before the thread got to those typed first.
#[test]
fn keys_from_before_a_take_back_are_dropped_and_those_after_it_go() {
    let test = Test::new();
    let (go, held) = channel();
    test.picture.1.lock().unwrap().held = Some(held);
    // The helper reads nothing for a while.
    test.touch(1, Finger::Down, 1);
    test.key(1, 4, (1, 0));
    test.key(1, 5, (2, 0));
    test.forgets.fetch_add(1, Ordering::Release);
    test.orders.send(Order::Forget(phone(), 1)).unwrap();
    test.key(1, 6, (3, 1));
    go.send(()).unwrap();
    let hands = Arc::clone(&test.picture.1);
    test.settled(1);
    test.done_but(0);
    while test.keys_told() < 3 {}
    let hands = hands.lock().unwrap();
    assert_eq!((hands.keys[..].len(), hands.forgets), (1, 1));
    assert!(hands.keys[0] == Typed::new(6, 0).unwrap());
}

#[test]
fn a_key_of_a_run_that_is_over_goes_nowhere() {
    let test = Test::new();
    test.show(2);
    test.key(1, 4, (1, 0));
    test.orders.send(Order::Forget(phone(), 1)).unwrap();
    test.key(2, 5, (2, 0));
    test.settled(1);
    let hands = Arc::clone(&test.picture.1);
    test.orders.send(Order::Leave).unwrap();
    while test.told.recv_timeout(LONG) != Err(RecvTimeoutError::Disconnected) {}
    let hands = hands.lock().unwrap();
    assert_eq!((hands.keys.len(), hands.forgets), (1, 0));
    assert!(hands.keys[0] == Typed::new(5, 0).unwrap());
}
