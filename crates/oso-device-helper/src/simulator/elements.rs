//! Asking a simulator what is on its screen (ADR 0357, steps 5 and 7): its service for
//! accessibility, and the questions and answers, which are archived objects of a second private
//! framework.
//!
//! Must not depend on: how the service's connection is got, what is looked for, or what oso is told.
//!
//! - The framework is a part of macOS, loaded from the system's own place, and only for the first
//!   search. As with the simulator's calls, each class and call is looked up by name and type first.
//! - A search asks for places and kinds only. A look of an agent's asks for names too, and for a value
//!   where [`names`](crate::search::names()) says so, which is never a password field.
//! - An answer is not trusted: one over [`LARGEST`] is refused unread, and the others are unarchived
//!   in Apple's secure way for their one class. Values of another class than expected are none. An
//!   exception ends the search alone.
//! - The service answers one question at a time, in their order. A question cannot be taken back, so
//!   while one waits for its answer nothing else is asked.
//! - Places come as a person sees them. A point is asked as on the screen upright.

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{exception, msg_send, sel};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSKeyedArchiver, NSKeyedUnarchiver, NSNumber, NSPoint, NSString,
    NSValue,
};
use oso_platform::library::Library;

use super::calls::{class_object, items, knows};
use super::xpc::{Answer, Connection, Object, Xpc};
use crate::search::{Element, Fault, Frame, Id, Says, Service, Wait};
use crate::turn::Turn;

/// The simulator's service for accessibility.
pub(super) const SERVICE: &str = "com.apple.CoreSimulator.accessibility";

const FRAMEWORK: &str = "/System/Library/PrivateFrameworks/AccessibilityPlatformTranslation.framework/AccessibilityPlatformTranslation";

/// The most bytes of an answer.
const LARGEST: usize = 1 << 20;
/// How long an answer is waited for before it is looked whether anybody still wants it.
const SLICE: Duration = Duration::from_millis(20);

/// The kinds of question.
const FRONT: u64 = 4;
const ATTRIBUTES: u64 = 5;
const AT: u64 = 6;

/// What is asked of an element.
const CHILDREN: i32 = 8;
const FRAME: i32 = 21;
const ENABLED: i32 = 27;
const ROLE: i32 = 45;
const SUBROLE: i32 = 51;
const REMOTE: i32 = 66;
const TRAITS: i32 = 77;
const ALL: [i32; 7] = [CHILDREN, FRAME, ENABLED, ROLE, SUBROLE, REMOTE, TRAITS];

/// The name a screen reader says, which a real simulator gave for this number alone, never with a
/// value in it, and the numbers of the value (tried on 2026-12-29).
const NAME: i32 = 33;
const VALUES: [i32; 3] = [53, 54, 64];

/// The most UTF-16 units that are read of a name, of which far less is told, and of a value.
const LONGEST_NAME: usize = 4096;
const LONGEST_VALUE: usize = 1 << 16;

/// The device's own display.
const OWN: i32 = 0;

/// How a device's screen lies: its size in points while it is upright, and how it is turned.
#[derive(Debug, Clone, Copy)]
pub(super) struct Lies {
    pub(super) upright: (f64, f64),
    pub(super) turn: Turn,
}

impl Lies {
    /// `None` if `device`, a `SimDevice` whose picture has `size` pixels upright, does not say it.
    pub(super) fn of(device: &AnyObject, size: (usize, usize), turn: Turn) -> Option<Self> {
        knows(device, "", sel!(deviceType), "@@:").ok()?;
        // SAFETY: the object has this call with this type, as just seen.
        let kind: Option<Object> = unsafe { msg_send![device, deviceType] };
        let kind = kind?;
        knows(&kind, "", sel!(mainScreenScale), "f@:").ok()?;
        // SAFETY: as above.
        let scale: f32 = unsafe { msg_send![&*kind, mainScreenScale] };
        let ((width, height), scale) = (size, f64::from(scale));
        #[expect(clippy::cast_precision_loss, reason = "a screen has few pixels a side")]
        let upright = (width as f64 / scale, height as f64 / scale);
        let is = scale >= 1.0 && upright.0 >= 1.0 && upright.1 >= 1.0;
        is.then_some(Self { upright, turn })
    }
}

/// The way to the service, kept from the first search on.
pub(super) struct Reach {
    xpc: Arc<Xpc>,
    classes: Classes,
    queue: DispatchRetained<DispatchQueue>,
    open: Option<Open>,
    /// How many questions have no answer yet.
    owed: Arc<AtomicUsize>,
}

/// A connection, and whether the other end went.
#[derive(Clone)]
struct Open(Arc<Connection>, Arc<AtomicBool>);

