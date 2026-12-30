//! A search through the helper (ADR 0357, step 5): what oso is told of it, and that nothing waits
//! for it.
//!
//! Must not depend on: a framework of Apple's, or how a search goes.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use oso_device::message::{Asked, NamesPart, NoElements, PART_PLACES, Part, Told};

use super::{Finger, Now, Oso, picture, upright};
use crate::search::{Element, Fault, Frame, Id, Says, Service, Wait, role};

/// So many buttons one below the other. Each question first says so, and waits for word if it is to.
struct Buttons {
    count: u64,
    asks: Sender<()>,
    waits: Option<Receiver<()>>,
}

fn buttons(count: u64) -> (Buttons, Receiver<()>) {
    let (asks, asked) = channel();
    let waits = None;
    (Buttons { count, asks, waits }, asked)
}

impl Buttons {
    fn asks(&self, wait: Wait<'_>) -> Result<(), Fault> {
        if (wait.stopped)() {
            return Err(Fault::Stopped);
        }
        let _ = self.asks.send(());
        if let Some(waits) = &self.waits {
            // A test that ends lets it go.
            let _ = waits.recv();
        }
        Ok(())
    }
}

fn id(object: u64) -> Id {
    Id { process: 1, object }
}

#[expect(clippy::cast_precision_loss, reason = "a few buttons")]
fn frame(object: u64) -> Frame {
    Frame {
        x: 0.0,
        y: object as f64 * 10.0,
        width: 32.0,
        height: 10.0,
    }
}

impl Service for Buttons {
    #[expect(clippy::cast_precision_loss, reason = "a few buttons")]
    fn size(&self) -> (f64, f64) {
        (32.0, self.count as f64 * 10.0)
    }

    fn front(&mut self, wait: Wait<'_>) -> Result<Option<Id>, Fault> {
        self.asks(wait)?;
        Ok(Some(id(self.count)))
    }

    fn element(&mut self, its: Id, wait: Wait<'_>) -> Result<Option<Element>, Fault> {
        self.asks(wait)?;
        let app = its.object == self.count;
        Ok(Some(Element {
            frame: frame(its.object),
            role: if app { 1 } else { role::BUTTON },
            subrole: 0,
            traits: 0,
            enabled: true,
            remote: false,
            children: (0..self.count).filter(|_| app).map(id).collect(),
        }))
    }

    fn says(&mut self, id: Id, _: bool, wait: Wait<'_>) -> Result<Says, Fault> {
        self.asks(wait)?;
        Ok(Says {
            name: format!("button {}", id.object),
            ..Says::default()
        })
    }

    fn at(&mut self, _: f64, y: f64, wait: Wait<'_>) -> Result<Option<Id>, Fault> {
        self.asks(wait)?;
        let on = |object: &u64| (frame(*object).y..frame(*object).y + 10.0).contains(&y);
        Ok((0..self.count).find(on).map(id))
    }
}

/// A device that takes touches, before which oso asks for no search: the screen is there then.
fn ready() -> Oso {
    let oso = Oso::new(Now::Nothing);
    oso.takes(true);
    oso
}

impl Oso {
    fn asks(&self, asked: Asked) {
        self.channel.ask(asked).unwrap();
    }

    /// What the device has on its screen for the next search.
    fn has(&self, service: impl Service + 'static) {
        *self.service.lock().unwrap() = Some(Box::new(service));
    }
}

#[test]
fn what_was_found_is_told_in_parts_and_looked_at_until_it_is_left() {
    let oso = ready();
    let count = PART_PLACES as u64 + 3;
    oso.has(buttons(count).0);
    oso.asks(Asked::Elements { search: 7 });
    let Told::Elements {
        search: 7,
        part: Part::More(first),
    } = oso.told()
    else {
        panic!("not the first part");
    };
    let Told::Elements {
        search: 7,
        part:
            Part::Last {
                places,
                whole: true,
                moved: false,
            },
    } = oso.told()
    else {
        panic!("not the last part");
    };
    assert_eq!((first.len(), places.len()), (PART_PLACES, 3));
    let last = places[2].corner().y;
    assert!(first[0].corner().y < first[1].corner().y && places[1].corner().y < last);

    let still = |search, at, there| Told::Still { search, at, there };
    oso.asks(Asked::Still { search: 7, at: 29 });
    assert_eq!(oso.told(), still(7, 29, Some(true)));
    oso.asks(Asked::Still { search: 7, at: 30 });
    assert_eq!(
        oso.told(),
        still(7, 30, Some(false)),
        "there is no such place"
    );
    // Nothing is said of what is left, or was never asked for.
    oso.asks(Asked::Leave { search: 6 });
    oso.asks(Asked::Leave { search: 7 });
    oso.asks(Asked::Still { search: 7, at: 1 });
    oso.asks(Asked::Still { search: 9, at: 1 });
    // This one has no service any more.
    oso.asks(Asked::Elements { search: 0 });
    let part = Part::None(NoElements::Missing);
    assert_eq!(oso.told(), Told::Elements { search: 0, part });
}

