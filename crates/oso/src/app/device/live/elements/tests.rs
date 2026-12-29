//! Tests of a search on the frames' thread with a made-up helper: what is told, how often, and that what
//! comes of a search that is over is told to nobody.
//!
//! Must not depend on: a helper's process, or the client's own part of the protocol.

use std::time::Duration;

use super::super::tests::{Test, phone};
use super::super::{Came, Order};
use super::*;

/// A made-up helper's searches: how the last one and its look do.
#[derive(Default)]
pub(in super::super) struct Searches {
    last: u32,
    /// The helper is gone: nothing is asked, and no search is known.
    gone: bool,
    elements: Option<Elements>,
    look: Option<Look>,
    looked_at: Vec<u16>,
    pub(in super::super) left: Vec<u32>,
}

impl Searches {
    pub(in super::super) fn find(&mut self) -> Option<u32> {
        self.last += 1;
        self.elements = Some(Elements::Looking);
        (!self.gone).then_some(self.last)
    }

    pub(in super::super) fn elements(&self, search: u32) -> Option<Elements> {
        (self.elements.clone()).filter(|_| !self.gone && search == self.last)
    }

    pub(in super::super) fn look_at(&mut self, search: u32, at: u16) -> bool {
        self.looked_at.push(at);
        self.look = Some(Look::Looking);
        !self.gone && search == self.last
    }

    pub(in super::super) fn look(&self, search: u32) -> Option<Look> {
        self.look.filter(|_| !self.gone && search == self.last)
    }
}

impl Test {
    fn press(&self, number: u64, press: Press) {
        let order = Order::Search(phone(), 1, number, press);
        self.orders.send(order).unwrap();
    }

    /// Changes the helper's searches, and has the thread look.
    fn searches(&self, change: impl FnOnce(&mut Searches)) {
        change(&mut self.picture.1.lock().unwrap().searches);
        self.orders.send(Order::Look).unwrap();
    }

    /// A search of this number begins, and the helper was asked. No other may wait to begin: it would be
    /// taken for this one, and this one would then forget what is said of it.
    fn begins(&self, number: u64) {
        let asked = || self.picture.1.lock().unwrap().searches.last;
        let before = asked();
        self.press(number, Press::Find);
        while asked() == before {
            std::thread::yield_now();
        }
    }

    fn seen(&self) -> (u64, Seen) {
        match self.told.recv_timeout(Duration::from_secs(60)).unwrap() {
            (1, Came::Elements(number, seen)) => (number, seen),
            other => panic!("{other:?}"),
        }
    }

    /// The thread has done all it was told, and told nothing of a search.
    fn tells_nothing(&self) {
        self.begins(99);
        self.searches(|its| its.elements = Some(Elements::None(NoElements::Busy)));
        let end = Seen::Found(Err(NoElements::Busy));
        assert_eq!(self.seen(), (99, end), "nothing came before");
    }
}

fn nothing() -> Arc<Found> {
    Arc::new(Found {
        places: Vec::new(),
        whole: true,
        moved: false,
    })
}

#[test]
fn what_a_search_found_and_each_look_are_told_once() {
    let test = Test::new();
    test.begins(7);
    test.searches(|its| its.elements = Some(Elements::Found(nothing())));
    assert_eq!(test.seen(), (7, Seen::Found(Ok(nothing()))));
    for there in [Some(true), Some(false), None] {
        test.press(7, Press::Look(3));
        // The look may not have been asked yet, which would forget what is said here.
        while test.picture.1.lock().unwrap().searches.look != Some(Look::Looking) {
            std::thread::yield_now();
        }
        test.searches(|its| its.look = Some(Look::Looked(there)));
        assert_eq!(test.seen(), (7, Seen::Looked(there)));
    }
    assert_eq!(test.picture.1.lock().unwrap().searches.looked_at, [3, 3, 3]);
    test.searches(|_| {});
    test.tells_nothing();
}

#[test]
fn a_search_that_is_over_tells_nothing_and_a_new_one_ends_it_too() {
    let test = Test::new();
    test.begins(1);
    test.press(1, Press::Leave);
    test.press(1, Press::Look(0));
    // Only once it is over: before, what is found is told.
    while test.picture.1.lock().unwrap().searches.left != [1] {
        std::thread::yield_now();
    }
    test.searches(|its| its.elements = Some(Elements::Found(nothing())));
    test.begins(2);
    test.press(1, Press::Leave);
    test.tells_nothing();
    let searches = &test.picture.1.lock().unwrap().searches;
    assert_eq!(searches.left, [1, 2], "each once");
    assert!(searches.looked_at.is_empty());
}

#[test]
fn a_search_ends_with_its_helper_and_one_that_is_not_asked_ends_at_once() {
    let test = Test::new();
    let silent = Seen::Found(Err(NoElements::Silent));
    test.begins(1);
    test.searches(|its| its.gone = true);
    assert_eq!(test.seen(), (1, silent.clone()));
    test.press(1, Press::Look(0));
    assert_eq!(test.seen(), (1, Seen::Looked(None)));
    test.press(2, Press::Find);
    assert_eq!(test.seen(), (2, silent));
}
