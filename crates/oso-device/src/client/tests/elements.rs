//! A search on its way to a helper and back (ADR 0357, step 5).
//!
//! Must not depend on: the real helper, or how it searches.

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use super::{Helper, TIMES, fakes, small, version};
use crate::client::{Elements, End, Found, Live, Look, State, Why};
use crate::limits::EARLY_ENDS;
use crate::message::{Asked, MAX_PLACES, NoElements, PART_PLACES, Part, Place, Point, Told};

fn places(count: usize) -> Vec<Place> {
    let at = |x, y| Point { x, y };
    (0..count)
        .map(|x| {
            let x = u16::try_from(x).unwrap();
            Place::new(at(x, 1), at(x + 5, 9), false).unwrap()
        })
        .collect()
}

fn last(places: Vec<Place>) -> Part {
    Part::Last {
        places,
        whole: true,
        moved: false,
    }
}

/// Has a frame, and takes touches.
fn ready(helper: &mut Helper) {
    helper.hello();
    helper.size(small());
    helper.frame(0, 1);
    // The last, as a search may come from then on.
    helper.tell(&Told::Hands(true));
}

fn found(places: Vec<Place>) -> Option<Elements> {
    Some(Elements::Found(Arc::new(Found {
        places,
        whole: true,
        moved: false,
    })))
}

#[test]
fn the_parts_of_a_search_come_as_one_and_those_of_one_before_not_at_all() {
    let mut fakes = fakes(TIMES, |_, mut helper| {
        ready(&mut helper);
        let tell = |search, part| helper.tell(&Told::Elements { search, part });
        let asked = || helper.channel.asked().unwrap().0;
        assert_eq!(asked(), Asked::Elements { search: 1 });
        assert_eq!(asked(), Asked::Elements { search: 2 });
        tell(1, last(places(3)));
        tell(2, Part::More(places(PART_PLACES)));
        tell(1, Part::None(NoElements::Silent));
        tell(2, last(places(4)));
        assert_eq!(asked(), Asked::Still { search: 2, at: 30 });
        helper.tell(&Told::Still {
            search: 1,
            at: 30,
            there: Some(false),
        });
        helper.tell(&Told::Still {
            search: 2,
            at: 30,
            there: Some(true),
        });
        // Only the one that is not over is left.
        assert_eq!(asked(), Asked::Leave { search: 2 });
        tell(2, last(places(1)));
        assert_eq!(asked(), Asked::Elements { search: 3 });
        tell(3, Part::None(NoElements::Missing));
        assert_eq!(helper.ended(), []);
    });
    let live = fakes.live();
    fakes.until(&live, |live| live.hands() == Some(true));
    let first = live.find_elements().unwrap();
    assert_eq!(live.elements(first), Some(Elements::Looking));
    let second = live.find_elements().unwrap();
    assert_eq!(live.elements(first), None);
    fakes.until(&live, |live| {
        live.elements(second) != Some(Elements::Looking)
    });
    let all = [places(PART_PLACES), places(4)].concat();
    assert_eq!(live.elements(second), found(all));
    assert_eq!(live.look(second), None);
    assert!(live.look_at(second, 30) && !live.look_at(first, 30));
    fakes.until(&live, |live| live.look(second) != Some(Look::Looking));
    assert_eq!(live.look(second), Some(Look::Looked(Some(true))));
    live.leave_elements(first);
    live.leave_elements(second);
    assert_eq!((live.elements(second), live.look(second)), (None, None));
    let third = live.find_elements().unwrap();
    fakes.until(&live, |live| {
        live.elements(third) != Some(Elements::Looking)
    });
    let missing = Elements::None(NoElements::Missing);
    assert_eq!(live.elements(third), Some(missing));
    fakes.over(live);
}

#[test]
fn a_search_ends_with_its_helper_and_a_device_that_takes_no_touch_gets_none() {
    let (go, wait) = channel::<()>();
    let wait = Mutex::new(wait);
    let mut fakes = fakes(TIMES, move |start, mut helper| {
        if start == 0 {
            ready(&mut helper);
            assert_eq!(
                helper.channel.asked().unwrap().0,
                Asked::Elements { search: 1 }
            );
            wait.lock().unwrap().recv().unwrap();
            return;
        }
        helper.hello();
        helper.size(small());
        helper.frame(0, 1);
        assert_eq!(helper.ended(), []);
    });
    let live = fakes.live();
    fakes.until(&live, |live| live.hands() == Some(true));
    let search = live.find_elements().unwrap();
    go.send(()).unwrap();
    fakes.until(&live, |live| live.elements(search).is_none());
    fakes.until(&live, |live| version(live) == 2);
    assert_eq!(live.find_elements(), None);
    fakes.over(live);
}