/// The framework's classes, whose calls were looked up.
#[derive(Clone, Copy)]
struct Classes {
    request: &'static AnyClass,
    response: &'static AnyClass,
    element: &'static AnyClass,
}

impl Classes {
    fn load() -> Option<Self> {
        Library::open(Path::new(FRAMEWORK)).ok()?;
        let classes = Self {
            request: AnyClass::get(c"AXPTranslatorRequest")?,
            response: AnyClass::get(c"AXPTranslatorResponse")?,
            element: AnyClass::get(c"AXPTranslationObject")?,
        };
        let element = new(classes.element)?;
        let of = class_object(classes.request);
        knows(of, "", sel!(requestWithTranslation:), "@@:@").ok()?;
        for (object, name, types) in [
            (&element, sel!(pid), "i@:"),
            (&element, sel!(objectID), "Q@:"),
            (&new(classes.request)?, sel!(setRequestType:), "v@:Q"),
            (&new(classes.request)?, sel!(setParameters:), "v@:@"),
            (&new(classes.response)?, sel!(resultData), "@@:"),
        ] {
            knows(object, "", name, types).ok()?;
        }
        Some(classes)
    }
}

/// An object of `class` with nothing in it.
fn new(class: &AnyClass) -> Option<Object> {
    // SAFETY: every class of `NSObject`'s has this call, with this type.
    unsafe { msg_send![class, new] }
}

impl Reach {
    /// `None` if this Mac has not what it takes.
    pub(super) fn new() -> Option<Self> {
        // Nothing in here is used again after an exception.
        let classes = exception::catch(AssertUnwindSafe(|| autoreleasepool(|_| Classes::load())));
        Some(Self {
            xpc: Arc::new(Xpc::load()?),
            classes: classes.ok()??,
            queue: DispatchQueue::new("dev.oso.device-helper.elements", None),
            open: None,
            owed: Arc::default(),
        })
    }

    /// The service of a device that `lies` so, over the connection there is, or one that `connect`
    /// gives. `None` if it cannot be reached.
    pub(super) fn service(
        &mut self,
        lies: Lies,
        connect: impl FnOnce(&Xpc) -> Option<Object>,
    ) -> Option<Box<dyn Service>> {
        let is_open = |open: &Open| !open.1.load(Ordering::Acquire);
        if !self.open.as_ref().is_some_and(is_open) {
            let lost = Arc::new(AtomicBool::new(false));
            let its = Arc::clone(&lost);
            let object = connect(&self.xpc)?;
            let connection =
                Connection::open(Arc::clone(&self.xpc), object, &self.queue, move || {
                    its.store(true, Ordering::Release);
                });
            self.open = Some(Open(Arc::new(connection), lost));
        }
        Some(Box::new(Asking {
            xpc: Arc::clone(&self.xpc),
            classes: self.classes,
            queue: self.queue.clone(),
            open: self.open.clone()?,
            owed: Arc::clone(&self.owed),
            lies,
            known: HashMap::new(),
        }))
    }
}

/// One search's questions.
struct Asking {
    xpc: Arc<Xpc>,
    classes: Classes,
    queue: DispatchRetained<DispatchQueue>,
    open: Open,
    owed: Arc<AtomicUsize>,
    lies: Lies,
    /// What the service gave, by which it knows an element again.
    known: HashMap<Id, Object>,
}

// SAFETY: what may not cross threads by itself are the framework's objects in `known`. They only
// hold what they were unarchived from, belong to no thread, and are this value's alone: it is made
// with none, and goes once to the thread that asks, which also drops it.
unsafe impl Send for Asking {}

impl Asking {
    /// What the service says to a question of this `kind`, about `element` or about none.
    fn ask(
        &self,
        kind: u64,
        element: Option<&AnyObject>,
        parameters: &NSDictionary<NSString, AnyObject>,
        wait: Wait<'_>,
    ) -> Result<Option<Object>, Fault> {
        if (wait.stopped)() {
            return Err(Fault::Stopped);
        }
        if self.owed.load(Ordering::Acquire) > 0 {
            return Err(Fault::Busy);
        }
        let question = self
            .question(kind, element, parameters)
            .ok_or(Fault::Silent)?;
        let answer = self.answer(&question, wait)?;
        self.read(&answer).ok_or(Fault::Silent)
    }

    /// The question, archived.
    fn question(
        &self,
        kind: u64,
        element: Option<&AnyObject>,
        parameters: &NSDictionary<NSString, AnyObject>,
    ) -> Option<Vec<u8>> {
        let none = match element {
            Some(_) => None,
            None => Some(new(self.classes.element)?),
        };
        let element = element.or(none.as_deref())?;
        // SAFETY: `Classes::load` made sure of these calls and their types: an element, a number and
        // a dictionary. The request keeps a count of what it gets.
        let request: Object = unsafe {
            let request: Option<Object> =
                msg_send![self.classes.request, requestWithTranslation: element];
            let request = request?;
            let () = msg_send![&*request, setRequestType: kind];
            let () = msg_send![&*request, setParameters: parameters];
            request
        };
        // SAFETY: the object is of a class that is made to be archived so.
        let data = unsafe {
            NSKeyedArchiver::archivedDataWithRootObject_requiringSecureCoding_error(&request, true)
        };
        Some(data.ok()?.to_vec())
    }

