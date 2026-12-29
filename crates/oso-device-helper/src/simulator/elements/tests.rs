//! Questions and answers as they go over XPC, with a made-up service in the test's own process that
//! archives with the system's own classes. No simulator is there.
//!
//! Must not depend on: CoreSimulator.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, msg_send};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSKeyedArchiver, NSKeyedUnarchiver, NSNumber, NSPoint, NSRect,
    NSSize, NSString, NSValue,
};

use super::super::xpc::{Answer, Message, Object, peer::Peer};
use super::{
    ALL, AT, ATTRIBUTES, CLASS, Classes, FRONT, LARGEST, Lies, NAME, PAYLOAD, Reach, VALUES, new,
};
use crate::search::{Fault, Frame, Id, Service, Wait, search};
use crate::turn::Turn;

/// The most a test waits for what must come.
const PATIENCE: Duration = Duration::from_secs(20);

/// What the service was asked: the kind, the element's number, and the point.
type Asked = Arc<Mutex<Vec<(u64, u64, Option<(f64, f64)>)>>>;

/// The kinds of a question for a name, and for a name and a value.
const NAMED: u64 = 100;
const VALUED: u64 = 101;

/// An element of the framework's with this number.
fn element(classes: Classes, number: u64) -> Object {
    let object = new(classes.element).unwrap();
    // SAFETY: the class has both calls, which take a number each.
    unsafe {
        let () = msg_send![&*object, setPid: 7_i32];
        let () = msg_send![&*object, setObjectID: number];
    }
    object
}

fn id(object: u64) -> Id {
    Id { process: 7, object }
}

/// What the service says of an element: a button at `at`, with these in it.
fn button(classes: Classes, at: [f64; 4], children: &[u64]) -> Object {
    let children: Vec<_> = children.iter().map(|&it| element(classes, it)).collect();
    let children = NSArray::from_retained_slice(&children);
    let frame = NSRect::new(NSPoint::new(at[0], at[1]), NSSize::new(at[2], at[3]));
    let frame = NSValue::new(frame);
    let number = |of: i32| NSNumber::new_i32(of);
    let keys = [8, 21, 27, 45, 51, 66, 77].map(number);
    let numbers = [1, 2, 3, 0, 1].map(number);
    let [enabled, role, subrole, remote, traits] = &numbers;
    let values: [&AnyObject; 7] = [&children, &frame, enabled, role, subrole, remote, traits];
    let dictionary: Retained<NSDictionary<NSNumber, AnyObject>> =
        NSDictionary::from_slices(&keys.each_ref().map(|key| &**key), &values);
    Retained::into_super(Retained::into_super(dictionary.into_erased()))
}

trait Erased {
    fn into_erased(self) -> Retained<NSDictionary>;
}

impl Erased for Retained<NSDictionary<NSNumber, AnyObject>> {
    fn into_erased(self) -> Retained<NSDictionary> {
        // SAFETY: what is in it is read as any object from now on.
        unsafe { Retained::cast_unchecked(self) }
    }
}

/// `result` in a response of the framework's, archived.
fn archived(classes: Classes, result: Option<&AnyObject>) -> Vec<u8> {
    let response = new(classes.response).unwrap();
    // SAFETY: the class has this call, which takes an object or null, and is made to be archived.
    let data = unsafe {
        let () = msg_send![&*response, setResultData: result];
        NSKeyedArchiver::archivedDataWithRootObject_requiringSecureCoding_error(&response, true)
    };
    data.unwrap().to_vec()
}

