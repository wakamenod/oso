//! A simulator's screen through CoreSimulator (ADR 0357, steps 2 to 5). This file and those under it are the
//! only ones in oso that call private frameworks of Apple's. Everything in it that is `unsafe` stays behind [`open`].
//!
//! Must not depend on: what is said to oso, and when; it only gives a [`Screen`].
//!
//! - The framework is loaded from the system's place for it, which only root can write, never
//!   from an Xcode. The Xcode's path only says whose devices are meant.
//! - **A private call's type is not written anywhere,** and may change with any Xcode. So each
//!   object is asked whether it has the call, and with which type, before its first use
//!   ([`knows`]). One that is not there, or is another, is [`NoScreen::Missing`] by its name.
//! - A device has several displays, for a car too. Its own is the one whose picture has the size its
//!   type says.
//! - The ports and displays are stand-ins for objects in the simulator's service: they pass calls on,
//!   and need a block to carry its type. In a debug build `objc2` refuses a call that an object's
//!   class does not have, so theirs go through [`gives`] and the types beside it in [`calls`].
//! - A turned device's picture stays upright, and what is on it lies on its side. The display says
//!   how it is turned, and `turn` sets it right.
//! - Its input service and the one for accessibility are found through the device too. [`hands`] and
//!   [`elements`] speak to them.
//! - Apple's news comes on one queue of ours, and says only that something changed.

use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{exception, ffi, msg_send, sel};
use objc2_core_foundation::{CFRetained, CGSize};
use objc2_foundation::{NSError, NSString, NSUUID};
use objc2_io_surface::{IOSurfaceLockOptions, IOSurfaceRef};
use oso_device::limits::Layout;
use oso_device::message::{Button, Finger, NoElements, Point, Typed};
use oso_platform::library::Library;

use calls::{Counts, Nothing, Register, Unregister, Untyped, class_object, gives, items, knows};
use elements::{Lies, Reach};
use hands::Hands;
use xpc::Xpc;

use crate::search::Service;
use crate::serve::{News, NoScreen, Now, Screen};
use crate::turn::{Shape, Turn};

mod calls;
mod elements;
mod hands;
mod xpc;

const FRAMEWORK: &str =
    "/Library/Developer/PrivateFrameworks/CoreSimulator.framework/CoreSimulator";

/// A display's port, by its identifier.
const DISPLAY: &str = "com.apple.framebuffer.display";

/// Four bytes a pixel: blue, green, red and alpha (`kCVPixelFormatType_32BGRA`).
const BGRA: u32 = u32::from_be_bytes(*b"BGRA");

/// How long the display of a device that is on may take to be there, and how often it is looked
/// for: a device counts as on a moment before all of it is there.
const APPEARS: Duration = Duration::from_secs(2);
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// `SimDevice`'s `state` once it is on. One that boots is not: oso asks for a picture after that.
const BOOTED: u64 = 3;

/// The screen of the device of this UDID, one of the Xcode's at `xcode`, whose news goes to
/// `news`.
pub fn open(udid: &str, xcode: &str, news: &News) -> Result<Box<dyn Screen>, NoScreen> {
    // Nothing in here is used again after an exception but `news`, which holds no state of its own.
    let opened = exception::catch(AssertUnwindSafe(|| open_it(udid, xcode, news)));
    opened.unwrap_or_else(|exception| {
        Err(NoScreen::Failed(match exception {
            Some(exception) => exception.to_string(),
            None => "an exception with no reason".into(),
        }))
    })
}

fn open_it(udid: &str, xcode: &str, news: &News) -> Result<Box<dyn Screen>, NoScreen> {
    autoreleasepool(|_| {
        let devices = devices(xcode)?;
        let device = find(&devices, udid)?.ok_or(NoScreen::Gone)?;
        let mut simulator = Simulator::new(devices, device)?;
        match simulator.now() {
            Now::Off => return Err(NoScreen::Off),
            Now::Gone => return Err(NoScreen::Gone),
            _ => simulator.ask_for_news(news)?,
        }
        Ok(Box::new(simulator) as Box<dyn Screen>)
    })
}

