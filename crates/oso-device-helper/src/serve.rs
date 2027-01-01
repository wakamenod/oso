//! The device helper's life (ADR 0357, steps 2 to 5): its hello, the size of the frames, the
//! memory oso gives for them, which places are free, each frame written into one, the finger that
//! touches the screen, and the end.
//!
//! Must not depend on: how a frame is got, or how a touch gets to the device. A [`Screen`] does
//! both, and says when to look again.
//!
//! - What can be pressed is searched for on one more thread, [`elements`]' own. The screen only gives
//!   it a way to ask the device, so a search holds nothing up here.
//! - Two threads come here: one that does what oso asks, and the one the [`Screen`] tells its news
//!   on. Each looks at the screen and does what is due, one at a time. A third gets the screen at
//!   the start and is gone then.
//! - The channel is read on a thread that calls no [`Screen`] and waits for none of the others, so
//!   its end is seen also while a call of the screen's hangs.
//! - News says only that something changed. With no place free nothing is sent, and the next place
//!   that comes back takes the newest picture: so the last one before a still screen always
//!   arrives, and those that nobody could take are left out.
//! - One size is told at a time. While its memory is awaited nothing is written, and what oso
//!   still frees is of the old memory.
//! - A finger that went down comes up, also when oso goes without a word: then it comes up where it
//!   was last, and the moves that still wait only say where that is. A finger's down or a button
//!   that still waits then is left out. A move or an end of a finger that is not down is left out.
//! - A key asked for before oso took the keys back, or before it went, is dropped unless it was
//!   begun. The thread that reads sees that, so it holds also while a call of the screen's hangs.
//!   oso is told of each key once this is done with it, pressed or dropped. No key is written
//!   anywhere.
//! - A text of an agent's comes from the thread that searches ([`typist`]).
//! - The first key after a tap waits until the finger is up for [`SETTLES`]: a field that was just
//!   tapped takes none at once. What is asked for after it waits too, but the memory's places that
//!   come back: so pictures go on.
//! - A thread that cannot start, or panics, ends the channel, with its reason. The channel has a lock
//!   of its own for that, held for a write alone: the screen's may be held by a call that hangs.
//! - The helper goes when its channel ends, whatever hangs, within [`LEAVE`]. After it said that the
//!   device is off, or why there is no picture, it waits for that.

use std::collections::VecDeque;
use std::io;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, mpsc};
use std::time::{Duration, Instant};

use oso_device::channel::Channel;
use oso_device::limits::{Layout, PLACES};
use oso_device::message::{
    Asked, Button, Finger, NoElements, PROTOCOL_VERSION, Point, Told, Typed, Words,
};
use oso_platform::shared_map::SharedMapWriter;

use crate::elements::{self, Counts, Job};
use crate::search::Service;

mod says;
mod typist;
mod went;

use says::{Falls, Says};

/// How long the screen has to let go of its device once the channel ended. A little less than the 3 s
/// after which oso kills the helper.
const LEAVE: Duration = Duration::from_millis(2800);
/// How long the finger is up before a key is pressed. On a real simulator the keys right behind a
/// tap were lost, and those 100 ms after it arrived (ADR 0357, step 5).
const SETTLES: Duration = Duration::from_millis(300);
/// How often it is looked meanwhile whether the key is still wanted.
const SLICE: Duration = Duration::from_millis(10);

/// What a [`Screen`] shows now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    /// A picture of this many pixels, whose rows start `stride` bytes apart.
    Picture {
        width: usize,
        height: usize,
        stride: usize,
    },
    /// The device is on, and has no picture at the moment.
    Nothing,
    /// The device is off.
    Off,
    /// There is no such device any more.
    Gone,
    /// A picture that cannot be handed on, and why.
    Unfit(&'static str),
}

/// Why no [`Screen`] could be got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoScreen {
    Off,
    Gone,
    /// The part of this name is not there.
    Missing(String),
    Failed(String),
}

/// A device's screen. Dropping it ends its news.
pub trait Screen: Send {
    /// What it shows.
    fn now(&mut self) -> Now;

    /// Writes its picture into `out`, which is one frame of `layout`, and gives the picture's
    /// number, which is another for each change. `None`, with anything in `out`, if its picture is
    /// not of that size now. With `not` the number it has, it writes nothing and gives that.
    fn copy(&mut self, layout: Layout, not: Option<u64>, out: &mut [u8]) -> Option<u64>;

