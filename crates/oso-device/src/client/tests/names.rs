//! A look with names on its way to a helper and back (ADR 0357, step 7).
//!
//! Must not depend on: the real helper, or who looks.

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use super::{Helper, TIMES, fakes, small, version};
use crate::client::{Look, Names, State, Things, Typing};
use crate::message::{
    Asked, Kind, MAX_KEYS, MAX_PLACES, Name, Named, NamesPart, NoElements, PART_KEYS, Part, Place,
    Point, TextOver, Told, Typed,
};

fn named(name: &str) -> Named {
    let at = |x, y| Point { x, y };
    Named {
        place: Place::new(at(1, 1), at(9, 9), false).unwrap(),
        kind: Kind::Button,
        name: Name::new(name),
        on: None,
        chosen: false,
        disabled: false,
    }
}

const LAST: NamesPart = NamesPart::Last {
    whole: true,
    moved: false,
};

fn seen(all: Vec<Named>) -> Option<Names> {
    Some(Names::Seen(Arc::new(Things {
        all,
        whole: true,
        moved: false,
    })))
}

/// Has a frame. Whether it takes touches it does not say.
fn ready(helper: &mut Helper) {
    helper.hello();
    helper.size(small());
    helper.frame(0, 1);
}

#[test]
fn a_look_is_apart_from_the_search_and_one_that_is_over_says_nothing() {
    let mut fakes = fakes(TIMES, |_, mut helper| {
        ready(&mut helper);
        let tell = |look, part| helper.tell(&Told::Names { look, part });
        let asked = || helper.channel.asked().unwrap().0;
        assert_eq!(asked(), Asked::Names { look: 1 });
        helper.tell(&Told::Hands(true));
        assert_eq!(asked(), Asked::Elements { search: 1 });
        tell(1, NamesPart::One(named("Pay")));
        tell(1, NamesPart::One(named("Later")));
        tell(1, LAST);
        assert_eq!(asked(), Asked::Names { look: 2 });
        assert_eq!(asked(), Asked::Names { look: 3 });
        tell(2, NamesPart::One(named("Pay")));
        tell(3, NamesPart::Stopped);
        tell(2, LAST);
        assert_eq!(asked(), Asked::LeaveNames { look: 3 });
        tell(3, LAST);
        let part = Part::None(NoElements::Silent);
        helper.tell(&Told::Elements { search: 1, part });
        assert_eq!(asked(), Asked::Names { look: 4 });
        tell(4, NamesPart::None(NoElements::Busy));
        assert_eq!(helper.ended(), []);
    });
    let live = fakes.live();
    fakes.until(&live, |live| live.state() == State::Live);
    // Before it is known whether the device takes touches.
    let first = live.find_names().unwrap();
    assert_eq!(live.names(first), Some(Names::Looking));
    fakes.until(&live, |live| live.hands() == Some(true));
    let search = live.find_elements().unwrap();
    fakes.until(&live, |live| live.names(first) != Some(Names::Looking));
    assert_eq!(live.names(first), seen(vec![named("Pay"), named("Later")]));
    let second = live.find_names().unwrap();
    let third = live.find_names().unwrap();
    assert_eq!((live.names(first), live.names(second)), (None, None));
    fakes.until(&live, |live| live.names(third) != Some(Names::Looking));
    assert_eq!(live.names(third), Some(Names::Stopped));
    live.leave_names(second);
    live.leave_names(third);
    assert_eq!(live.names(third), None);
    assert!(live.elements(search).is_some(), "the person's stays");
    let fourth = live.find_names().unwrap();
    fakes.until(&live, |live| live.names(fourth) != Some(Names::Looking));
    let busy = Names::None(NoElements::Busy);
    assert_eq!(live.names(fourth), Some(busy));
    fakes.over(live);
}

#[test]
fn a_helper_that_tells_too_much_or_after_the_last_breaks_the_protocol() {
    for much in [true, false] {
        let mut fakes = fakes(TIMES, move |start, mut helper| {
            ready(&mut helper);
            if start > 0 {
                helper.ended();
                return;
            }
            assert_eq!(helper.channel.asked().unwrap().0, Asked::Names { look: 1 });
            let part = |part| Told::Names { look: 1, part };
            if much {
                for _ in 0..=MAX_PLACES {
                    // The last ones may find nobody.
                    let _ = helper.channel.tell(&part(NamesPart::One(named("a"))));
                }
            } else {
                helper.tell(&part(LAST));
                let _ = helper.channel.tell(&part(LAST));
            }
            helper.ended();
        });
        let live = fakes.live();
        fakes.until(&live, |live| live.state() == State::Live);
        assert_eq!(live.find_names(), Some(1));
        // The look went with its helper, and another helper came.
        fakes.until(&live, |live| {
            live.names(1).is_none() && live.state() == State::Live
        });
        fakes.over(live);
    }
}

#[test]
fn there_is_no_look_without_a_picture() {
    let mut fakes = fakes(TIMES, |_, helper| {
        helper.hello();
        helper.tell(&Told::Off);
    });
    let live = fakes.live();
    assert_eq!(live.find_names(), None);
    fakes.until(&live, |live| matches!(live.state(), State::Ended(_)));
    assert_eq!(live.find_names(), None);
}