/// The set of the person's devices.
fn devices(xcode: &str) -> Result<Retained<AnyObject>, NoScreen> {
    if !Path::new(FRAMEWORK).exists() {
        return Err(NoScreen::Missing("CoreSimulator".into()));
    }
    Library::open(Path::new(FRAMEWORK)).map_err(|error| NoScreen::Failed(error.to_string()))?;
    let context = AnyClass::get(c"SimServiceContext")
        .ok_or_else(|| NoScreen::Missing("SimServiceContext".into()))?;
    let shared = sel!(sharedServiceContextForDeveloperDir:error:);
    knows(class_object(context), "SimServiceContext", shared, "@@:@^@")?;
    let xcode = NSString::from_str(xcode);
    // SAFETY: the class has this call with this type, as just seen: a string, and where to put an
    // error, which `error: _` gives.
    let context: Result<Retained<AnyObject>, Retained<NSError>> =
        unsafe { msg_send![context, sharedServiceContextForDeveloperDir: &*xcode, error: _] };
    let context = context.map_err(|error| failed(&error))?;
    let default = sel!(defaultDeviceSetWithError:);
    knows(&context, "SimServiceContext", default, "@@:^@")?;
    // SAFETY: as above, with only the error.
    let devices: Result<Retained<AnyObject>, Retained<NSError>> =
        unsafe { msg_send![&*context, defaultDeviceSetWithError: _] };
    let devices = devices.map_err(|error| failed(&error))?;
    knows(&devices, "SimDeviceSet", sel!(devices), "@@:")?;
    Ok(devices)
}

/// The device of this UDID in the set, if it is there.
fn find(devices: &AnyObject, udid: &str) -> Result<Option<Retained<AnyObject>>, NoScreen> {
    // SAFETY: `devices` made sure of this call and its type.
    let all: Option<Retained<AnyObject>> = unsafe { msg_send![devices, devices] };
    for device in items(all) {
        knows(&device, "SimDevice", sel!(UDID), "@@:")?;
        // SAFETY: the object has this call with this type, as just seen.
        let its: Option<Retained<AnyObject>> = unsafe { msg_send![&*device, UDID] };
        let its = its.and_then(|its| its.downcast::<NSUUID>().ok());
        if its.is_some_and(|its| its.UUIDString().to_string().eq_ignore_ascii_case(udid)) {
            return Ok(Some(device));
        }
    }
    Ok(None)
}

/// A device that is on, and its displays.
struct Simulator {
    devices: Retained<AnyObject>,
    udid: String,
    device: Retained<AnyObject>,
    displays: Vec<Retained<AnyObject>>,
    /// The width and height of its own display's picture, which stays upright.
    size: (usize, usize),
    /// How its picture is turned, as far as that is known.
    turn: Turn,
    /// What `now` saw, for the `copy` that comes right after it: asking for a surface is a question
    /// to another process.
    seen: Option<(CFRetained<IOSurfaceRef>, Turn)>,
    /// Something about a display changed since `turn` was read.
    changed: Arc<AtomicBool>,
    listening: Option<Listening>,
    /// None before the news is asked for.
    hands: Option<Hands>,
    /// None before the first search.
    reach: Option<Reach>,
}

// SAFETY: the objects are not bound to a thread: Apple's classes here guard what they hold with
// queues of their own and give their news on a queue the caller chooses. Three threads use a
// `Simulator`, never two at once. The one that makes it has it alone until `serve` takes it under
// its lock: news before that find no screen there. From then on the thread that does what oso asks
// and the news' queue use it, each under that lock, and the former takes it out under the lock to
// drop it. If the channel ended first, `serve` never takes it, and the thread that made it drops it,
// still alone. Its callbacks hold no part of it that may not cross threads, and its drop takes
// them back and waits for those under way.
unsafe impl Send for Simulator {}

/// What was asked of Apple to give news, to be taken back at the end.
struct Listening {
    queue: DispatchRetained<DispatchQueue>,
    /// By which the displays know the callbacks.
    id: Retained<NSUUID>,
    /// By which the device knows its handler.
    state: u64,
    /// Kept until the calls that could run them are over.
    _blocks: [RcBlock<dyn Fn()>; 2],
}