#[test]
fn a_search_that_hangs_holds_nothing_up_and_the_next_one_ends_it() {
    let oso = Oso::new(picture(upright()));
    assert_eq!(oso.told(), Told::Size(upright()));
    let (mut hangs, asked) = buttons(3);
    let (go, waits) = channel();
    hangs.waits = Some(waits);
    oso.has(hangs);
    oso.asks(Asked::Elements { search: 1 });
    asked.recv_timeout(Duration::from_secs(20)).unwrap();
    // The picture and the finger go on.
    oso.gives(upright());
    assert_eq!(oso.told(), Told::Frame { place: 0 });
    oso.takes(true);
    oso.touch(Finger::Down, 1);
    // Another is asked for. The key after it says that it was read.
    oso.has(buttons(2).0);
    oso.asks(Asked::Elements { search: 2 });
    oso.key(5);
    assert_eq!(oso.told(), Told::Typed);
    go.send(()).unwrap();
    let Told::Elements {
        search: 2,
        part: Part::Last { places, .. },
    } = oso.told()
    else {
        panic!("not the second search's");
    };
    assert_eq!(places.len(), 2);
    assert!(asked.recv().is_err(), "the first one asked nothing more");
    assert!(oso.did(1).contains(&super::Did::Touch(Finger::Down, 1)));
}

/// What a look tells, to its last part.
fn told_of(oso: &Oso, look: u32) -> (Vec<String>, NamesPart) {
    let mut all = Vec::new();
    loop {
        match oso.told() {
            Told::Names {
                look: its,
                part: NamesPart::One(named),
            } if its == look => all.push(named.name.as_str().to_owned()),
            Told::Names { look: its, part } if its == look => return (all, part),
            other => panic!("not of the look: {other:?}"),
        }
    }
}

#[test]
fn a_look_tells_names_and_leaves_what_the_persons_search_found() {
    let oso = ready();
    oso.has(buttons(2).0);
    oso.asks(Asked::Elements { search: 1 });
    assert!(matches!(oso.told(), Told::Elements { .. }));
    oso.has(buttons(3).0);
    oso.asks(Asked::Names { look: 1 });
    let (all, last) = told_of(&oso, 1);
    assert_eq!(all, ["button 0", "button 1", "button 2"]);
    let whole = NamesPart::Last {
        whole: true,
        moved: false,
    };
    assert_eq!(last, whole);
    oso.asks(Asked::Still { search: 1, at: 1 });
    let there = Some(true);
    let (search, at) = (1, 1);
    assert_eq!(oso.told(), Told::Still { search, at, there });
    // There is no service for this one.
    oso.asks(Asked::Names { look: 2 });
    let missing = NamesPart::None(NoElements::Missing);
    assert_eq!(told_of(&oso, 2), (Vec::new(), missing));
}

#[test]
fn the_persons_search_and_their_look_end_an_agents() {
    let oso = ready();
    oso.has(buttons(2).0);
    oso.asks(Asked::Elements { search: 1 });
    assert!(matches!(oso.told(), Told::Elements { .. }));
    let first = [
        Asked::Still { search: 1, at: 0 },
        Asked::Elements { search: 2 },
        Asked::LeaveNames { look: 2 },
    ];
    for (look, person) in (0..).zip(first) {
        let (mut hangs, asked) = buttons(3);
        let (go, waits) = channel();
        hangs.waits = Some(waits);
        oso.has(hangs);
        oso.asks(Asked::Names { look });
        asked.recv_timeout(Duration::from_secs(20)).unwrap();
        oso.has(buttons(2).0);
        oso.asks(person);
        // The key after it says that it was read.
        oso.key(5);
        assert_eq!(oso.told(), Told::Typed);
        go.send(()).unwrap();
        assert_eq!(told_of(&oso, look), (Vec::new(), NamesPart::Stopped));
        assert!(asked.recv().is_err(), "it asked nothing more");
        match person {
            Asked::Still { .. } => assert!(matches!(oso.told(), Told::Still { .. })),
            Asked::Elements { .. } => assert!(matches!(oso.told(), Told::Elements { .. })),
            _ => {}
        }
    }
}

