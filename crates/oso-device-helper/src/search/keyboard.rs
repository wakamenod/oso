//! The device's own keyboard, as its keys tell it (ADR 0357, step 8): whether it is the English one, where
//! its globe key is, and the entry of that key's menu that leads to the English one.
//!
//! Must not depend on: what is typed, how a finger gets to the device, or what oso is told. What the keys
//! say goes to nobody.
//!
//! - The English one has `q w e r t y`, a delete key named `delete`, and no key `ー`. A Japanese romaji
//!   keyboard has the same letters: it has the key `ー`, and on a Japanese system names its delete key in
//!   Japanese.
//! - What is not told is not the English one, nor is a keyboard whose keys were not all looked for.

use std::collections::HashSet;
use std::time::Duration;

use oso_device::message::Kind;

use super::{ELEMENTS, Fault, Found, Frame, Id, Service, Thing, Wait, Wants, points, traits, walk};

/// How long one look at the keys, or at the menu, may take.
const LOOKS: Duration = Duration::from_millis(1500);

/// The key that a Japanese keyboard alone has.
const LONG_VOWEL: &str = "ー";
/// What the English keyboard calls the key that takes a character back.
const DELETE: &str = "delete";
/// How the menu's entry for an English keyboard begins.
const ENGLISH: &str = "English";

/// What the keys that show said.
#[derive(Default)]
pub struct Keyboard {
    names: Vec<String>,
    globe: Option<Globe>,
    /// Every element that was there with it.
    seen: HashSet<Id>,
    /// All of the screen was looked at.
    whole: bool,
}

/// The key that changes the keyboard: the one whose value is a keyboard's name, the next one's.
#[derive(Clone, Copy)]
pub struct Globe {
    id: Id,
    frame: Frame,
    /// Its middle, in points of the screen.
    pub at: (f64, f64),
}

const KEYS: Wants = Wants {
    kind: |element| (element.traits & traits::KEYBOARD_KEY != 0).then_some(Kind::Button),
    one_a_place: false,
};
const OTHERS: Wants = Wants {
    kind: |element| (element.traits & traits::KEYBOARD_KEY == 0).then_some(Kind::Other),
    one_a_place: false,
};

impl Keyboard {
    /// Looks at the keys that show.
    ///
    /// # Errors
    ///
    /// If the service did not answer, or it was stopped.
    pub fn look(service: &mut dyn Service, stopped: &dyn Fn() -> bool) -> Result<Self, Fault> {
        let until = service.now() + LOOKS;
        let wait = Wait { until, stopped };
        let mut found = Found::default();
        let mut whole =
            walk(service, &mut found, KEYS, until, wait)? && found.seen.len() < ELEMENTS;
        // Another process may draw it, or be the one the way down did not get to.
        if !whole || found.things.is_empty() {
            whole = points(service, &mut found, KEYS, until, wait)?;
        }
        let mut its = Self {
            whole,
            ..Self::default()
        };
        for key in &found.things {
            let says = service.says(key.id, true, wait)?;
            if its.globe.is_none() && says.values.iter().any(|value| !value.is_empty()) {
                its.globe = Some(Globe {
                    id: key.id,
                    frame: key.frame,
                    at: key.shown.middle(),
                });
            }
            its.names.push(says.name);
        }
        its.seen = found.seen.into_keys().collect();
        Ok(its)
    }

    /// Whether it is the English one for sure.
    pub fn is_english(&self) -> bool {
        let has = |name: &str| self.names.iter().any(|its| its == name);
        self.whole
            && ["q", "w", "e", "r", "t", "y"].into_iter().all(has)
            && has(DELETE)
            && !has(LONG_VOWEL)
    }

    pub fn globe(&self) -> Option<Globe> {
        self.globe
    }

    /// Whether `other` says the same.
    pub fn is_as(&self, other: &Self) -> bool {
        self.names == other.names
    }

    /// Where the menu that came since has its entry for an English keyboard, if it has one.
    ///
    /// # Errors
    ///
    /// If the service did not answer, or it was stopped.
    pub fn english_entry(
        &self,
        service: &mut dyn Service,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Option<(f64, f64)>, Fault> {
        let until = service.now() + LOOKS;
        let wait = Wait { until, stopped };
        let mut found = Found::default();
        walk(service, &mut found, OTHERS, until, wait)?;
        let new = |its: &&Thing| !self.seen.contains(&its.id);
        for thing in found.things.iter().filter(new) {
            let name = service.says(thing.id, false, wait)?.name;
            if name.starts_with(ENGLISH) {
                return Ok(Some(thing.shown.middle()));
            }
        }
        Ok(None)
    }
}

impl Globe {
    /// Whether it is still where it was seen: a keyboard that comes up moves.
    ///
    /// # Errors
    ///
    /// If the service did not answer, or it was stopped.
    pub fn is_there(self, service: &mut dyn Service, wait: Wait<'_>) -> Result<bool, Fault> {
        let now = service.element(self.id, wait)?;
        Ok(now.is_some_and(|now| now.frame.is_near(self.frame, 0.5)))
    }
}