impl Simulator {
    fn new(devices: Retained<AnyObject>, device: Retained<AnyObject>) -> Result<Self, NoScreen> {
        for (name, types) in [
            (sel!(state), "Q@:"),
            (sel!(io), "@@:"),
            (sel!(deviceType), "@@:"),
            (sel!(registerNotificationHandlerOnQueue:handler:), "Q@:@@?"),
            (sel!(unregisterNotificationHandler:error:), "B@:Q^@"),
        ] {
            knows(&device, "SimDevice", name, types)?;
        }
        // SAFETY: the device has this call with this type, as just seen.
        let kind: Option<Retained<AnyObject>> = unsafe { msg_send![&*device, deviceType] };
        let kind = kind.ok_or_else(|| NoScreen::Missing("SimDevice.deviceType".into()))?;
        knows(
            &kind,
            "SimDeviceType",
            sel!(mainScreenSize),
            "{CGSize=dd}@:",
        )?;
        // SAFETY: as above; `CGSize` is the crate's own, of two doubles.
        let size: CGSize = unsafe { msg_send![&*kind, mainScreenSize] };
        // SAFETY: `UDID` was called on it already, with this type, as `find` made sure.
        let udid: Retained<NSUUID> = unsafe { msg_send![&*device, UDID] };
        let displays = soon(APPEARS, || {
            if state(&device) == BOOTED {
                displays(&device)
            } else {
                Err(NoScreen::Off)
            }
        })?;
        Ok(Self {
            devices,
            udid: udid.UUIDString().to_string(),
            device,
            displays,
            size: (pixels(size.width), pixels(size.height)),
            turn: Turn::None,
            seen: None,
            changed: Arc::new(AtomicBool::new(true)),
            listening: None,
            hands: None,
            reach: None,
        })
    }

    /// Asks for the news of the device's state and of its displays.
    fn ask_for_news(&mut self, news: &News) -> Result<(), NoScreen> {
        let queue = DispatchQueue::new("dev.oso.device-helper", None);
        // What Apple gives the blocks is written nowhere, so they take nothing: what a callee does
        // not read, it need not know.
        let its = news.clone();
        let tell: RcBlock<dyn Fn()> =
            RcBlock::with_encoding::<_, _, _, Nothing>(move || its.tell());
        let (its, changed) = (news.clone(), Arc::clone(&self.changed));
        let changes: RcBlock<dyn Fn()> = RcBlock::with_encoding::<_, _, _, Nothing>(move || {
            changed.store(true, Ordering::Release);
            its.tell();
        });
        let register_name = sel!(
            registerScreenCallbacksWithUUID:callbackQueue:frameCallback:surfacesChangedCallback:propertiesChangedCallback:
        );
        for display in &self.displays {
            knows(display, "SimDisplay", register_name, "v@:@@@?@?@?")?;
        }
        let id = NSUUID::UUID();
        for display in &self.displays {
            // SAFETY: the display has this call with this type, as just seen: an identifier, a
            // queue and three blocks. Apple copies the blocks, ours are kept until they are taken
            // back, and they hold only what may cross threads.
            unsafe {
                let register: Register =
                    std::mem::transmute::<Untyped, Register>(ffi::objc_msgSend);
                register(
                    &**display,
                    register_name,
                    &*id,
                    &*queue,
                    &*tell,
                    &*tell,
                    &*changes,
                );
            }
        }
        // SAFETY: `new` made sure of this call and its type: a queue and a block, as above.
        let state: u64 = unsafe {
            msg_send![&*self.device, registerNotificationHandlerOnQueue: &*queue, handler: &*tell]
        };
        let its = news.clone();
        self.hands = Some(Hands::new(Xpc::load(), queue.clone(), move || its.tell()));
        self.listening = Some(Listening {
            queue,
            id,
            state,
            _blocks: [tell, changes],
        });
        Ok(())
    }

