//! Typing a text of an agent's into a field its look found, right after that was tapped (ADR 0357, step
//! 8): the focus, the device's English keyboard, the keys, and the keyboard that was there before.
//!
//! Must not depend on: how a finger or a key gets to the device, who the agent is, or what is made of the
//! answer. The keys are kept by the caller, and are said nowhere.
//!
//! - No key is pressed unless the device just said that this very field has the focus: before the first
//!   key, every tenth and Return, and in a password field before each.
//! - No key is pressed unless the keyboard's own keys say that it is the English one ([`Keyboard`]). With
//!   another the globe key is held, as a person holds it, and the entry for the English one chosen. A
//!   sheet of Apple's over the keys is not pressed: then they do not tell, and nothing is typed.
//! - A tap on the globe key puts back the keyboard that was there, also after a text that stopped halfway;
//!   not once the person uses the device, or the focus has gone elsewhere.
//! - The text goes on for [`WHOLE`] at most. Everything is looked at again right before it is used, but
//!   the device can still change between a look and the key after it.

use std::time::{Duration, Instant};

use oso_device::message::{Finger, Point, TextOver, Typed};

use super::keyboard::{Globe, Keyboard};
use super::{Id, Kept, LOOKS, Service, Wait, point, traits};

/// How long after the tap the field and its keyboard are first looked at: as long as a person's key
/// waits.
const SETTLES: Duration = Duration::from_millis(300);
/// How long after the tap the field may take to get the focus.
const FOCUSES: Duration = Duration::from_secs(1);
/// How long a keyboard may take to tell what it is.
const COMES: Duration = Duration::from_secs(2);
/// How long it is left alone between two looks.
const AGAIN: Duration = Duration::from_millis(100);
/// How long the finger rests on the globe key until its menu is there, and then on the entry. Both were
/// tried on a real simulator (2026-12-30), as was the time between two keys.
const HOLDS: Duration = Duration::from_millis(1500);
const CHOOSES: Duration = Duration::from_millis(500);
const BETWEEN: Duration = Duration::from_millis(50);
/// How long all may take until the last key.
const WHOLE: Duration = Duration::from_secs(45);
/// Before how many keys the focus is looked at in a field that is not for a password.
const KEYS: usize = 10;
/// The code of Return.
const RETURN: u8 = 40;

/// The finger and the keys of who types. What it is asked `stopped` it does not do.
pub trait Hand {
    /// The finger does this at this point of the picture. One that is down comes up also when `stopped`.
    /// Whether the device took it.
    fn finger(&mut self, finger: Finger, at: Point, stopped: &dyn Fn() -> bool) -> bool;

    /// Presses the key and lets it go. Whether the device took it.
    fn key(&mut self, key: Typed, stopped: &dyn Fn() -> bool) -> bool;
}

/// Whether the typing is to stop, and why.
#[derive(Clone, Copy)]
pub struct Stops<'a> {
    /// The person uses the device: nothing more is touched.
    pub person: &'a dyn Fn() -> bool,
    /// Nobody wants the text any more.
    pub text: &'a dyn Fn() -> bool,
}

/// Types `keys` into the thing `at` of what a look `kept`, and says how it went.
pub fn types(
    service: &mut dyn Service,
    hand: &mut dyn Hand,
    (kept, at): (&Kept, u16),
    keys: &[Typed],
    stops: Stops<'_>,
) -> TextOver {
    let Some((field, password)) = kept.field(at) else {
        return TextOver::NoFocus;
    };
    let tapped = service.now();
    let stopped = || (stops.person)() || (stops.text)();
    let mut typing = Typing {
        service,
        hand,
        field,
        password,
        until: tapped + WHOLE,
    };
    typing.service.rests(SETTLES, &stopped);
    if !typing.gets_focus(tapped + FOCUSES, &stopped) {
        return typing.or_stopped(TextOver::NoFocus, &stopped);
    }
    let (english, before) = typing.switches(&stopped);
    let how = if english {
        typing.text(keys, &stopped)
    } else {
        typing.or_stopped(TextOver::NoEnglish, &stopped)
    };
    if let Some(before) = before {
        typing.puts_back(&before, stops.person);
    }
    how
}

/// The keyboard on the screen.
enum Shows {
    English,
    /// Another one, and its globe key.
    Other(Box<Keyboard>, Globe),
    /// None that tells what it is and could be changed.
    Nothing,
}

struct Typing<'a> {
    service: &'a mut dyn Service,
    hand: &'a mut dyn Hand,
    field: Id,
    password: bool,
    /// When the last key is pressed at the latest.
    until: Instant,
}

type Stopped<'a> = &'a dyn Fn() -> bool;