/// The kind of a question, the number of the element it is about, and its point.
fn read(classes: Classes, asked: &Answer<'_>) -> (u64, u64, Option<(f64, f64)>) {
    assert_eq!(asked.text(CLASS), Some(c"AXPTranslatorRequest"));
    let payload = asked.part(PAYLOAD).unwrap();
    let data = NSData::with_bytes(payload.data(c"translatorRequest").unwrap());
    // SAFETY: the class has these calls, which give a number and an object each.
    unsafe {
        let request =
            NSKeyedUnarchiver::unarchivedObjectOfClass_fromData_error(classes.request, &data);
        let request = request.unwrap();
        let kind: u64 = msg_send![&*request, requestType];
        let about: Object = msg_send![&*request, translation];
        // One of no process is about nothing, and has any number.
        let process: i32 = msg_send![&*about, pid];
        let number: u64 = msg_send![&*about, objectID];
        let number = if process == 0 { 0 } else { number };
        let parameters: Object = msg_send![&*request, parameters];
        let parameters = parameters.downcast::<NSDictionary>().unwrap();
        let of = |name: &str| parameters.objectForKey(&NSString::from_str(name));
        if kind == ATTRIBUTES {
            let all = of("attributes").unwrap().downcast::<NSArray>().unwrap();
            let all = all
                .to_vec()
                .into_iter()
                .map(|one| one.downcast::<NSNumber>().unwrap());
            let all: Vec<_> = all.map(|one| one.as_i32()).collect();
            // A question for words is told by another number for its kind.
            if all != ALL {
                let kind = if all == [NAME] { NAMED } else { VALUED };
                assert!(kind == NAMED || all == [NAME, VALUES[0], VALUES[1], VALUES[2]]);
                return (kind, number, None);
            }
        } else {
            let display = of("displayId").unwrap().downcast::<NSNumber>().unwrap();
            assert_eq!(display.as_i32(), 0);
        }
        let point = of("point").map(|point| point.downcast::<NSValue>().unwrap());
        let point = point.map(|point| point.get_point().unwrap());
        (kind, number, point.map(|point| (point.x, point.y)))
    }
}

fn says<'a>(answer: Message<'a>, inner: Message<'_>, data: &[u8]) -> Message<'a> {
    answer
        .text(CLASS, c"AXPTranslatorResponse")
        .with(PAYLOAD, &inner.data(c"translatorResponse", data))
}

/// A service with an app, number 1, and a button in it, number 2, which is at every point.
fn service(asked: Asked) -> Peer {
    let classes = Classes::load().unwrap();
    Peer::answering(Box::new(move |message, answer| {
        let what = read(classes, message);
        let result = match what {
            (FRONT, ..) => Some(element(classes, 1)),
            (AT, ..) => Some(element(classes, 2)),
            (_, 1, _) => Some(button(classes, [0.0, 0.0, 400.0, 800.0], &[2])),
            (_, 2, _) => Some(button(classes, [10.0, 20.5, 60.0, 40.0], &[])),
            _ => None,
        };
        asked.lock().unwrap().push(what);
        let inner = answer.another();
        Some(says(answer, inner, &archived(classes, result.as_deref())))
    }))
}

fn lies(turn: Turn) -> Lies {
    let upright = (400.0, 800.0);
    Lies { upright, turn }
}

fn asking(peer: &Peer, turn: Turn) -> (Reach, Box<dyn Service>) {
    let mut reach = Reach::new().unwrap();
    let service = reach
        .service(lies(turn), |_| peer.connection())
        .expect("a connection");
    (reach, service)
}

