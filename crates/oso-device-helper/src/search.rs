//! Finding what can be pressed on a device's screen (ADR 0357, step 5), or, in [`names()`], what is
//! on it (step 7), with a text for a field of that ([`types`], step 8): down from the app in front, then point by point, then a second look at each thing
//! found.
//!
//! Must not depend on: how the device is asked, which way round it lies, or what is said to oso. A
//! [`Service`] answers one question at a time, in points of the screen as a person sees it.
//!
//! - A search asks for places and kinds, never for words: only [`names()`] does, and [`types`] of the keys
//!   of the device's keyboard.
//! - The points find what the way down does not, such as a part that another process draws. They are
//!   [`APART`], so nothing that wide and high is missed, and every second row and column comes
//!   first: a search cut short is coarse everywhere, and not blind at the bottom.
//! - What went, or moved, by the second look says that the screen moves: then all is searched once
//!   more, in the time that is left. What is covered in its middle is left out.
//! - An app that says nothing yet is waited for, up to [`FIRST`]. The other limits begin with its
//!   first word.
//! - The time is the service's own, so that tests need none.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use oso_device::message::{Kind, MAX_PLACES, Place, Point};

mod keyboard;
mod names;
mod typing;

pub use names::{Kept, Names, Says, names, still_named};
pub use typing::{Hand, Stops, types};

/// How long the app in front may take to say its first word: the first question to an app can take
/// longer than all those after it. The whole ends then too.
const FIRST: Duration = Duration::from_secs(4);
/// How long the whole may take from there on. The way down and the points have two thirds of it.
const WHOLE: Duration = Duration::from_millis(1500);
/// How long the look before a tap may take.
const LOOKS: Duration = Duration::from_millis(500);

/// How long a rest goes on before it is looked whether it is still wanted.
const SLICE: Duration = Duration::from_millis(10);

/// The most elements asked on the way down, and how deep it goes.
const ELEMENTS: usize = 500;
const DEEP: usize = 80;

/// How far apart the points are, in points of the screen.
const APART: f64 = 32.0;
/// What is less wide or high than this has no letter.
const SMALL: f64 = 4.0;
/// What is further than this from where it was has moved.
const MOVED: f64 = 4.0;

/// Which element, for as long as the service that gave it lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id {
    pub process: i32,
    pub object: u64,
}

/// A place in points of the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What the service says of an element.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub frame: Frame,
    /// Its kind and the finer kind, by the framework's own numbers: [`role`] and [`subrole`].
    pub role: u64,
    pub subrole: u64,
    /// Bits, as `UIAccessibilityTraits` has them: [`traits`].
    pub traits: u64,
    pub enabled: bool,
    /// Another process draws what is in it.
    pub remote: bool,
    pub children: Vec<Id>,
}

/// The kinds that matter here.
pub mod role {
    pub const BUTTON: u64 = 2;
    pub const CHECK_BOX: u64 = 3;
    pub const LINK: u64 = 8;
    pub const RADIO_BUTTON: u64 = 9;
    pub const SLIDER: u64 = 13;
    pub const TEXT_FIELD: u64 = 15;
    pub const TEXT_AREA: u64 = 17;
    pub const POP_UP_BUTTON: u64 = 19;
}

/// The finer kinds that matter here.
pub mod subrole {
    pub const SEARCH_FIELD: u64 = 1;
    pub const TAB_BUTTON: u64 = 2;
    pub const SWITCH: u64 = 3;
    pub const SECURE_TEXT_FIELD: u64 = 5;
}

/// The traits that matter here.
pub mod traits {
    pub const BUTTON: u64 = 1;
    pub const LINK: u64 = 1 << 1;
    pub const PICTURE: u64 = 1 << 2;
    pub const CHOSEN: u64 = 1 << 3;
    pub const KEYBOARD_KEY: u64 = 1 << 5;
    pub const TEXT: u64 = 1 << 6;
    pub const NOT_ENABLED: u64 = 1 << 8;
    /// What is typed goes there.
    pub const FOCUSED: u64 = 1 << 21;
}

/// Why a question has no answer. Nothing more is asked after one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// It did not answer in time, or what it said is none.
    Silent,
    /// It still owes the answer to a question of before.
    Busy,
    /// Nobody wants the answer any more.
    Stopped,
}

/// Until when an answer is waited for, and whether anybody still wants it.
#[derive(Clone, Copy)]
pub struct Wait<'a> {
    pub until: Instant,
    pub stopped: &'a dyn Fn() -> bool,
}