    /// oso shows it within this many pixels, so a picture need not be larger. Nothing for one that
    /// comes in a size of its own.
    fn fit(&mut self, _width: u32, _height: u32) {}

    /// Whether the device takes touches and presses; `None` while that is not known. It tells
    /// news when that changes.
    fn hands(&mut self) -> Option<bool>;

    /// The finger does this, at this point of the picture as [`Self::copy`] gives it. It waits for
    /// nothing.
    fn touch(&mut self, finger: Finger, at: Point);

    /// Presses `button` and lets it go. It waits for nothing.
    fn press(&mut self, button: Button);

    /// Says in `told`, on any thread, whether the last finger's up, or press, went on, once that is known.
    fn went(&mut self, told: Box<dyn FnOnce(bool) + Send>) {
        told(true);
    }

    /// Presses the key with what is held down with it, and lets all of it go. It waits for
    /// nothing.
    fn key(&mut self, key: Typed);

    /// A way to ask the device what is on its screen as that lies now, for another thread.
    ///
    /// # Errors
    ///
    /// If this Mac has not what it takes.
    fn elements(&mut self) -> Result<Box<dyn Service>, NoElements>;
}

/// Tells the helper to look at its screen again. It may be called on any thread, at any time, but
/// not by a [`Screen`] within its own calls.
#[derive(Clone)]
pub struct News(Weak<Mutex<Serving>>);

impl News {
    pub fn tell(&self) {
        if let Some(serving) = self.0.upgrade() {
            lock(&serving).look();
        }
    }
}

/// Serves the oso at the other end of `channel` until that ends. A thread may still hang in a call
/// of the screen's then, so the program is to end without waiting for any.
///
/// `start` gets the screen, after the hello, and gives the news on. It may take long, or never end:
/// it has a thread of its own, so that the end of the channel is seen meanwhile.
///
/// # Errors
///
/// If the hello could not be said, or there is no thread or it panicked, which oso was told.
pub fn serve(
    channel: Channel,
    start: impl FnOnce(News) -> Result<Box<dyn Screen>, NoScreen> + Send + 'static,
) -> io::Result<()> {
    serve_with(channel, SETTLES, start)
}

/// [`serve`], where a finger is up for `settles` before a key is pressed.
fn serve_with(
    channel: Channel,
    settles: Duration,
    start: impl FnOnce(News) -> Result<Box<dyn Screen>, NoScreen> + Send + 'static,
) -> io::Result<()> {
    let reader = Channel::new(channel.stream().try_clone()?)?;
    channel.tell(&Told::Hello {
        version: PROTOCOL_VERSION,
    })?;
    let says = Arc::new(Mutex::new(Says {
        channel,
        over: false,
    }));
    let falls = || Falls(Arc::clone(&says));
    let (its_fall, starts_fall, searches_fall) = (falls(), falls(), falls());
    let serving = Arc::new(Mutex::new(Serving {
        says,
        screen: None,
        layout: None,
        fit: None,
        memory: None,
        hands: None,
        finger: None,
        typists: false,
        lifted: None,
        handed: false,
        settles,
        over: false,
    }));
    let starts = Arc::downgrade(&serving);
    let ((ask, asks), (say_gone, gone)) = (mpsc::channel(), mpsc::channel());
    let oso_left = Arc::new(AtomicBool::new(false));
    let left = Arc::clone(&oso_left);
    // How often oso took the keys back, as the channel's reader has seen it.
    let forgets = Arc::new(AtomicU64::new(0));
    let forgot = Arc::clone(&forgets);
    let counts = Counts::default();
    let tells = Arc::downgrade(&serving);
    let says = move |told: &Told| {
        if let Some(serving) = tells.upgrade() {
            lock(&serving).says(told);
        }
    };
    let hand = typist::Fingers(Arc::downgrade(&serving));
    let searches = elements::start(counts.clone(), says, hand, searches_fall);
    let does = searches.and_then(|searches| {
        std::thread::Builder::new().spawn(move || {
            let _falls = its_fall;
            does_what_is_asked(&serving, asks, &searches, &left, &forgot);
            ends(&serving);
            let _ = say_gone.send(());
        })
    });
    let does = does.and_then(|_| {
        std::thread::Builder::new().spawn(move || {
            let _falls = starts_fall;
            let started = start(News(Weak::clone(&starts)));
            // Without it the channel ended first, and a screen goes as it came.
            if let Some(serving) = starts.upgrade() {
                let unused = lock(&serving).starts(started);
                // Not under the lock either, as at the end.
                drop(unused);
            }
        })
    });
    if let Err(error) = does {
        // Nothing was said since the hello, so no two are mixed.
        let why = format!("no thread: {error}");
        let _ = reader.tell(&Told::Failed(Words::new(&why)));
        return Err(error);
    }
    // Whatever those threads wait for, the end is seen here.
    while let Ok((asked, fd)) = reader.asked() {
        if asked == Asked::Forget {
            forgets.fetch_add(1, Ordering::Release);
        }
        counts.hears(asked);
        // It fails only once the thread is gone, which ends the channel too.
        let _ = ask.send((asked, fd, forgets.load(Ordering::Relaxed)));
    }
    oso_left.store(true, Ordering::Relaxed);
    counts.ends();
    drop(ask);
    match gone.recv_timeout(LEAVE) {
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::Error::other("a thread fell")),
        _ => Ok(()),
    }
}