fn patient(does: impl FnOnce(Wait<'_>)) {
    does(Wait {
        until: Instant::now() + PATIENCE,
        stopped: &|| false,
    });
}

#[test]
fn an_element_comes_with_its_place_its_kind_and_what_is_in_it() {
    let asked = Asked::default();
    let peer = service(Arc::clone(&asked));
    let (_reach, mut service) = asking(&peer, Turn::None);
    patient(|wait| {
        assert_eq!(service.front(wait), Ok(Some(id(1))));
        let app = service.element(id(1), wait).unwrap().unwrap();
        assert_eq!(app.children, [id(2)]);
        let its = service.element(id(2), wait).unwrap().unwrap();
        let frame = Frame {
            x: 10.0,
            y: 20.5,
            width: 60.0,
            height: 40.0,
        };
        assert_eq!(its.frame, frame);
        assert_eq!((its.role, its.subrole, its.traits), (2, 3, 1));
        assert!(its.enabled && !its.remote && its.children.is_empty());
        assert_eq!(service.element(id(3), wait), Ok(None), "never given");
        assert_eq!(service.at(30.0, 40.0, wait), Ok(Some(id(2))));
    });
    let all = [
        (FRONT, 0, None),
        (ATTRIBUTES, 1, None),
        (ATTRIBUTES, 2, None),
        (AT, 0, Some((30.0, 40.0))),
    ];
    assert_eq!(*asked.lock().unwrap(), all);
}

#[test]
fn words_come_as_text_whatever_they_are_and_the_value_only_if_it_is_asked_for() {
    let classes = Classes::load().unwrap();
    let asked = Asked::default();
    let its = Arc::clone(&asked);
    let peer = Peer::answering(Box::new(move |message, answer| {
        let what = read(classes, message);
        let result = match what {
            (FRONT, ..) => Some(element(classes, 1)),
            (NAMED | VALUED, 1, _) => {
                // The half of a pair in the name, a number, and what is no words.
                let half = [0x41_u16, 0xd83d, 0x42];
                // SAFETY: the pointer is to so many units, which are copied.
                let name = unsafe {
                    NSString::initWithCharacters_length(
                        NSString::alloc(),
                        std::ptr::NonNull::from(&half).cast(),
                        half.len(),
                    )
                };
                let keys = [NAME, VALUES[0], VALUES[1]].map(NSNumber::new_i32);
                let (value, none) = (NSNumber::new_i32(1), NSArray::<NSNumber>::new());
                let values: [&AnyObject; 3] = [&name, &value, &none];
                let dictionary: Retained<NSDictionary<NSNumber, AnyObject>> =
                    NSDictionary::from_slices(&keys.each_ref().map(|key| &**key), &values);
                Some(Retained::into_super(Retained::into_super(
                    dictionary.into_erased(),
                )))
            }
            _ => None,
        };
        its.lock().unwrap().push(what);
        let inner = answer.another();
        Some(says(answer, inner, &archived(classes, result.as_deref())))
    }));
    let (_reach, mut service) = asking(&peer, Turn::None);
    patient(|wait| {
        assert_eq!(service.front(wait), Ok(Some(id(1))));
        let name = service.says(id(1), false, wait).ok().unwrap();
        assert_eq!((name.name.as_str(), name.values.len()), ("A\u{fffd}B", 0));
        let both = service.says(id(1), true, wait).ok().unwrap();
        assert_eq!((both.values, both.cut), (vec!["1".to_owned()], false));
        let none = service.says(id(9), true, wait).ok().unwrap();
        assert!(
            none.name.is_empty() && none.values.is_empty(),
            "never given"
        );
    });
    let kinds: Vec<_> = asked.lock().unwrap().iter().map(|what| what.0).collect();
    assert_eq!(kinds, [FRONT, NAMED, VALUED]);
}

#[test]
fn a_text_longer_than_is_read_says_that_it_goes_on() {
    let text = |len: usize| super::words(&NSString::from_str(&"a".repeat(len)), 9).unwrap();
    assert_eq!(text(9), ("a".repeat(9), false));
    assert_eq!(text(10), ("a".repeat(9), true));
}

#[test]
fn a_point_of_a_turned_screen_is_asked_as_on_the_one_upright() {
    let cases = [
        (Turn::None, (400.0, 800.0), (100.0, 200.0)),
        (Turn::Right, (800.0, 400.0), (200.0, 700.0)),
        (Turn::Half, (400.0, 800.0), (300.0, 600.0)),
        (Turn::Left, (800.0, 400.0), (200.0, 100.0)),
    ];
    for (turn, size, point) in cases {
        let asked = Asked::default();
        let peer = service(Arc::clone(&asked));
        let (_reach, mut service) = asking(&peer, turn);
        assert_eq!(service.size(), size);
        patient(|wait| {
            service.at(100.0, 200.0, wait).unwrap();
        });
        assert_eq!(asked.lock().unwrap()[0].2, Some(point), "{turn:?}");
    }
}

#[test]
fn an_answer_of_another_kind_or_too_large_or_broken_is_none() {
    type Breaks = fn(Classes) -> (&'static std::ffi::CStr, Vec<u8>);
    let cases: [(&str, Breaks); 5] = [
        ("another class", |classes| {
            (c"AXPTranslatorRequest", archived(classes, None))
        }),
        ("no archive", |_| (c"AXPTranslatorResponse", vec![7; 99])),
        ("nothing", |_| (c"AXPTranslatorResponse", Vec::new())),
        ("too large", |classes| {
            // It would be read, were it not for its size.
            let filler = NSData::with_bytes(&vec![0; LARGEST]);
            let result = NSArray::from_retained_slice(&[filler]);
            (c"AXPTranslatorResponse", archived(classes, Some(&result)))
        }),
        ("another object", |classes| {
            let request = new(classes.request).unwrap();
            // SAFETY: the class is made to be archived.
            let data = unsafe {
                NSKeyedArchiver::archivedDataWithRootObject_requiringSecureCoding_error(
                    &request, true,
                )
            };
            (c"AXPTranslatorResponse", data.unwrap().to_vec())
        }),
    ];
    let classes = Classes::load().unwrap();
    for (name, breaks) in cases {
        let peer = Peer::answering(Box::new(move |_, answer| {
            let (class, data) = breaks(classes);
            let inner = answer.another().data(c"translatorResponse", &data);
            Some(answer.text(CLASS, class).with(PAYLOAD, &inner))
        }));
        let (_reach, mut service) = asking(&peer, Turn::None);
        patient(|wait| assert_eq!(service.front(wait), Err(Fault::Silent), "{name}"));
    }
    // An answer without what it is to have, and values of other classes, are no elements.
    let peer = Peer::answering(Box::new(|_, answer| Some(answer)));
    let (_reach, mut service) = asking(&peer, Turn::None);
    patient(|wait| assert_eq!(service.front(wait), Err(Fault::Silent)));
    let peer = Peer::answering(Box::new(move |_, answer| {
        let text = NSString::from_str("no element");
        let inner = answer.another();
        Some(says(answer, inner, &archived(classes, Some(&text))))
    }));
    let (_reach, mut service) = asking(&peer, Turn::None);
    patient(|wait| assert_eq!(service.front(wait), Ok(None)));
}

#[test]
fn a_question_without_an_answer_in_time_keeps_the_next_search_waiting_for_it() {
    let classes = Classes::load().unwrap();
    let (go, waits) = std::sync::mpsc::channel::<()>();
    let (waits, count) = (Mutex::new(waits), Arc::new(AtomicUsize::new(0)));
    let its = Arc::clone(&count);
    let peer = Peer::answering(Box::new(move |_, answer| {
        if its.fetch_add(1, Ordering::SeqCst) == 0 {
            let _ = waits.lock().unwrap().recv();
        }
        let inner = answer.another();
        Some(says(answer, inner, &archived(classes, None)))
    }));
    let (mut reach, mut service) = asking(&peer, Turn::None);
    let soon = Wait {
        until: Instant::now() + Duration::from_millis(50),
        stopped: &|| false,
    };
    assert_eq!(service.front(soon), Err(Fault::Silent));
    let same = |_: &_| -> Option<Object> { panic!("there is a connection") };
    let mut next = reach.service(lies(Turn::None), same).unwrap();
    assert_eq!(search(&mut *next, &|| false).err(), Some(Fault::Busy));
    go.send(()).unwrap();
    // Once the late answer came, it is asked again.
    let until = Instant::now() + PATIENCE;
    while reach.owed.load(Ordering::SeqCst) > 0 {
        assert!(Instant::now() < until, "the answer never came");
        std::thread::sleep(Duration::from_millis(1));
    }
    patient(|wait| assert_eq!(next.front(wait), Ok(None)));
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[test]
fn a_search_nobody_wants_waits_for_no_answer_and_a_service_that_dies_is_reached_anew() {
    let classes = Classes::load().unwrap();
    let hangs = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let its = Arc::clone(&hangs);
    let peer = Peer::answering(Box::new(move |_, answer| {
        let inner = answer.another();
        (!its.load(Ordering::SeqCst)).then(|| says(answer, inner, &archived(classes, None)))
    }));
    let (mut reach, mut service) = asking(&peer, Turn::None);
    let looks = std::cell::Cell::new(0);
    let stopped = || {
        looks.set(looks.get() + 1);
        looks.get() > 1
    };
    let wait = Wait {
        until: Instant::now() + PATIENCE,
        stopped: &stopped,
    };
    assert_eq!(service.front(wait), Err(Fault::Stopped));
    assert_eq!(service.front(wait), Err(Fault::Stopped));
    hangs.store(false, Ordering::SeqCst);
    peer.dies();
    // Its end is the answer to what it still owed, and the next search gets another connection.
    let until = Instant::now() + PATIENCE;
    let mut next = loop {
        assert!(Instant::now() < until, "its end is never seen");
        let mut anew = false;
        let service = reach.service(lies(Turn::None), |_| {
            anew = true;
            peer.connection()
        });
        if anew && reach.owed.load(Ordering::SeqCst) == 0 {
            break service.unwrap();
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    patient(|wait| assert_eq!(next.front(wait), Ok(None)));
}