    /// The picture of its own display, if it has one now, and how to set it right.
    fn surface(&mut self) -> Option<(CFRetained<IOSurfaceRef>, Turn)> {
        let of = |display: &Retained<AnyObject>| {
            // SAFETY: `displays` made sure of this call and its type.
            let surface = surface_of(unsafe { gives(display, sel!(framebufferSurface)) }?)?;
            ((surface.width(), surface.height()) == self.size).then_some(surface)
        };
        let (at, surface) = (self.displays.iter().enumerate())
            .find_map(|(at, display)| Some((at, of(display)?)))?;
        // It is asked first from now on, as asking takes a moment.
        self.displays.swap(0, at);
        if self.changed.swap(false, Ordering::AcqRel) || at != 0 {
            self.turn = turn_of(&self.displays[0]);
        }
        Some((surface, self.turn))
    }
}

impl Screen for Simulator {
    fn now(&mut self) -> Now {
        self.seen = None;
        autoreleasepool(|_| {
            if state(&self.device) != BOOTED {
                let there = find(&self.devices, &self.udid);
                return if matches!(there, Ok(None)) {
                    Now::Gone
                } else {
                    Now::Off
                };
            }
            let Some((surface, turn)) = self.surface() else {
                return Now::Nothing;
            };
            if surface.pixel_format() != BGRA || surface.plane_count() != 0 {
                return Now::Unfit("the simulator's picture has another format");
            }
            let Shape {
                width,
                height,
                stride,
            } = turn.of(shape(&surface));
            self.seen = Some((surface, turn));
            Now::Picture {
                width,
                height,
                stride,
            }
        })
    }

    fn copy(&mut self, layout: Layout, not: Option<u64>, out: &mut [u8]) -> Option<u64> {
        autoreleasepool(|_| {
            let (surface, turn) = self.seen.take().or_else(|| self.surface())?;
            let its = shape(&surface);
            let asked = Shape {
                width: layout.width() as usize,
                height: layout.height() as usize,
                stride: layout.stride() as usize,
            };
            if turn.of(its) != asked || surface.pixel_format() != BGRA {
                return None;
            }
            // Read before the bytes: if the picture changes meanwhile, its next number is another.
            // The turn is a part of it, as two may have one size. An identifier is far below 2^30.
            let number = u64::from(surface.id()) << 32 | u64::from(surface.seed());
            let number = number ^ (turn as u64) << 62;
            if not == Some(number) {
                return not;
            }
            let locked = Locked::new(&surface)?;
            turn.copy(locked.bytes(its)?, its, out)?;
            Some(number)
        })
    }

    fn hands(&mut self) -> Option<bool> {
        let device = &self.device;
        let hands = self.hands.as_mut()?;
        hands.look(Instant::now(), |xpc| {
            autoreleasepool(|_| service(device, xpc, hands::SERVICE))
        })
    }

    fn touch(&mut self, finger: Finger, at: Point) {
        let part = |at: u16| f64::from(at) / f64::from(u16::MAX);
        // The service's screen stays upright too.
        let at = self.turn.back((part(at.x), part(at.y)));
        if let Some(hands) = &mut self.hands {
            hands.touch(finger, at);
        }
    }

    fn press(&mut self, button: Button) {
        if let Some(hands) = &mut self.hands {
            hands.press(button);
        }
    }

    fn key(&mut self, key: Typed) {
        if let Some(hands) = &mut self.hands {
            hands.key(key);
        }
    }

    fn elements(&mut self) -> Result<Box<dyn Service>, NoElements> {
        autoreleasepool(|_| {
            let (lies, device) = (Lies::of(&self.device, self.size, self.turn)?, &self.device);
            let reach = self.reach.take().or_else(Reach::new)?;
            let connect = |xpc: &Xpc| service(device, xpc, elements::SERVICE);
            self.reach.insert(reach).service(lies, connect)
        })
        .ok_or(NoElements::Missing)
    }
}

impl Drop for Simulator {
    fn drop(&mut self) {
        // First, as the finger may just have come up, and what follows may hang.
        if let Some(mut hands) = self.hands.take() {
            hands.leaves();
        }
        let Some(listening) = self.listening.take() else {
            return;
        };
        // The simulator's service may hang here: `serve` does not wait for it.
        autoreleasepool(|_| {
            let unregister = sel!(unregisterScreenCallbacksWithUUID:);
            for display in &self.displays {
                if knows(display, "", unregister, "v@:@").is_ok() {
                    // SAFETY: the display has this call with this type, as just seen, and this is
                    // the identifier its callbacks were given with.
                    unsafe {
                        let send = std::mem::transmute::<Untyped, Unregister>(ffi::objc_msgSend);
                        send(&**display, unregister, &*listening.id);
                    }
                }
            }
            // SAFETY: `new` made sure of this call and its type, and this is the number that
            // registering gave. A null pointer asks for no error.
            let _: Bool = unsafe {
                msg_send![&*self.device, unregisterNotificationHandler: listening.state,
                    error: std::ptr::null_mut::<*mut NSError>()]
            };
        });
        // Whatever news was under way is over after this.
        listening.queue.exec_sync(|| {});
    }
}