/// Who knows what is on a device's screen.
pub trait Service: Send {
    /// The screen's width and height.
    fn size(&self) -> (f64, f64);

    /// The time by which its answers are waited for.
    fn now(&self) -> Instant {
        Instant::now()
    }

    /// The app in front, if there is one.
    fn front(&mut self, wait: Wait<'_>) -> Result<Option<Id>, Fault>;

    /// What it says of `id`, or `None` if that is no more.
    fn element(&mut self, id: Id, wait: Wait<'_>) -> Result<Option<Element>, Fault>;

    /// What it says of `id` in words: its name, and its value too if `value`. Nothing if that is no
    /// more.
    fn says(&mut self, id: Id, value: bool, wait: Wait<'_>) -> Result<Says, Fault>;

    /// Waits until it owes no answer, up to `until`.
    fn settles(&mut self, _until: Instant) {}

    /// Lets this time go by, or less once `stopped`.
    fn rests(&mut self, time: Duration, stopped: &dyn Fn() -> bool) {
        let until = Instant::now() + time;
        while !stopped() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            std::thread::sleep(left.min(SLICE));
        }
    }

    /// What is on top at this point, if anything.
    fn at(&mut self, x: f64, y: f64, wait: Wait<'_>) -> Result<Option<Id>, Fault>;
}

/// What a search found.
#[derive(Default)]
pub struct Found {
    /// From the top to the bottom, and from left to right.
    things: Vec<Thing>,
    seen: HashMap<Id, Seen>,
    /// The whole screen was searched, and each thing had its second look.
    pub whole: bool,
    /// Something moved, and is not among the places.
    pub moved: bool,
}

/// Something that was looked for.
struct Thing {
    id: Id,
    kind: Kind,
    chosen: bool,
    disabled: bool,
    /// All of it, and what is on the screen of it.
    frame: Frame,
    shown: Frame,
    place: Place,
}

/// What is looked for.
#[derive(Clone, Copy)]
struct Wants {
    /// What an element is, if it is looked for.
    kind: fn(&Element) -> Option<Kind>,
    /// Of two at one place the first is enough.
    one_a_place: bool,
}

/// What can be pressed.
const PRESSED: Wants = Wants {
    kind: |element| element.presses().then(|| element.kind()),
    one_a_place: true,
};

/// An element that was asked.
struct Seen {
    frame: Frame,
    role: u64,
    /// In which it is, if the way down found it.
    parent: Option<Id>,
}

impl Frame {
    fn is_near(self, other: Self, by: f64) -> bool {
        let sides = [
            (self.x, other.x),
            (self.y, other.y),
            (self.x + self.width, other.x + other.width),
            (self.y + self.height, other.y + other.height),
        ];
        sides.iter().all(|(one, two)| (one - two).abs() <= by)
    }

    fn has(self, (x, y): (f64, f64)) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    fn middle(self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// What of it is on a screen of this size, if that is not too small.
    fn on(self, (width, height): (f64, f64)) -> Option<Self> {
        let all = [self.x, self.y, self.width, self.height];
        if !all.into_iter().all(f64::is_finite) {
            return None;
        }
        let (x, y) = (self.x.max(0.0), self.y.max(0.0));
        let shown = Self {
            x,
            y,
            width: (self.x + self.width).min(width) - x,
            height: (self.y + self.height).min(height) - y,
        };
        (shown.width >= SMALL && shown.height >= SMALL).then_some(shown)
    }

    /// As parts of a screen of this size.
    fn place(self, (width, height): (f64, f64), field: bool) -> Option<Place> {
        let from = point(self.x / width, self.y / height);
        let to = point(
            (self.x + self.width) / width,
            (self.y + self.height) / height,
        );
        Place::new(from, to, field)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the cast from a float keeps to the bounds"
)]
fn point(x: f64, y: f64) -> Point {
    let part = |at: f64| (at * f64::from(u16::MAX)).round() as u16;
    Point {
        x: part(x),
        y: part(y),
    }
}

impl Element {
    /// Whether it can be pressed or typed in.
    fn presses(&self) -> bool {
        let has = |bits: u64| self.traits & bits != 0;
        if !self.enabled
            || self.remote
            || self.role == role::SLIDER
            || has(traits::NOT_ENABLED | traits::KEYBOARD_KEY)
        {
            return false;
        }
        if matches!(self.role, role::TEXT_FIELD | role::TEXT_AREA)
            || matches!(
                self.subrole,
                subrole::SEARCH_FIELD | subrole::SECURE_TEXT_FIELD
            )
        {
            return true;
        }
        matches!(
            self.role,
            role::BUTTON | role::CHECK_BOX | role::LINK | role::RADIO_BUTTON | role::POP_UP_BUTTON
        ) || matches!(self.subrole, subrole::TAB_BUTTON | subrole::SWITCH)
            || has(traits::BUTTON | traits::LINK)
    }
}

impl Found {
    /// Where the things are.
    pub fn places(&self) -> Vec<Place> {
        self.things.iter().map(|thing| thing.place).collect()
    }

    /// The things, from the top to the bottom, which are not in it any more.
    fn take_sorted(&mut self) -> Vec<Thing> {
        let mut things = std::mem::take(&mut self.things);
        things.sort_by_key(|thing| (thing.place.corner().y, thing.place.corner().x));
        things
    }

    /// Whether `id` is the thing, or in it.
    fn is_in(&self, mut id: Id, thing: &Thing) -> bool {
        loop {
            if id == thing.id {
                return true;
            }
            // Each parent was seen before what is in it, so this ends.
            match self.seen.get(&id).and_then(|seen| seen.parent) {
                Some(parent) => id = parent,
                None => return false,
            }
        }
    }
}

/// Finds what can be pressed, in [`WHOLE`] at most once the app in front said a first word, and in
/// [`FIRST`] at most with that, until `stopped`.
///
/// # Errors
///
/// If the service did not answer before anything was found for sure, or it was stopped.
pub fn search(service: &mut dyn Service, stopped: &dyn Fn() -> bool) -> Result<Found, Fault> {
    let last = first_word(service, stopped)?;
    let start = service.now();
    let until = last.min(start + WHOLE);
    let finds = |from: Instant| from + (until - from) * 2 / 3;
    let first = round(service, finds(start), Wait { until, stopped })?;
    let now = service.now();
    if !first.moved || now >= until {
        return Ok(first);
    }
    match round(service, finds(now), Wait { until, stopped }) {
        Ok(again) if again.whole || !again.things.is_empty() => Ok(again),
        Err(Fault::Stopped) => Err(Fault::Stopped),
        _ => Ok(first),
    }
}

/// Waits for the first word of the app in front. When the whole ends at the latest.
fn first_word(service: &mut dyn Service, stopped: &dyn Fn() -> bool) -> Result<Instant, Fault> {
    let until = service.now() + FIRST;
    let wait = Wait { until, stopped };
    if let Some(app) = service.front(wait)? {
        service.element(app, wait)?;
    }
    Ok(until)
}

/// Whether the thing `at` this place of `found` is where it was, with nothing over it.
///
/// # Errors
///
/// If the service did not answer in [`LOOKS`], or it was stopped.
pub fn still(
    service: &mut dyn Service,
    found: &Found,
    at: u16,
    stopped: &dyn Fn() -> bool,
) -> Result<bool, Fault> {
    let Some(thing) = found.things.get(usize::from(at)) else {
        return Ok(false);
    };
    let until = service.now() + LOOKS;
    let look = look_again(service, found, thing, Wait { until, stopped })?;
    Ok(look == Look::There)
}

/// One time through the whole. Nothing new is looked for after `finds`.
fn round(service: &mut dyn Service, finds: Instant, wait: Wait<'_>) -> Result<Found, Fault> {
    let mut found = Found::default();
    let all = walk(service, &mut found, PRESSED, finds, wait)?
        && points(service, &mut found, PRESSED, finds, wait)?;
    found.whole = all;
    let things = found.take_sorted();
    let mut there = Vec::new();
    for thing in things {
        if service.now() >= wait.until {
            found.whole = false;
            break;
        }
        match look_again(service, &found, &thing, wait) {
            Ok(Look::There) => there.push(thing),
            Ok(Look::Moved) => found.moved = true,
            Ok(Look::Covered) => {}
            Err(Fault::Silent) if !there.is_empty() => {
                found.whole = false;
                break;
            }
            Err(fault) => return Err(fault),
        }
    }
    found.things = there;
    Ok(found)
}

/// Down from the app in front. Whether there was the time for it: past [`ELEMENTS`] and [`DEEP`] the
/// points go on.
fn walk(
    service: &mut dyn Service,
    found: &mut Found,
    wants: Wants,
    finds: Instant,
    wait: Wait<'_>,
) -> Result<bool, Fault> {
    let front = service.front(wait)?;
    let mut waits: Vec<_> = front.map(|id| (id, None, 0)).into_iter().collect();
    while let Some((id, parent, deep)) = waits.pop() {
        if found.seen.len() >= ELEMENTS {
            return Ok(true);
        }
        if found.seen.contains_key(&id) {
            continue;
        }
        if service.now() >= finds {
            return Ok(false);
        }
        let Some(element) = service.element(id, wait)? else {
            continue;
        };
        if deep < DEEP {
            let children = element.children.iter().rev();
            waits.extend(children.map(|&child| (child, Some(id), deep + 1)));
        }
        note(found, wants, id, parent, &element, service.size());
    }
    Ok(true)
}

/// Point by point. Whether all were asked.
fn points(
    service: &mut dyn Service,
    found: &mut Found,
    wants: Wants,
    finds: Instant,
    wait: Wait<'_>,
) -> Result<bool, Fault> {
    let size = service.size();
    let (columns, rows) = (stops(size.0), stops(size.1));
    let all = || {
        (rows.iter().enumerate())
            .flat_map(|(row, y)| (columns.iter().enumerate()).map(move |(at, x)| (row, at, *x, *y)))
    };
    let coarse = |row: usize, column: usize| row.is_multiple_of(2) && column.is_multiple_of(2);
    let first = all().filter(|&(row, at, ..)| coarse(row, at));
    let then = all().filter(|&(row, at, ..)| !coarse(row, at));
    for (_, _, x, y) in first.chain(then) {
        // What is of no kind may hold others.
        let there = |thing: &Thing| thing.kind != Kind::Other && thing.shown.has((x, y));
        if found.things.iter().any(there) {
            continue;
        }
        if service.now() >= finds {
            return Ok(false);
        }
        let Some(id) = service.at(x, y, wait)? else {
            continue;
        };
        if !found.seen.contains_key(&id)
            && let Some(element) = service.element(id, wait)?
        {
            note(found, wants, id, None, &element, size);
        }
    }
    Ok(true)
}

/// Where the points are on a side of this length.
fn stops(side: f64) -> Vec<f64> {
    let mut stops = Vec::new();
    let mut from = 0.0;
    while from < side {
        stops.push((from + APART / 2.0).min(side - 1.0));
        from += APART;
    }
    stops
}

/// Keeps the element, and as a thing if it is looked for.
fn note(
    found: &mut Found,
    wants: Wants,
    id: Id,
    parent: Option<Id>,
    element: &Element,
    size: (f64, f64),
) {
    let (frame, role) = (element.frame, element.role);
    found.seen.insert(
        id,
        Seen {
            frame,
            role,
            parent,
        },
    );
    let Some((kind, shown)) = (wants.kind)(element).zip(frame.on(size)) else {
        return;
    };
    let same = |thing: &Thing| thing.shown.is_near(shown, 0.5);
    if found.things.len() >= MAX_PLACES || (wants.one_a_place && found.things.iter().any(same)) {
        return;
    }
    if let Some(place) = shown.place(size, kind.is_field()) {
        found.things.push(Thing {
            id,
            kind,
            chosen: element.traits & traits::CHOSEN != 0,
            disabled: element.is_disabled(),
            frame,
            shown,
            place,
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    There,
    Moved,
    Covered,
}

/// Whether the thing is where it was, and its middle gives it or something in it.
fn look_again(
    service: &mut dyn Service,
    found: &Found,
    thing: &Thing,
    wait: Wait<'_>,
) -> Result<Look, Fault> {
    let now = service.element(thing.id, wait)?;
    if !now.is_some_and(|now| now.frame.is_near(thing.frame, MOVED)) {
        return Ok(Look::Moved);
    }
    let (x, y) = thing.shown.middle();
    let Some(top) = service.at(x, y, wait)? else {
        return Ok(Look::Covered);
    };
    if found.is_in(top, thing) {
        return Ok(Look::There);
    }
    if found.seen.contains_key(&top) {
        return Ok(Look::Covered);
    }
    // The service may give what it gave before by another number: then its place and kind tell.
    let same = service.element(top, wait)?.is_some_and(|top| {
        found.seen.iter().any(|(&id, seen)| {
            seen.role == top.role && seen.frame.is_near(top.frame, MOVED) && found.is_in(id, thing)
        })
    });
    Ok(if same { Look::There } else { Look::Covered })
}

#[cfg(test)]
mod tests;
