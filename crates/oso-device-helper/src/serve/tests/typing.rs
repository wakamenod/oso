//! An agent's text through the helper (ADR 0357, step 8): that its keys reach the device, and that nothing of
//! it comes after what ends it.
//!
//! Must not depend on: a framework of Apple's, or how a text goes.

use std::time::{Duration, Instant};

use oso_device::message::{
    Asked, Finger, Keys, Kind, MAX_KEYS, NamesPart, PART_KEYS, TextOver, Told, Typed,
};

use super::{Did, Now, Oso};
use crate::search::{Element, Fault, Frame, Id, Says, Service, Wait, role, traits};

/// A field that always has the focus, over an English keyboard.
struct Field;

const KEYS: [&str; 7] = ["q", "w", "e", "r", "t", "y", "delete"];

fn id(object: u64) -> Id {
    Id { process: 1, object }
}

#[expect(clippy::cast_precision_loss, reason = "a few things")]
fn frame(object: u64) -> Frame {
    let (y, height) = if object == 0 {
        (0.0, 90.0)
    } else {
        ((object - 1) as f64 * 10.0, 10.0)
    };
    Frame {
        x: 0.0,
        y,
        width: 32.0,
        height,
    }
}

impl Service for Field {
    fn size(&self) -> (f64, f64) {
        (32.0, 90.0)
    }

    fn front(&mut self, _: Wait<'_>) -> Result<Option<Id>, Fault> {
        Ok(Some(id(0)))
    }

    fn element(&mut self, its: Id, wait: Wait<'_>) -> Result<Option<Element>, Fault> {
        if (wait.stopped)() {
            return Err(Fault::Stopped);
        }
        let (role, traits) = match its.object {
            0 => (1, 0),
            1 => (role::TEXT_FIELD, traits::FOCUSED),
            _ => (role::BUTTON, traits::KEYBOARD_KEY),
        };
        let app = its.object == 0;
        Ok(Some(Element {
            frame: frame(its.object),
            role,
            subrole: 0,
            traits,
            enabled: true,
            remote: false,
            children: (1..=8).filter(|_| app).map(id).collect(),
        }))
    }

    fn says(&mut self, its: Id, _: bool, _: Wait<'_>) -> Result<Says, Fault> {
        // The app has no name, so that the look tells the field alone.
        let name = match usize::try_from(its.object) {
            Ok(0) => "",
            Ok(at) if at >= 2 => KEYS[at - 2],
            _ => "Mail",
        };
        Ok(Says {
            name: name.to_owned(),
            ..Says::default()
        })
    }

    fn at(&mut self, _: f64, y: f64, _: Wait<'_>) -> Result<Option<Id>, Fault> {
        let on = |object: &u64| (frame(*object).y..frame(*object).y + 10.0).contains(&y);
        Ok((1..=8).find(on).map(id))
    }
}

/// A device whose field an agent's look 1 found.
fn looked() -> Oso {
    let oso = Oso::new(Now::Nothing);
    oso.takes(true);
    *oso.service.lock().unwrap() = Some(Box::new(Field));
    oso.channel.ask(Asked::Names { look: 1 }).unwrap();
    loop {
        if let Told::Names { look: 1, part } = oso.told() {
            match part {
                NamesPart::One(its) => assert_eq!(its.kind, Kind::Field),
                NamesPart::Last { .. } => return oso,
                other => panic!("{other:?}"),
            }
        }
    }
}

/// Asks for `count` keys, the codes of the letters one after another.
fn types(oso: &Oso, look: u32, count: usize) -> Vec<Did> {
    let codes: Vec<u8> = (4..30).cycle().take(count).collect();
    let keys: Vec<Typed> = codes
        .iter()
        .map(|&code| Typed::new(code, 0).unwrap())
        .collect();
    let mut parts = keys.chunks(PART_KEYS).peekable();
    while let Some(part) = parts.next() {
        let keys = Keys::new(part).unwrap();
        let last = parts.peek().is_none();
        let at = 0;
        let asked = Asked::Type {
            look,
            at,
            last,
            keys,
        };
        oso.channel.ask(asked).unwrap();
    }
    codes.into_iter().map(Did::Key).collect()
}

/// Waits until the device got a key, but not for ever: a text that ended without one is a fault.
fn begins(oso: &Oso) {
    let last = Instant::now() + Duration::from_secs(30);
    while oso.hands.lock().unwrap().1.is_empty() {
        assert!(Instant::now() < last, "no key came");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_text_in_parts_reaches_the_device_in_its_order_and_its_end_is_told() {
    let oso = looked();
    let count = PART_KEYS + 3;
    let keys = types(&oso, 1, count);
    let how = TextOver::All;
    assert_eq!(oso.told(), Told::TextOver { look: 1, how });
    assert_eq!(oso.did(count), keys);
}

#[test]
fn a_text_for_a_look_there_is_not_types_nothing() {
    let oso = looked();
    types(&oso, 2, 3);
    let how = TextOver::NoFocus;
    assert_eq!(oso.told(), Told::TextOver { look: 2, how });
    assert_eq!(oso.did(0), []);
}

#[test]
fn whatever_the_person_does_ends_a_text_and_nothing_of_it_comes_after() {
    let touch = |oso: &Oso| oso.touch(Finger::Down, 1);
    let key = |oso: &Oso| oso.key(5);
    let search = |oso: &Oso| oso.channel.ask(Asked::Elements { search: 1 }).unwrap();
    let stop = |person| {
        move |oso: &Oso| {
            let asked = Asked::StopTyping { look: 1, person };
            oso.channel.ask(asked).unwrap();
        }
    };
    let (stops, leaves) = (stop(true), stop(false));
    let ends: [&dyn Fn(&Oso); 5] = [&touch, &key, &search, &stops, &leaves];
    for (at, end) in ends.into_iter().enumerate() {
        let oso = looked();
        let keys = types(&oso, 1, MAX_KEYS);
        begins(&oso);
        end(&oso);
        let how = TextOver::Partly;
        let over = Told::TextOver { look: 1, how };
        while oso.told() != over {}
        let did = oso.did(1);
        let typed = did
            .iter()
            .zip(&keys)
            .take_while(|(did, key)| did == key)
            .count();
        assert!(typed < MAX_KEYS, "{at}");
        // What is left is the person's alone: the touch and that finger's end, or the key.
        let left = [2, 1, 0, 0, 0][at];
        assert!(did.len() - typed <= left, "{at}: {did:?}");
    }
}

#[test]
fn a_text_ends_with_its_channel() {
    let oso = looked();
    types(&oso, 1, MAX_KEYS);
    begins(&oso);
    assert!(oso.did(1).len() < MAX_KEYS);
}