/// Does what oso asks, in its order, until the channel ends. With each comes how often oso had taken
/// the keys back by then, and `forgot` says how often it has by now.
fn does_what_is_asked(
    shared: &Mutex<Serving>,
    asks: mpsc::Receiver<(Asked, Option<OwnedFd>, u64)>,
    searches: &mpsc::Sender<Job>,
    left: &AtomicBool,
    forgot: &AtomicU64,
) {
    // What came while a key was held.
    let mut behind = VecDeque::new();
    while let Some((asked, fd, of)) = behind.pop_front().or_else(|| asks.recv().ok()) {
        let mut serving = lock(shared);
        if left.load(Ordering::Relaxed) {
            serving.late(asked);
        } else if let Asked::Key(key) = asked {
            let counts = || forgot.load(Ordering::Acquire) == of && !left.load(Ordering::Relaxed);
            // Not under the lock, for new pictures.
            while counts() && holds(serving.lifted, Instant::now(), serving.settles) {
                drop(serving);
                match asks.recv_timeout(SLICE) {
                    Ok((asked @ (Asked::Free { .. } | Asked::Memory { .. }), fd, _)) => {
                        lock(shared).asked(asked, fd);
                    }
                    Ok(other) => behind.push_back(other),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    // oso went, and is seen to have gone in a moment.
                    Err(mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(SLICE),
                }
                serving = lock(shared);
            }
            serving.key(key, counts);
        } else if let Some(job) = serving.search(asked) {
            // It fails only once the thread is gone, which ends the channel too.
            let _ = searches.send(job);
        } else {
            serving.asked(asked, fd);
        }
    }
}

/// Lifts the finger and lets the screen go.
fn ends(shared: &Mutex<Serving>) {
    let mut ended = lock(shared);
    ended.over = true;
    ended.lift();
    let screen = ended.screen.take();
    // Its end may wait for news under way, which waits for the lock: so not under it.
    drop(ended);
    drop(screen);
}

/// Whether a key waits yet, the finger having come up at `lifted`.
fn holds(lifted: Option<Instant>, now: Instant, settles: Duration) -> bool {
    lifted.is_some_and(|up| now.saturating_duration_since(up) < settles)
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Serving {
    says: Arc<Mutex<Says>>,
    /// None before it is there, and at the end.
    screen: Option<Box<dyn Screen>>,
    /// The size last told.
    layout: Option<Layout>,
    /// The memory for that size, once it came.
    memory: Option<Memory>,
    /// How large oso shows the picture, if it said so before the screen was there.
    fit: Option<(u32, u32)>,
    /// Whether the device takes touches, as last told.
    hands: Option<bool>,
    /// Where the finger is, while it is down.
    finger: Option<Point>,
    /// It is an agent's, which types.
    typists: bool,
    /// When it came up last.
    lifted: Option<Instant>,
    /// The last finger's up, or press, went on to the device.
    handed: bool,
    /// How long it is up before a key is pressed.
    settles: Duration,
    /// The last word was said, or the channel ended: nothing more is done.
    over: bool,
}

struct Memory {
    map: SharedMapWriter,
    /// The places that are the helper's.
    free: [bool; PLACES as usize],
    /// The number of the last picture sent in it.
    sent: Option<u64>,
}

impl Serving {
    /// The screen is there, or why it is not. After the end of the channel it is given back.
    fn starts(&mut self, started: Result<Box<dyn Screen>, NoScreen>) -> Option<Box<dyn Screen>> {
        match started {
            Ok(screen) if self.over => return Some(screen),
            Ok(mut screen) => {
                if let Some((width, height)) = self.fit {
                    screen.fit(width, height);
                }
                self.screen = Some(screen);
                self.look();
            }
            Err(_) if self.over => {}
            Err(why) => self.ends(&match why {
                NoScreen::Off => Told::Off,
                NoScreen::Gone => Told::Gone,
                NoScreen::Missing(name) => Told::Missing(Words::new(&name)),
                NoScreen::Failed(why) => Told::Failed(Words::new(&why)),
            }),
        }
        None
    }

    /// Looks at the screen, and does what is due.
    fn look(&mut self) {
        let Some(screen) = self.screen.as_mut().filter(|_| !self.over) else {
            return;
        };
        let (now, hands) = (screen.now(), screen.hands());
        if let Some(takes) = hands.filter(|_| hands != self.hands) {
            self.hands = hands;
            if !takes {
                // The device knows of no finger any more.
                self.finger = None;
            }
            self.tell(&Told::Hands(takes));
        }
        let (width, height, stride) = match now {
            Now::Picture {
                width,
                height,
                stride,
            } => (width, height, stride),
            Now::Nothing => return,
            Now::Off => return self.ends(&Told::Off),
            Now::Gone => return self.ends(&Told::Gone),
            Now::Unfit(why) => return self.ends(&Told::Failed(Words::new(why))),
        };
        let Some(layout) = layout_of(width, height, stride) else {
            let why = format!("a picture of {width} x {height} pixels, {stride} bytes a row");
            return self.ends(&Told::Failed(Words::new(&why)));
        };
        if self.layout == Some(layout) {
            self.send(layout);
        } else if self.layout.is_none() || self.memory.is_some() {
            self.layout = Some(layout);
            self.memory = None;
            self.tell(&Told::Size(layout));
        }
        // Else the memory of another size is under way: it is looked at again once it came.
    }

    /// Sends the picture, if it is a new one and a place is free for it.
    fn send(&mut self, layout: Layout) {
        let (Some(screen), Some(memory)) = (&mut self.screen, &mut self.memory) else {
            return;
        };
        let Some(place) = (0..PLACES).find(|&place| memory.free[usize::from(place)]) else {
            return;
        };
        let Some(start) = layout.start_of(place) else {
            return;
        };
        let out = &mut memory.map.bytes_mut()[start..start + layout.frame_len()];
        let Some(number) = screen.copy(layout, memory.sent, out) else {
            return;
        };
        if memory.sent.replace(number) != Some(number) {
            memory.free[usize::from(place)] = false;
            self.tell(&Told::Frame { place });
        }
    }

    /// Does what oso asks, which comes with `fd` if it is the memory.
    fn asked(&mut self, asked: Asked, fd: Option<OwnedFd>) {
        if self.over {
            return;
        }
        match (asked, fd) {
            (Asked::Memory { len }, Some(fd)) => {
                let wanted = self.layout.filter(|_| self.memory.is_none());
                let len = usize::try_from(len).ok();
                let len = len.filter(|&len| wanted.map(Layout::memory_len) == Some(len));
                match len.map(|len| SharedMapWriter::open(fd, len)) {
                    Some(Ok(map)) => {
                        self.memory = Some(Memory {
                            map,
                            free: [true; PLACES as usize],
                            sent: None,
                        });
                    }
                    Some(Err(error)) => {
                        let why = format!("the memory: {error}");
                        return self.ends(&Told::Failed(Words::new(&why)));
                    }
                    None => {
                        return self.ends(&Told::Failed(Words::new("memory nobody asked for")));
                    }
                }
            }
            (Asked::Free { place }, _) => {
                if let Some(free) = (self.memory.as_mut())
                    .and_then(|memory| memory.free.get_mut(usize::from(place)))
                {
                    *free = true;
                }
            }
            (Asked::Fit { width, height }, _) => match &mut self.screen {
                Some(screen) => screen.fit(width, height),
                None => self.fit = Some((width, height)),
            },
            // They change nothing here: what the device makes of them is news of its own.
            (Asked::Touch { finger, at }, _) => return self.touch(finger, at),
            (Asked::Press(button), _) => {
                self.handed = self.hand().map(|screen| screen.press(button)).is_some();
                return;
            }
            (Asked::Handed { number }, _) => return self.says_if_it_went(number),
            // The channel gives no memory without its descriptor. The others are seen to where they
            // are read.
            _ => return,
        }
        self.look();
    }

    /// The screen, if its device takes touches.
    fn hand(&mut self) -> Option<&mut Box<dyn Screen>> {
        self.screen.as_mut().filter(|_| self.hands == Some(true))
    }

    /// Hands a touch on, if it goes with where the finger is.
    fn touch(&mut self, finger: Finger, at: Point) {
        self.handed = false;
        if finger == Finger::Down {
            // There is one: an end that got lost is made up for.
            self.lift();
        } else if self.finger.is_none() {
            return;
        }
        if let Some(screen) = self.hand() {
            screen.touch(finger, at);
            self.finger = (finger != Finger::Up).then_some(at);
            self.typists &= finger != Finger::Down;
            if finger == Finger::Up {
                self.lifted = Some(Instant::now());
                self.handed = true;
            }
        }
    }

    /// Presses `key`, if it `counts` still and the device takes it, and is done with it.
    fn key(&mut self, key: Typed, counts: impl FnOnce() -> bool) {
        if self.over {
            return;
        }
        if let Some(screen) = self.hand().filter(|_| counts()) {
            screen.key(key);
        }
        self.tell(&Told::Typed);
    }

    /// What `asked` is for the thread that searches, if it is.
    fn search(&mut self, asked: Asked) -> Option<Job> {
        match asked {
            Asked::Elements { search } => {
                let screen = self.screen.as_mut().filter(|_| !self.over)?;
                Some(Job::Search(search, screen.elements()))
            }
            Asked::Names { look } => {
                let screen = self.screen.as_mut().filter(|_| !self.over)?;
                Some(Job::Names(look, screen.elements()))
            }
            Asked::Still { search, at } => Some(Job::Look { search, at }),
            Asked::Leave { search } => Some(Job::Leave(search)),
            Asked::NameStill { look, at } => Some(Job::NameLook { look, at }),
            Asked::LeaveNames { look } => Some(Job::LeaveNames(look)),
            Asked::Type {
                look,
                at,
                last,
                keys,
            } => Some(Job::Type {
                look,
                at,
                last,
                keys,
            }),
            _ => None,
        }
    }

    /// What still waited when oso went. Only the finger that is down is seen to: nothing new
    /// begins, and moves would take the time it needs to come up, so they say only where it is.
    fn late(&mut self, asked: Asked) {
        if let Asked::Touch { finger, at } = asked {
            match finger {
                Finger::Down => self.lift(),
                Finger::Moves => self.finger = self.finger.and(Some(at)),
                Finger::Up => self.touch(finger, at),
            }
        }
    }

    /// The finger comes up where it is, if it is down.
    fn lift(&mut self) {
        if let Some((at, screen)) = self.finger.take().zip(self.hand()) {
            screen.touch(Finger::Up, at);
        }
    }

    /// Says `last`, after which nothing more is said.
    fn ends(&mut self, last: &Told) {
        lock(&self.says).last(last);
        self.over = true;
    }

    /// Tells it, unless the last word was said.
    fn says(&mut self, told: &Told) {
        if !self.over {
            self.tell(told);
        }
    }

    fn tell(&mut self, told: &Told) {
        if !lock(&self.says).tell(told) {
            self.over = true;
        }
    }
}

/// The size, if it is within the limits.
fn layout_of(width: usize, height: usize, stride: usize) -> Option<Layout> {
    let side = |side: usize| u32::try_from(side).ok();
    Layout::new(side(width)?, side(height)?, side(stride)?)
}

#[cfg(test)]
mod tests;