/// A surface that no one changes while this lives, by the system's own rule for its users.
struct Locked<'a>(&'a IOSurfaceRef);

impl<'a> Locked<'a> {
    fn new(surface: &'a IOSurfaceRef) -> Option<Self> {
        // SAFETY: the pointer, for a number we do not ask for, may be null.
        let status = unsafe { surface.lock(IOSurfaceLockOptions::ReadOnly, std::ptr::null_mut()) };
        (status == 0).then_some(Self(surface))
    }

    /// Its rows, if it has the bytes that a picture of this shape takes.
    fn bytes(&self, shape: Shape) -> Option<&[u8]> {
        let len = shape.stride.checked_mul(shape.height)?;
        if self.0.alloc_size() < len {
            return None;
        }
        let start = self.0.base_address().cast::<u8>();
        // SAFETY: a locked surface is mapped at its base address for all of its size, which is not
        // less than this, until it is unlocked, which the borrow of this value forbids. Any byte is
        // a value: if the simulator broke the lock, the picture would be torn, no more.
        Some(unsafe { std::slice::from_raw_parts(start.as_ptr(), len) })
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // SAFETY: as in `new`, with the same options, once for the lock that one took.
        unsafe { (self.0).unlock(IOSurfaceLockOptions::ReadOnly, std::ptr::null_mut()) };
    }
}

/// What `look` finds, which is asked again while a part is missing, for as long as `within`.
fn soon<T>(within: Duration, mut look: impl FnMut() -> Result<T, NoScreen>) -> Result<T, NoScreen> {
    let since = Instant::now();
    loop {
        match look() {
            Err(NoScreen::Missing(_)) if since.elapsed() < within => {
                std::thread::sleep(LOOK_AGAIN);
            }
            found => return found,
        }
    }
}

/// The device's state, [`BOOTED`] for one that is on.
fn state(device: &AnyObject) -> u64 {
    // SAFETY: `Simulator::new` made sure of this call and its type.
    unsafe { msg_send![device, state] }
}

/// A connection to the device's service `name`, not opened yet. That there is one does not say that
/// the service runs.
fn service(device: &AnyObject, xpc: &Xpc, name: &str) -> Option<Retained<AnyObject>> {
    knows(device, "SimDevice", sel!(lookup:error:), "I@:@^@").ok()?;
    let name = NSString::from_str(name);
    // SAFETY: the device has this call with this type, as just seen: a string, and where to put an
    // error, which may be null.
    let port: u32 =
        unsafe { msg_send![device, lookup: &*name, error: std::ptr::null_mut::<*mut NSError>()] };
    // SAFETY: a port other than 0 is a right to send that was made for this look, and nothing else
    // here uses it.
    (port != 0).then(|| unsafe { xpc.of_port(port) }).flatten()
}