#[test]
fn a_thing_of_a_look_is_looked_at_once_at_a_time_and_only_while_the_look_is_kept() {
    let mut fakes = fakes(TIMES, |_, mut helper| {
        ready(&mut helper);
        helper.tell(&Told::Hands(true));
        let asked = || helper.channel.asked().unwrap().0;
        let still = |look, at, there| helper.tell(&Told::NameStill { look, at, there });
        assert_eq!(asked(), Asked::Names { look: 1 });
        let one = NamesPart::One(named("Pay"));
        for part in [one, LAST] {
            helper.tell(&Told::Names { look: 1, part });
        }
        assert_eq!(asked(), Asked::NameStill { look: 1, at: 0 });
        still(1, 0, Some(true));
        assert_eq!(asked(), Asked::NameStill { look: 1, at: 7 });
        still(1, 7, None);
        assert_eq!(asked(), Asked::LeaveNames { look: 1 });
        // It crossed, and says nothing to anybody.
        still(1, 7, Some(true));
        // It says that this was read.
        helper.frame(0, 2);
        assert_eq!(helper.ended(), []);
    });
    let live = fakes.live();
    fakes.until(&live, |live| live.hands() == Some(true));
    let look = live.find_names().unwrap();
    fakes.until(&live, |live| live.names(look) != Some(Names::Looking));
    assert_eq!(live.name_look(look), None);
    assert!(!live.look_at_name(look + 1, 0));
    assert!(live.look_at_name(look, 0));
    let looked = Some(Look::Looked(Some(true)));
    fakes.until(&live, |live| live.name_look(look) != Some(Look::Looking));
    assert_eq!(live.name_look(look), looked);
    assert!(live.look_at_name(look, 7));
    fakes.until(&live, |live| live.name_look(look) != Some(Look::Looking));
    assert_eq!(live.name_look(look), Some(Look::Looked(None)));
    live.leave_names(look);
    assert_eq!(live.name_look(look), None);
    assert!(!live.look_at_name(look, 0));
    fakes.until(&live, |live| version(live) == 2);
    assert_eq!((live.name_look(look), fakes.starts()), (None, 1));
    fakes.over(live);
}

#[test]
fn a_word_about_a_thing_nobody_asked_for_breaks_the_protocol() {
    let mut fakes = fakes(TIMES, |start, mut helper| {
        ready(&mut helper);
        if start == 0 {
            helper.tell(&Told::Hands(true));
            assert_eq!(helper.channel.asked().unwrap().0, Asked::Names { look: 1 });
            helper.tell(&Told::Names {
                look: 1,
                part: LAST,
            });
            let there = Some(true);
            let _ = (helper.channel).tell(&Told::NameStill {
                look: 1,
                at: 0,
                there,
            });
        }
        helper.ended();
    });
    let live = fakes.live();
    fakes.until(&live, |live| live.state() == State::Live);
    assert_eq!(live.find_names(), Some(1));
    fakes.until(&live, |live| {
        live.names(1).is_none() && live.state() == State::Live
    });
    fakes.over(live);
}

fn keys(count: usize) -> Vec<Typed> {
    (4..30)
        .cycle()
        .take(count)
        .map(|code| Typed::new(code, 0).unwrap())
        .collect()
}

#[test]
fn a_text_goes_in_parts_and_its_end_is_told_once() {
    let (go, wait) = channel::<()>();
    let wait = Mutex::new(wait);
    let mut fakes = fakes(TIMES, move |_, mut helper| {
        ready(&mut helper);
        helper.tell(&Told::Hands(true));
        let asked = || helper.channel.asked().unwrap().0;
        assert_eq!(asked(), Asked::Names { look: 1 });
        // It answers only once a text was tried.
        wait.lock().unwrap().recv().unwrap();
        for part in [NamesPart::One(named("Mail")), LAST] {
            helper.tell(&Told::Names { look: 1, part });
        }
        let mut got = Vec::new();
        for ends in [false, true] {
            let Asked::Type {
                look: 1,
                at: 0,
                last,
                keys,
            } = asked()
            else {
                panic!("no text");
            };
            assert_eq!(last, ends);
            got.extend_from_slice(keys.all());
        }
        assert_eq!(got, keys(PART_KEYS + 1));
        let over = |how| helper.tell(&Told::TextOver { look: 1, how });
        over(TextOver::All);
        assert!(matches!(asked(), Asked::Type { last: true, .. }));
        let person = true;
        assert_eq!(asked(), Asked::StopTyping { look: 1, person });
        over(TextOver::Partly);
        assert!(matches!(asked(), Asked::Type { last: true, .. }));
        assert_eq!(asked(), Asked::LeaveNames { look: 1 });
        // It crossed, and says nothing to anybody.
        over(TextOver::NoFocus);
        // It says that this was read.
        helper.frame(0, 2);
        assert_eq!(helper.ended(), []);
    });
    let live = fakes.live();
    fakes.until(&live, |live| live.hands() == Some(true));
    let look = live.find_names().unwrap();
    assert!(!live.type_into(look, 0, &keys(1)), "not before its answer");
    go.send(()).unwrap();
    fakes.until(&live, |live| live.names(look) != Some(Names::Looking));
    assert_eq!(live.typing(look), None);
    for wrong in [0, MAX_KEYS + 1] {
        assert!(!live.type_into(look, 0, &keys(wrong)));
    }
    assert!(!live.type_into(look + 1, 0, &keys(1)));
    assert!(live.type_into(look, 0, &keys(PART_KEYS + 1)));
    fakes.until(&live, |live| {
        live.typing(look) == Some(Typing::Over(TextOver::All))
    });
    assert!(live.type_into(look, 0, &keys(1)));
    assert!(!live.type_into(look, 0, &keys(1)), "one at a time");
    live.stop_typing(look, true);
    fakes.until(&live, |live| {
        live.typing(look) == Some(Typing::Over(TextOver::Partly))
    });
    assert!(live.type_into(look, 0, &keys(1)));
    live.leave_names(look);
    fakes.until(&live, |live| version(live) == 2);
    assert_eq!((live.typing(look), fakes.starts()), (None, 1));
    fakes.over(live);
}