    /// The archived answer to an archived `question`.
    fn answer(&self, question: &[u8], wait: Wait<'_>) -> Result<Vec<u8>, Fault> {
        let message = (self.xpc.message().zip(self.xpc.message())).map(|(outer, inner)| {
            outer
                .text(CLASS, c"AXPTranslatorRequest")
                .with(PAYLOAD, &inner.data(c"translatorRequest", question))
        });
        let message = message.ok_or(Fault::Silent)?;
        let (say, said) = mpsc::channel();
        let owed = Arc::clone(&self.owed);
        owed.fetch_add(1, Ordering::AcqRel);
        self.open.0.ask(&message, &self.queue, move |answer| {
            // XPC calls this once, also when the other end went.
            owed.fetch_sub(1, Ordering::AcqRel);
            let _ = say.send(answer.and_then(|answer| bytes(&answer)));
        });
        loop {
            let left = wait.until.saturating_duration_since(Instant::now());
            match said.recv_timeout(left.min(SLICE)) {
                Ok(answer) => return answer.ok_or(Fault::Silent),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Fault::Silent),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if (wait.stopped)() {
                        return Err(Fault::Stopped);
                    }
                    if left.is_zero() {
                        return Err(Fault::Silent);
                    }
                }
            }
        }
    }

    /// What is in an archived answer; `None` if it is none.
    fn read(&self, answer: &[u8]) -> Option<Option<Object>> {
        let data = NSData::with_bytes(answer);
        // SAFETY: the class is one that is made to be unarchived so, and what it takes in it is what
        // it allows itself.
        let response = unsafe {
            NSKeyedUnarchiver::unarchivedObjectOfClass_fromData_error(self.classes.response, &data)
        };
        let response = response.ok()?;
        // SAFETY: `Classes::load` made sure of this call and its type, and the object is of that
        // class, as the unarchiver was asked for it.
        Some(unsafe { msg_send![&*response, resultData] })
    }

    /// Keeps `object`, if it is an element, and gives how it is known.
    fn keep(&mut self, object: Object) -> Option<Id> {
        // SAFETY: every object has this call of `NSObject`'s, with this type.
        let is: Bool = unsafe { msg_send![&*object, isKindOfClass: self.classes.element] };
        if !is.as_bool() {
            return None;
        }
        // SAFETY: it is of this class, as just seen, and `Classes::load` made sure of both calls.
        let id = unsafe {
            Id {
                process: msg_send![&*object, pid],
                object: msg_send![&*object, objectID],
            }
        };
        self.known.insert(id, object);
        Some(id)
    }

    /// The element of `dictionary`, whose keys are the numbers of what was asked.
    fn element_of(&mut self, dictionary: &NSDictionary) -> Element {
        let value = |of: i32| dictionary.objectForKey(&NSNumber::new_i32(of));
        let number = |of: i32| {
            (value(of).and_then(|value| value.downcast::<NSNumber>().ok()))
                .map(|number| number.unsignedLongLongValue())
        };
        let rectangle = (value(FRAME).and_then(|value| value.downcast::<NSValue>().ok()))
            .and_then(|value| value.get_rect());
        // One that says no place has none, which no letter is put on.
        let frame = rectangle.map_or([f64::NAN; 4], |its| {
            [its.origin.x, its.origin.y, its.size.width, its.size.height]
        });
        let [x, y, width, height] = frame;
        let children = items(value(CHILDREN));
        Element {
            frame: Frame {
                x,
                y,
                width,
                height,
            },
            role: number(ROLE).unwrap_or(0),
            subrole: number(SUBROLE).unwrap_or(0),
            traits: number(TRAITS).unwrap_or(0),
            enabled: number(ENABLED) != Some(0),
            remote: number(REMOTE).is_some_and(|is| is != 0),
            children: (children.into_iter())
                .filter_map(|child| self.keep(child))
                .collect(),
        }
    }
}

/// What a name or a value is in words, which may be of any class, and whether it goes on after `most`
/// UTF-16 units.
fn words(value: &AnyObject, most: usize) -> Option<(String, bool)> {
    if let Some(number) = value.downcast_ref::<NSNumber>() {
        return Some((number.as_i64().to_string(), false));
    }
    let text = value.downcast_ref::<NSString>()?;
    let len = text.len_utf16();
    // Unit by unit: a half pair of units makes the whole no UTF-8.
    let units = (0..len.min(most)).map(|at| text.characterAtIndex(at));
    let chars = char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER));
    Some((chars.collect(), len > most))
}