/// The displays among the device's ports, or that there are none.
fn displays(device: &AnyObject) -> Result<Vec<Retained<AnyObject>>, NoScreen> {
    // SAFETY: `Simulator::new` made sure of this call and its type.
    let io: Option<Retained<AnyObject>> = unsafe { msg_send![device, io] };
    let io = io.ok_or_else(|| NoScreen::Missing(DISPLAY.into()))?;
    knows(&io, "SimDeviceIOClient", sel!(updateIOPorts), "v@:")?;
    knows(&io, "SimDeviceIOClient", sel!(deviceIOPorts), "@@:")?;
    // SAFETY: it has both calls with these types, as just seen.
    let ports: Option<Retained<AnyObject>> = unsafe {
        let () = msg_send![&*io, updateIOPorts];
        msg_send![&*io, deviceIOPorts]
    };
    let mut displays = Vec::new();
    for port in items(ports) {
        // Ports of other kinds have no such calls.
        if knows(&port, "", sel!(portIdentifier), "@@:").is_err()
            || knows(&port, "", sel!(descriptor), "@@:").is_err()
        {
            continue;
        }
        // SAFETY: it has both calls with these types, as just seen.
        let (name, display) = unsafe {
            (
                gives(&port, sel!(portIdentifier)),
                gives(&port, sel!(descriptor)),
            )
        };
        let name = name.map(|name| -> Retained<NSString> {
            // SAFETY: every object has this call of `NSObject`'s, with this type.
            unsafe { msg_send![&*name, description] }
        });
        let named = name.is_some_and(|name| name.to_string() == DISPLAY);
        if let Some(display) = display.filter(|_| named) {
            for name in [sel!(framebufferSurface), sel!(screenProperties)] {
                knows(&display, "SimDisplay", name, "@@:")?;
            }
            displays.push(display);
        }
    }
    if displays.is_empty() {
        return Err(NoScreen::Missing(DISPLAY.into()));
    }
    Ok(displays)
}

/// How the display's picture is to be turned: not at all, if it does not say.
fn turn_of(display: &AnyObject) -> Turn {
    // SAFETY: `displays` made sure of this call and its type.
    let Some(properties) = (unsafe { gives(display, sel!(screenProperties)) }) else {
        return Turn::None;
    };
    if knows(&properties, "", sel!(uiOrientation), "I@:").is_err() {
        return Turn::None;
    }
    // SAFETY: the object has this call with this type, as just seen, and a method of that type is
    // called so.
    let way = unsafe {
        let send = std::mem::transmute::<Untyped, Counts>(ffi::objc_msgSend);
        send(&*properties, sel!(uiOrientation))
    };
    // As `UIInterfaceOrientation`, seen beside `simctl`'s own pictures.
    match way {
        2 => Turn::Half,
        3 => Turn::Right,
        4 => Turn::Left,
        _ => Turn::None,
    }
}

/// The object as what the public calls take, if it is a surface.
fn surface_of(object: Retained<AnyObject>) -> Option<CFRetained<IOSurfaceRef>> {
    let class = AnyClass::get(c"IOSurface")?;
    // SAFETY: every object has this call of `NSObject`'s, with this type.
    let is: Bool = unsafe { msg_send![&*object, isKindOfClass: class] };
    if !is.as_bool() {
        return None;
    }
    let object = NonNull::new(Retained::into_raw(object))?;
    // SAFETY: Apple's `IOSurface` object and `IOSurfaceRef` are the same object, and it is one, as
    // just seen. The count that `into_raw` gave up is the one this takes.
    Some(unsafe { CFRetained::from_raw(object.cast()) })
}

fn shape(surface: &IOSurfaceRef) -> Shape {
    Shape {
        width: surface.width(),
        height: surface.height(),
        stride: surface.bytes_per_row(),
    }
}

/// A side in whole pixels; 0 for what is none.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the cast from a float keeps to the bounds"
)]
fn pixels(side: f64) -> usize {
    side.round() as usize
}

fn failed(error: &NSError) -> NoScreen {
    NoScreen::Failed(error.localizedDescription().to_string())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use objc2::runtime::NSObject;

    use super::{soon, surface_of};
    use crate::serve::NoScreen;

    #[test]
    fn a_part_that_comes_late_is_waited_for_and_a_device_that_is_off_is_not() {
        let missing = || Err(NoScreen::Missing("a display".into()));
        let mut looks = 0;
        let found = soon(Duration::from_secs(60), || {
            looks += 1;
            if looks < 3 { missing() } else { Ok("it") }
        });
        assert_eq!((found, looks), (Ok("it"), 3));
        let mut looks = 0;
        let off: Result<(), _> = soon(Duration::from_secs(60), || {
            looks += 1;
            Err(NoScreen::Off)
        });
        assert_eq!((off, looks), (Err(NoScreen::Off), 1));
        assert_eq!(soon(Duration::ZERO, missing), missing());
    }

    #[test]
    fn what_is_no_surface_is_none() {
        assert!(surface_of(NSObject::new().into()).is_none());
    }
}