#[test]
fn a_look_while_another_is_under_way_is_not_asked_and_ends_no_honest_helper() {
    let (go, wait) = channel::<()>();
    let wait = Mutex::new(wait);
    let mut fakes = fakes(TIMES, move |_, mut helper| {
        ready(&mut helper);
        let search = 1;
        let asked = || helper.channel.asked().unwrap().0;
        assert_eq!(asked(), Asked::Elements { search });
        let part = last(places(9));
        helper.tell(&Told::Elements { search, part });
        // It answers each it is asked, but only once both others were tried.
        for (at, there) in [(5, Some(true)), (6, None), (6, Some(false))] {
            assert_eq!(asked(), Asked::Still { search, at });
            wait.lock().unwrap().recv().unwrap();
            helper.tell(&Told::Still { search, at, there });
        }
        assert_eq!(helper.ended(), [Asked::Leave { search }]);
    });
    let live = fakes.live();
    fakes.until(&live, |live| live.hands() == Some(true));
    let search = live.find_elements().unwrap();
    fakes.until(&live, |live| {
        live.elements(search) != Some(Elements::Looking)
    });
    for (at, there) in [(5, Some(true)), (6, None), (6, Some(false))] {
        assert!(live.look_at(search, at));
        // The same one again, and another.
        assert!(!live.look_at(search, at) && !live.look_at(search, at + 1));
        assert_eq!(live.look(search), Some(Look::Looking));
        go.send(()).unwrap();
        fakes.until(&live, |live| live.look(search) != Some(Look::Looking));
        assert_eq!(live.look(search), Some(Look::Looked(there)));
    }
    assert_eq!(fakes.starts(), 1);
    live.leave_elements(search);
    fakes.over(live);
}

#[test]
fn a_look_that_could_not_be_asked_is_as_if_it_was_not() {
    let (go, wait) = channel::<()>();
    let wait = Mutex::new(wait);
    let mut fakes = fakes(TIMES, move |_, mut helper| {
        ready(&mut helper);
        let search = 1;
        assert_eq!(
            helper.channel.asked().unwrap().0,
            Asked::Elements { search }
        );
        let part = last(places(9));
        helper.tell(&Told::Elements { search, part });
        assert_eq!(
            helper.channel.asked().unwrap().0,
            Asked::Still { search, at: 5 }
        );
        helper.tell(&Told::Still {
            search,
            at: 5,
            there: Some(true),
        });
        wait.lock().unwrap().recv().unwrap();
        helper.tell(&Told::Hands(false));
        helper.ended();
    });
    let live = fakes.live();
    fakes.until(&live, |live| live.hands() == Some(true));
    let search = live.find_elements().unwrap();
    fakes.until(&live, |live| {
        live.elements(search) != Some(Elements::Looking)
    });
    assert!(live.look_at(search, 5));
    let looked = Some(Look::Looked(Some(true)));
    fakes.until(&live, |live| live.look(search) == looked);
    go.send(()).unwrap();
    fakes.until(&live, |live| live.hands() == Some(false));
    // The device takes no touch any more.
    assert!(!live.look_at(search, 6));
    assert_eq!(live.look(search), looked);
}

/// Ends the helper that answers a search so, and a look at its place 0 after it.
fn breaks(says: impl Fn(&Helper) + Send + Sync + 'static, looks: bool) {
    let mut fakes = fakes(TIMES, move |_, mut helper| {
        ready(&mut helper);
        if let Ok((Asked::Elements { .. }, _)) = helper.channel.asked() {
            says(&helper);
        }
        helper.ended();
    });
    let live = fakes.live();
    let end = loop {
        let is =
            |live: &Live| matches!(live.state(), State::Ended(_)) || live.hands() == Some(true);
        fakes.until(&live, is);
        if let State::Ended(end) = live.state() {
            break end;
        }
        if let Some(search) = live.find_elements() {
            if looks {
                live.look_at(search, 0);
            }
            fakes.until(&live, |live| live.elements(search).is_none());
        }
    };
    assert_eq!(end, End::Broken(Why::Wrong));
    assert_eq!(fakes.starts(), usize::try_from(EARLY_ENDS).unwrap());
}

/// Each helper gets the number of the search from its own first question.
fn tells(helper: &Helper, search: u32, part: Part) {
    // The channel may be closed already, which is what the test is for.
    let _ = helper.channel.tell(&Told::Elements { search, part });
}

#[test]
fn a_helper_with_too_many_places_is_ended() {
    breaks(
        |helper| {
            for search in 1..=EARLY_ENDS {
                for _ in 0..=MAX_PLACES / PART_PLACES {
                    tells(helper, search, Part::More(places(PART_PLACES)));
                }
            }
        },
        false,
    );
}

#[test]
fn a_helper_that_goes_on_after_the_last_part_is_ended() {
    breaks(
        |helper| {
            for search in 1..=EARLY_ENDS {
                tells(helper, search, last(places(1)));
                tells(helper, search, Part::More(places(1)));
            }
        },
        false,
    );
}

#[test]
fn a_helper_that_looked_at_what_nobody_asked_for_is_ended() {
    breaks(
        |helper| {
            for search in 1..=EARLY_ENDS {
                let _ = helper.channel.tell(&Told::Still {
                    search,
                    at: 1,
                    there: Some(true),
                });
            }
        },
        true,
    );
}
