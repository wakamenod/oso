//! A look with names on its way to a helper and back (ADR 0357, step 7).
//!
//! Must not depend on: the real helper, or who looks.

use std::sync::Arc;

use super::{Helper, TIMES, fakes, small};
use crate::client::{Names, State, Things};
use crate::message::{
    Asked, Kind, MAX_PLACES, Name, Named, NamesPart, NoElements, Part, Place, Point, Told,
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