const CLASS: &std::ffi::CStr = c"SimAccessibility_PayloadClassName";
const PAYLOAD: &std::ffi::CStr = c"SimAccessibility_Payload";

/// The archived object in an answer, if it is one of the right class and not too large.
fn bytes(answer: &Answer<'_>) -> Option<Vec<u8>> {
    if answer.text(CLASS)? != c"AXPTranslatorResponse" {
        return None;
    }
    let payload = answer.part(PAYLOAD)?;
    let data = payload.data(c"translatorResponse")?;
    (data.len() <= LARGEST).then(|| data.to_vec())
}

fn parameters(all: &[(&str, &AnyObject)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let names: Vec<_> = (all.iter())
        .map(|(name, _)| NSString::from_str(name))
        .collect();
    let names: Vec<&NSString> = names.iter().map(|name| &**name).collect();
    let values: Vec<_> = all.iter().map(|(_, value)| *value).collect();
    NSDictionary::from_slices(&names, &values)
}

/// `asks`, with what it leaves to the pool, and an exception as no answer.
fn safely<T>(asks: impl FnOnce() -> Result<T, Fault>) -> Result<T, Fault> {
    // What it may leave half done is only in the search that ends by it.
    exception::catch(AssertUnwindSafe(|| autoreleasepool(|_| asks()))).unwrap_or(Err(Fault::Silent))
}

impl Service for Asking {
    fn size(&self) -> (f64, f64) {
        let (width, height) = self.lies.upright;
        match self.lies.turn {
            Turn::None | Turn::Half => (width, height),
            Turn::Left | Turn::Right => (height, width),
        }
    }

    fn front(&mut self, wait: Wait<'_>) -> Result<Option<Id>, Fault> {
        safely(|| {
            let display = parameters(&[("displayId", &NSNumber::new_i32(OWN))]);
            let front = self.ask(FRONT, None, &display, wait)?;
            Ok(front.and_then(|front| self.keep(front)))
        })
    }

    fn element(&mut self, id: Id, wait: Wait<'_>) -> Result<Option<Element>, Fault> {
        safely(|| {
            let Some(element) = self.known.get(&id).cloned() else {
                return Ok(None);
            };
            let all = NSArray::from_retained_slice(&ALL.map(NSNumber::new_i32));
            let all = parameters(&[("attributes", &all)]);
            let said = self.ask(ATTRIBUTES, Some(&element), &all, wait)?;
            // Without a dictionary there is no such element any more.
            let said = said.and_then(|said| said.downcast::<NSDictionary>().ok());
            Ok(said.map(|said| self.element_of(&said)))
        })
    }

    fn says(&mut self, id: Id, value: bool, wait: Wait<'_>) -> Result<Says, Fault> {
        safely(|| {
            let Some(element) = self.known.get(&id).cloned() else {
                return Ok(Says::default());
            };
            let values = if value { &VALUES[..] } else { &[] };
            let numbers = [NAME].iter().chain(values).copied();
            let numbers: Vec<_> = numbers.map(NSNumber::new_i32).collect();
            let all = parameters(&[("attributes", &NSArray::from_retained_slice(&numbers))]);
            let said = self.ask(ATTRIBUTES, Some(&element), &all, wait)?;
            let said = said.and_then(|said| said.downcast::<NSDictionary>().ok());
            let of = |number: i32, most: usize| {
                let value = said.as_ref()?.objectForKey(&NSNumber::new_i32(number))?;
                words(&value, most)
            };
            let values = values
                .iter()
                .filter_map(|&number| of(number, LONGEST_VALUE));
            let (values, cut): (_, Vec<_>) = values.unzip();
            Ok(Says {
                name: of(NAME, LONGEST_NAME).unwrap_or_default().0,
                values,
                cut: cut.contains(&true),
            })
        })
    }

    fn settles(&mut self, until: Instant) {
        while self.owed.load(Ordering::Acquire) > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn at(&mut self, x: f64, y: f64, wait: Wait<'_>) -> Result<Option<Id>, Fault> {
        safely(|| {
            let ((wide, high), (width, height)) = (self.size(), self.lies.upright);
            let (x, y) = self.lies.turn.back((x / wide, y / high));
            let point = NSValue::new(NSPoint::new(x * width, y * height));
            let display = NSNumber::new_i32(OWN);
            let at = parameters(&[("point", &point), ("displayId", &display)]);
            let top = self.ask(AT, None, &at, wait)?;
            Ok(top.and_then(|top| self.keep(top)))
        })
    }
}

#[cfg(test)]
mod tests;