impl Typing<'_> {
    /// `how`, unless it only looks so as it was stopped. The question that leaves is waited for.
    fn or_stopped(&mut self, how: TextOver, stopped: Stopped<'_>) -> TextOver {
        if !stopped() {
            return how;
        }
        self.service.settles(self.service.now() + LOOKS);
        TextOver::Partly
    }

    /// Whether the field has the focus, as the device says now. One that does not say has it not.
    fn focused(&mut self, stopped: Stopped<'_>) -> bool {
        let until = self.service.now() + LOOKS;
        let field = self.service.element(self.field, Wait { until, stopped });
        matches!(field, Ok(Some(field)) if field.traits & traits::FOCUSED != 0)
    }

    fn gets_focus(&mut self, last: Instant, stopped: Stopped<'_>) -> bool {
        loop {
            if self.focused(stopped) {
                return true;
            }
            if stopped() || self.service.now() >= last {
                return false;
            }
            self.service.rests(AGAIN, stopped);
        }
    }

    /// What shows once it is settled, for [`COMES`] at most: the English keyboard, or another one with
    /// its globe key, which says the same twice and stands still. One that comes up tells only a part of
    /// its keys, and moves.
    fn keyboard(&mut self, stopped: Stopped<'_>) -> Shows {
        let last = self.service.now() + COMES;
        loop {
            if let Ok(its) = Keyboard::look(self.service, stopped) {
                if its.is_english() {
                    return Shows::English;
                }
                if let Some(globe) = its.globe()
                    && self.stands(globe, stopped)
                    && Keyboard::look(self.service, stopped).is_ok_and(|now| now.is_as(&its))
                {
                    return Shows::Other(Box::new(its), globe);
                }
            }
            if stopped() || self.service.now() >= last {
                return Shows::Nothing;
            }
            self.service.rests(AGAIN, stopped);
        }
    }

    /// Sees to it that the English keyboard shows: whether it does for sure, and the one that was there
    /// before, if that may be gone.
    fn switches(&mut self, stopped: Stopped<'_>) -> (bool, Option<Keyboard>) {
        let (first, globe) = match self.keyboard(stopped) {
            Shows::English => return (true, None),
            Shows::Nothing => return (false, None),
            Shows::Other(first, globe) => (*first, globe),
        };
        if !self.chooses_english(&first, globe, stopped) {
            return (false, None);
        }
        (self.comes_english(stopped), Some(first))
    }

    /// Whether the English keyboard comes, within [`COMES`].
    fn comes_english(&mut self, stopped: Stopped<'_>) -> bool {
        let last = self.service.now() + COMES;
        loop {
            if Keyboard::look(self.service, stopped).is_ok_and(|its| its.is_english()) {
                return true;
            }
            if stopped() || self.service.now() >= last {
                return false;
            }
            self.service.rests(AGAIN, stopped);
        }
    }

    /// Whether the globe key stands still for a moment.
    fn stands(&mut self, globe: Globe, stopped: Stopped<'_>) -> bool {
        self.service.rests(AGAIN, stopped);
        let until = self.service.now() + LOOKS;
        globe.is_there(self.service, Wait { until, stopped }) == Ok(true)
    }

    /// Holds the globe key and lets go on the menu's entry for the English keyboard. Whether that was
    /// there.
    fn chooses_english(&mut self, first: &Keyboard, globe: Globe, stopped: Stopped<'_>) -> bool {
        if !self.focused(stopped) || !self.finger(Finger::Down, globe.at, stopped) {
            return false;
        }
        self.service.rests(HOLDS, stopped);
        let entry = first.english_entry(self.service, stopped);
        let to = match entry {
            Ok(Some(to)) if self.finger(Finger::Moves, to, stopped) => Some(to),
            _ => None,
        };
        if to.is_some() {
            self.service.rests(CHOOSES, stopped);
        }
        self.finger(Finger::Up, to.unwrap_or(globe.at), stopped);
        to.is_some()
    }

    /// Presses the keys one after another, and says how that went.
    fn text(&mut self, keys: &[Typed], stopped: Stopped<'_>) -> TextOver {
        for (at, key) in keys.iter().enumerate() {
            let looks = self.password || at % KEYS == 0 || key.code() == RETURN;
            if looks && !self.focused(stopped) {
                let how = if at == 0 {
                    TextOver::NoFocus
                } else {
                    TextOver::Partly
                };
                return self.or_stopped(how, stopped);
            }
            if self.service.now() >= self.until || !self.hand.key(*key, stopped) {
                return self.or_stopped(TextOver::Partly, stopped);
            }
            self.service.rests(BETWEEN, stopped);
        }
        TextOver::All
    }

    /// Taps the globe key, unless the keyboard is the one `before` or the field lost the focus, until the
    /// person uses the device.
    fn puts_back(&mut self, before: &Keyboard, person: Stopped<'_>) {
        if person() {
            return;
        }
        self.service.settles(self.service.now() + LOOKS);
        let Ok(now) = Keyboard::look(self.service, person) else {
            return;
        };
        let Some(globe) = now.globe().filter(|_| !now.is_as(before)) else {
            return;
        };
        if self.focused(person) && self.finger(Finger::Down, globe.at, person) {
            self.finger(Finger::Up, globe.at, person);
        }
    }

    /// The finger does this at this point of the screen.
    fn finger(&mut self, finger: Finger, (x, y): (f64, f64), stopped: Stopped<'_>) -> bool {
        let (width, height) = self.service.size();
        let at = point(x / width, y / height);
        self.hand.finger(finger, at, stopped)
    }
}
