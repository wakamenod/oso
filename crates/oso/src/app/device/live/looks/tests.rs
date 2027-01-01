//! Tests of an agent's look on the frames' thread with a made-up helper: what it waits for, what it
//! brings, and each of its ends.
//!
//! Must not depend on: a helper's process, or a loan.

use oso_device::client::Typing;
use oso_device::message::{Kind, Name, Named, Place, Point};

use super::super::tests::{MadeUp, Test, phone};
use super::super::{End, Order};
use super::*;

const LONG: Duration = Duration::from_secs(60);

/// A made-up helper's looks: how the last one does.
#[derive(Default)]
pub(in super::super) struct Looks {
    last: u32,
    /// It asks nothing.
    gone: bool,
    names: Option<Names>,
    /// The thing last asked about, and what comes of it.
    pub(in super::super) still: Option<(u16, oso_device::client::Look)>,
    pub(in super::super) left: Vec<u32>,
    /// The thing last typed into with how many keys, and what comes of it.
    pub(in super::super) typing: Option<(u16, usize, Typing)>,
    /// Each stop of a text, and whether the person did it.
    pub(in super::super) stops: Vec<bool>,
}

impl Looks {
    pub(in super::super) fn says(&mut self, names: Names) {
        self.names = Some(names);
    }

    pub(in super::super) fn find(&mut self) -> Option<u32> {
        self.last += 1;
        self.names.get_or_insert(Names::Looking);
        (!self.gone).then_some(self.last)
    }

    pub(in super::super) fn names(&self, look: u32) -> Option<Names> {
        self.names.clone().filter(|_| look == self.last)
    }

    pub(in super::super) fn look_at(&mut self, look: u32, at: u16) -> bool {
        let there = !self.gone && look == self.last && !self.left.contains(&look);
        if there {
            self.still = Some((at, oso_device::client::Look::Looking));
        }
        there
    }

    pub(in super::super) fn type_into(&mut self, look: u32, at: u16, keys: usize) -> bool {
        let there = !self.gone && look == self.last && !self.left.contains(&look);
        if there {
            self.typing = Some((at, keys, Typing::Types));
        }
        there
    }

    pub(in super::super) fn typing(&self, look: u32) -> Option<Typing> {
        (self.typing.filter(|_| look == self.last)).map(|its| its.2)
    }

    pub(in super::super) fn still(&self, look: u32) -> Option<oso_device::client::Look> {
        (self.still.filter(|_| look == self.last)).map(|(_, still)| still)
    }
}

fn things() -> Arc<Things> {
    let at = |x, y| Point { x, y };
    Arc::new(Things {
        all: vec![Named {
            place: Place::new(at(0, 0), at(9, 9), false).unwrap(),
            kind: Kind::Button,
            name: Name::new("Sign in"),
            on: None,
            chosen: false,
            disabled: false,
        }],
        whole: true,
        moved: false,
    })
}

fn ask(number: u64, what: What) -> Ask {
    Ask {
        id: phone(),
        number,
        what,
        keep: false,
    }
}

/// A look at a device whose picture is in this state, with this frame.
fn look(what: What, state: State, frame: Option<u64>) -> (Looking, MadeUp, Instant) {
    let (picture, now) = (MadeUp::new(state, frame), Instant::now());
    (
        Looking::new(ask(1, what), Box::new(picture.clone()), now),
        picture,
        now,
    )
}

fn says(picture: &MadeUp, names: Names) {
    picture.1.lock().unwrap().looks.names = Some(names);
}

#[test]
fn a_look_waits_for_the_elements_and_then_takes_the_newest_picture() {
    let (mut looking, picture, now) = look(What::Both, State::Live, Some(1));
    assert_eq!(looking.step(now), None, "the helper looks");
    picture.is(State::Live, Some(2));
    says(&picture, Names::Seen(things()));
    let sight = looking.step(now).unwrap().unwrap();
    assert_eq!((sight.size, sight.rgb), ((1, 1), Some(vec![2, 2, 2])));
    assert_eq!(sight.things, Some(Ok(things())));
    drop(looking);
    assert_eq!(picture.1.lock().unwrap().looks.left, [1], "left once");
}

#[test]
fn a_look_asks_only_for_what_it_wants() {
    let (mut looking, picture, now) = look(What::Picture, State::Live, Some(1));
    let sight = looking.step(now).unwrap().unwrap();
    assert_eq!((sight.rgb, sight.things), (Some(vec![1, 1, 1]), None));
    assert_eq!(picture.1.lock().unwrap().looks.last, 0, "no names");

    let (mut looking, picture, now) = look(What::Elements, State::Live, Some(1));
    says(&picture, Names::Seen(things()));
    let sight = looking.step(now).unwrap().unwrap();
    assert_eq!((sight.size, sight.rgb), ((1, 1), None));
    assert_eq!(sight.things, Some(Ok(things())));
}