#[test]
fn the_helper_ends_with_its_channel_while_a_search_hangs() {
    let oso = ready();
    let (mut hangs, asked) = buttons(3);
    let (_go, waits) = channel();
    hangs.waits = Some(waits);
    oso.has(hangs);
    oso.asks(Asked::Elements { search: 1 });
    asked.recv_timeout(Duration::from_secs(20)).unwrap();
    oso.did(0);
}

/// Says that it is asked, and panics once it gets word.
struct Falls(Sender<()>, Receiver<()>);

impl Service for Falls {
    fn size(&self) -> (f64, f64) {
        (1.0, 1.0)
    }

    fn front(&mut self, _: Wait<'_>) -> Result<Option<Id>, Fault> {
        self.0.send(()).unwrap();
        let _ = self.1.recv();
        panic!("a fault of this test's");
    }

    fn element(&mut self, _: Id, _: Wait<'_>) -> Result<Option<Element>, Fault> {
        Err(Fault::Silent)
    }

    fn says(&mut self, _: Id, _: bool, _: Wait<'_>) -> Result<Says, Fault> {
        Err(Fault::Silent)
    }

    fn at(&mut self, _: f64, _: f64, _: Wait<'_>) -> Result<Option<Id>, Fault> {
        Err(Fault::Silent)
    }
}

#[test]
fn a_fault_in_the_search_ends_the_channel_with_its_reason_whatever_the_others_do() {
    let oso = ready();
    let ((asks, asked), (falls, waits)) = (channel(), channel());
    oso.has(Falls(asks, waits));
    oso.asks(Asked::Elements { search: 1 });
    asked.recv_timeout(Duration::from_secs(20)).unwrap();
    // As a thread that is at work on the screen, or hangs in a call of it.
    let serving = oso.news.0.upgrade().unwrap();
    let held = serving.lock().unwrap();
    falls.send(()).unwrap();
    assert!(matches!(oso.told(), Told::Failed(_)));
    drop(held);
    drop(serving);
    oso.ended.recv_timeout(Duration::from_secs(20)).unwrap();
}

#[test]
fn what_an_agents_look_found_is_looked_at_until_it_is_left_or_another_begins() {
    let oso = ready();
    oso.has(buttons(3).0);
    oso.asks(Asked::Names { look: 1 });
    assert_eq!(told_of(&oso, 1).0.len(), 3);
    let still = |look, at, there| {
        oso.asks(Asked::NameStill { look, at });
        assert_eq!(oso.told(), Told::NameStill { look, at, there });
    };
    still(1, 2, Some(true));
    still(1, 3, Some(false));
    still(2, 0, Some(false));
    // The person's search ends no look that is over.
    oso.has(buttons(2).0);
    oso.asks(Asked::Elements { search: 1 });
    assert!(matches!(oso.told(), Told::Elements { .. }));
    still(1, 0, Some(true));
    oso.has(buttons(1).0);
    oso.asks(Asked::Names { look: 2 });
    assert_eq!(told_of(&oso, 2).0.len(), 1);
    still(1, 0, Some(false));
    still(2, 0, Some(true));
    oso.asks(Asked::LeaveNames { look: 2 });
    still(2, 0, Some(false));
}

#[test]
fn the_persons_search_ends_the_look_before_an_agents_act() {
    let oso = ready();
    let (free, asked) = buttons(2);
    oso.has(free);
    oso.asks(Asked::Names { look: 0 });
    assert_eq!(told_of(&oso, 0).0.len(), 2);
    let questions = asked.try_iter().count();
    // The next look gets word for each of its questions, and what comes after it for none.
    let (mut hangs, asked) = buttons(2);
    let (go, waits) = channel();
    hangs.waits = Some(waits);
    (0..questions).for_each(|_| go.send(()).unwrap());
    oso.has(hangs);
    oso.asks(Asked::Names { look: 1 });
    assert_eq!(told_of(&oso, 1).0.len(), 2);
    assert_eq!(asked.try_iter().count(), questions);
    oso.asks(Asked::NameStill { look: 1, at: 0 });
    asked.recv_timeout(Duration::from_secs(20)).unwrap();
    oso.has(buttons(2).0);
    oso.asks(Asked::Elements { search: 1 });
    oso.key(5);
    assert_eq!(oso.told(), Told::Typed);
    go.send(()).unwrap();
    let there = None;
    assert_eq!(
        oso.told(),
        Told::NameStill {
            look: 1,
            at: 0,
            there
        }
    );
    assert!(matches!(oso.told(), Told::Elements { .. }));
}
