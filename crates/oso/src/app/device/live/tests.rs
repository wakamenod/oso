//! Tests of the frames' thread with made-up pictures: what it writes, what it tells and when it
//! waits, and the words of each end.
//!
//! Must not depend on: a helper's process, a GPU or an Xcode.

use std::sync::{Arc, Mutex};

use oso_device::message::Words;

use super::*;

const PHONE: &str = "0A1B2C3D-0000-4000-8000-00000000000A";
const LONG: Duration = Duration::from_secs(60);

fn phone() -> Udid {
    Udid::parse(PHONE).unwrap()
}

/// A made-up picture: its state, and its newest frame's version.
#[derive(Clone)]
struct MadeUp(Arc<Mutex<(State, Option<u64>)>>);

impl Pictures for MadeUp {
    fn state(&self) -> State {
        self.0.lock().unwrap().0.clone()
    }

    fn newest(&self, look: &mut See<'_>) {
        if let Some(version) = self.0.lock().unwrap().1 {
            look(version, (1, 1), 4, &[u8::try_from(version).unwrap(); 4]);
        }
    }
}

/// A thread with a device that shows, whose images are the first byte of each frame.
struct Test {
    orders: Sender<Order<u8>>,
    picture: MadeUp,
    /// How many buffers are free.
    free: Arc<Mutex<usize>>,
    told: Receiver<(u64, Came<u8>)>,
}

impl Test {
    fn new() -> Self {
        let picture = MadeUp(Arc::new(Mutex::new((State::Starting, None))));
        let its = picture.clone();
        let test = Self::with(picture, move || {
            let its = its.clone();
            Box::new(move |_| Ok(Box::new(its.clone())))
        });
        test.show(1);
        test
    }

    fn with(picture: MadeUp, start: impl FnOnce() -> Start + Send + 'static) -> Self {
        let (orders, queue) = channel();
        let (say, told) = channel();
        std::thread::spawn(move || {
            let tell = Box::new(move |udid, run, came| {
                assert_eq!(udid, phone());
                let _ = say.send((run, came));
            });
            Serving::new(start(), tell).run(&queue);
        });
        Self {
            orders,
            picture,
            free: Arc::new(Mutex::new(3)),
            told,
        }
    }

    fn show(&self, run: u64) {
        let free = Arc::clone(&self.free);
        let write = Box::new(move |_, _, rows: &[u8]| {
            let mut free = free.lock().unwrap();
            *free = free.checked_sub(1).ok_or(NotWritten::NoneFree)?;
            Ok(rows[0])
        });
        let udid = phone();
        self.orders.send(Order::Show { udid, run, write }).unwrap();
    }

    fn is(&self, state: State, newest: Option<u64>) {
        *self.picture.0.lock().unwrap() = (state, newest);
        self.orders.send(Order::Look).unwrap();
    }

    fn frame(&self) -> (u64, u8) {
        match self.told.recv_timeout(LONG).unwrap() {
            (run, Came::Frame(byte)) => (run, byte),
            other => panic!("{other:?}"),
        }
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
fn a_frame_the_gpu_does_not_take_ends_it() {
    let picture = MadeUp(Arc::new(Mutex::new((State::Live, Some(1)))));
    let its = picture.clone();
    let test = Test::with(picture, move || {
        Box::new(move |_| Ok(Box::new(its.clone())))
    });
    for refused in [NotWritten::Refused, NotWritten::Gone] {
        let write = Box::new(move |_, _, _: &[u8]| Err(refused));
        let (udid, run) = (phone(), 1);
        test.orders.send(Order::Show { udid, run, write }).unwrap();
        let ended = Came::Ended(Ended::NoBuffer);
        assert_eq!(test.told.recv_timeout(LONG), Ok((1, ended)));
    }
}

#[test]
fn a_build_with_no_helper_says_so_to_nobody() {
    // The real way of starting one: no helper is beside a test's program.
    assert!(helper().is_none());
    let picture = MadeUp(Arc::new(Mutex::new((State::Starting, None))));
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