#[test]
fn without_elements_the_picture_comes_alone_and_says_why() {
    let busy = NoElements::Busy;
    for (names, why) in [
        (Names::Stopped, Unseen::Stopped),
        (Names::None(busy), Unseen::None(busy)),
    ] {
        let (mut looking, picture, now) = look(What::Both, State::Live, Some(1));
        says(&picture, names);
        let sight = looking.step(now).unwrap().unwrap();
        assert_eq!((sight.rgb.is_some(), sight.things), (true, Some(Err(why))));
    }
    // The helper went as it was asked.
    let (mut looking, picture, now) = look(What::Both, State::Live, Some(1));
    picture.1.lock().unwrap().looks.gone = true;
    let sight = looking.step(now).unwrap().unwrap();
    let silent = Unseen::None(NoElements::Silent);
    assert_eq!(sight.things, Some(Err(silent)));
}

#[test]
fn a_look_is_over_after_its_time_with_what_there_is() {
    let just_before = WITHIN.saturating_sub(Duration::from_millis(1));
    for state in [State::Starting, State::Live] {
        // An old frame of a helper that starts again is not the device as it is.
        let frame = (state == State::Starting).then_some(1);
        let (mut looking, _, now) = look(What::Picture, state, frame);
        assert_eq!(looking.step(now + just_before), None);
        assert_eq!(looking.step(now + WITHIN), Some(Err(Blind::Late)));
    }
    let (mut looking, picture, now) = look(What::Both, State::Live, Some(1));
    assert_eq!(looking.step(now + just_before), None);
    let sight = looking.step(now + WITHIN).unwrap().unwrap();
    assert_eq!(sight.things, Some(Err(Unseen::Late)));
    assert_eq!(picture.1.lock().unwrap().looks.left, [1]);
}

#[test]
fn a_look_sees_a_device_that_no_window_shows_and_ends_once() {
    let test = Test::new();
    test.orders.send(Order::Hide(phone())).unwrap();
    test.is(State::Live, Some(1));
    let looks = |number| {
        let ask = ask(number, What::Picture);
        test.orders.send(Order::LookAt(ask)).unwrap();
        test.saw.recv_timeout(LONG).unwrap()
    };
    let (number, sight) = looks(1);
    assert_eq!((number, sight.unwrap().rgb), (1, Some(vec![1, 1, 1])));
    test.is(State::Ended(End::Off), None);
    let off = Blind::Ended(Ended::Helper(End::Off));
    assert_eq!(looks(2), (2, Err(off)));
    // One given up on tells nothing.
    test.is(State::Starting, None);
    let given_up = Order::LookAt(ask(3, What::Picture));
    test.orders.send(given_up).unwrap();
    test.orders.send(Order::LeaveLook(3)).unwrap();
    test.is(State::Live, Some(2));
    assert_eq!(looks(4).0, 4);
}

#[test]
fn a_frame_becomes_rgb_without_what_is_beside_its_rows() {
    let row = |of: u8| [of, 1, 2, 255, of, 3, 4, 255, 9, 9, 9, 9];
    let rows: Vec<u8> = [row(5), row(6)].concat();
    assert_eq!(rgb((2, 2), 12, &rows), [2, 1, 5, 4, 3, 5, 2, 1, 6, 4, 3, 6]);
    assert_eq!(
        format!(
            "{:?}",
            Sight {
                size: (2, 2),
                rgb: Some(rows),
                things: None,
                kept: None
            }
        ),
        "Sight(2x2)"
    );
}

/// A window's picture of an emulator has the window's size, so a look asks for one of its own.
#[test]
fn a_look_says_that_the_picture_is_for_a_look_also_while_a_window_shows_the_device() {
    let picture = MadeUp::new(State::Live, Some(1));
    let (say, asked) = std::sync::mpsc::channel();
    let its = picture.clone();
    let test = Test::with(picture, move || {
        Box::new(move |_, whose| {
            let _ = say.send(whose);
            Ok(Box::new(its.clone()))
        })
    });
    test.show(1);
    assert_eq!(asked.recv_timeout(LONG), Ok(Whose::Window));
    let look = Order::LookAt(ask(1, What::Picture));
    test.orders.send(look).unwrap();
    assert_eq!(asked.recv_timeout(LONG), Ok(Whose::Look));
    assert_eq!(test.saw.recv_timeout(LONG).unwrap().0, 1);
}
