//! The live pictures (ADR 0357, steps 2 and 3): the thread `oso-device-frames`, which starts and
//! ends the devices' helpers through `oso-device`, writes each newest frame for the GPU, and tells
//! the UI thread of it; and the words for a live picture that ended.
//!
//! Must not depend on: the editor, a window or `simctl`; it is told which devices show.
//!
//! - It looks for the helper beside oso, and for the Xcode chosen, when a picture is asked for.
//!   With no helper there is no live picture, which is said to nobody but the log.
//! - Only the newest frame of a device is written. With no buffer free it waits, and what is
//!   newest then is written, so the last frame before a still screen always arrives.
//! - A touch goes to the picture of its run or to none. Of a finger's moves that wait together
//!   only the last goes, so that a slow helper is not left behind.
//! - A key goes to the picture of its run too, unless the keys that waited were dropped since it was
//!   sent, which holds also for those that wait here. Up to which number the helper is done is
//!   told, and no key.
//! - What can be pressed on a device is searched for by its helper (step 5): what comes of it is told
//!   once, by the number of the search.
//! - An agent's look at a device lent to it holds the same picture, or starts one of its own (step
//!   7, [`looks`]), which of an emulator it always does ([`Whose`]).
//! - A look at a device that a window shows may be kept, so that the agent can act on what it saw (step
//!   8, [`kept`]).
//! - Each picture asked for has a number, a `run`, which what is told of it names: what comes
//!   after its device was hidden is known by it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

pub(super) use oso_device::client::End;
use oso_device::client::{State, Why};
use oso_device::limits::FIRST_FRAME;
use oso_device::message::{Button, Finger, TextOver, Typed};
use oso_render::{LiveFrames, LiveImage, NotWritten};

use super::touch::Sent;
use super::which::DeviceId;
use elements::Search;
pub(super) use elements::{Press, Seen};
pub(super) use kept::{Ask as AskKept, Does, Text};
pub(super) use looks::{Ask, Blind, Sight, Unseen};
pub(super) use pictures::helper;
use pictures::{Pictures, Start, Whose, helpers};

mod elements;
mod kept;
mod looks;
mod pictures;

/// Whether `order` is another move of the finger that `before` moved, in whose place it goes.
fn follows<I>(before: &Sent, order: &Order<I>) -> bool {
    matches!(order, Order::Touch(sent) if sent.finger == Finger::Moves
        && sent.run == before.run
        && sent.id == before.id)
}

/// How long the thread waits for a buffer before it looks for one itself: nothing else may take
/// back what the GPU is done with.
const LOOK: Duration = Duration::from_millis(16);

/// What the thread tells of a run.
#[derive(Debug)]
pub(in crate::app) enum Came<I = LiveImage> {
    /// Its newest frame.
    Frame(I),
    /// Whether its device takes touches, once that is known, and when it changes.
    Hands(Option<bool>),
    /// The helper is done with the keys up to this number.
    Keys(u64),
    /// What came of the search of this number.
    Elements(u64, Seen),
    /// Whether the thing the act of this number is on is still there, `None` if the device did not
    /// say.
    Still(u64, Option<bool>),
    /// How the text of the act of this number ended.
    Typed(u64, TextOver),
    /// Whether the touches of the act of this number went on to the device; else that is not known.
    Handed(u64, bool),
    /// Its helper ended, and starts again.
    Stopped,
    /// It ended, and nothing starts by itself.
    Ended(Ended),
}

/// How a run ended.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::app) enum Ended {
    /// There is no helper beside oso: this build has no live picture.
    NoHelper,
    NoXcode,
    /// The GPU takes no such frame, or has no memory for it.
    NoBuffer,
    Helper(End),
}

/// Why there is no live picture, for the echo area; none where the header says it, or where
/// nothing is wrong.
pub(super) fn why(ended: &Ended) -> Option<String> {
    let why = reason(ended).filter(|_| *ended != Ended::NoHelper)?;
    Some(format!("No live picture: {why}"))
}

/// The same without its beginning, also where only an emulator's pane says it.
pub(super) fn reason(ended: &Ended) -> Option<String> {
    Some(match ended {
        Ended::Helper(End::Off | End::Gone) => return None,
        Ended::NoHelper => "oso-device-helper is not beside oso".into(),
        Ended::NoXcode => "no Xcode is chosen (xcode-select)".into(),
        Ended::NoBuffer => "the graphics card has no room for its frames".into(),
        Ended::Helper(End::Missing(name)) => format!("this Xcode has no {}", name.as_str()),
        Ended::Helper(End::Mismatch) => "oso was updated, and needs a restart for it".into(),
        Ended::Helper(End::NotStarted(why)) => format!("its helper did not start: {why}"),
        Ended::Helper(End::Broken(why)) => match why {
            Why::Said(words) => words.as_str().to_owned(),
            Why::NoFrame => format!("no frame came in {} s", FIRST_FRAME.as_secs()),
            Why::Died => "its helper ended by itself".into(),
            Why::Wrong => "its helper said what oso does not understand".into(),
            Why::NoMemory => "there is no memory for its frames".into(),
        },
    })
}

/// Writes a frame for the GPU: its size, the bytes of a row, and its rows.
type Write<I> = Box<dyn FnMut((u32, u32), u32, &[u8]) -> Result<I, NotWritten> + Send>;

enum Order<I> {
    Show {
        id: DeviceId,
        run: u64,
        write: Write<I>,
    },
    Hide(DeviceId),
    /// The picture of this run shows within this size, in pixels.
    Fit(DeviceId, u64, (u32, u32)),
    Touch(Sent),
    Press(DeviceId, u64, Button),
    Key {
        id: DeviceId,
        run: u64,
        key: Typed,
        number: u64,
        /// How often keys had been dropped when it was sent.
        of: u64,
    },
    /// The keys sent before this are dropped.
    Forget(DeviceId, u64),
    /// For the search of what can be pressed of this number, on the device of this run.
    Search(DeviceId, u64, u64, Press),
    /// An agent looks at a device.
    LookAt(Ask),
    /// The look of this number is over.
    LeaveLook(u64),
    /// For a look that was kept.
    Kept(AskKept),
    /// Whether the touches before this went on to the device, for the act of this number.
    Handed(DeviceId, u64, u64),
    /// There is news of a helper, or a buffer is free.
    Look,
    Leave,
}

/// Says that a buffer is free again.
#[derive(Clone)]
pub(super) struct Freed(Sender<Order<LiveImage>>);

impl Freed {
    pub(super) fn say(&self) {
        // It fails only once the thread is gone.
        let _ = self.0.send(Order::Look);
    }
}

/// The thread, as the UI thread holds it. The helpers end once this goes.
pub(super) struct Frames(Sender<Order<LiveImage>>, Forgets);

/// How often keys that waited were dropped.
type Forgets = Arc<AtomicU64>;

impl Frames {
    /// Starts the thread, which gives what comes, with its device and run, to `tell`, and what an
    /// agent's look saw, with its device and number, to `seen`.
    ///
    /// # Errors
    ///
    /// If the thread could not start.
    pub(super) fn start(
        tell: impl Fn(DeviceId, u64, Came) + Send + 'static,
        seen: impl Fn(DeviceId, u64, Result<Sight, Blind>) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (orders, queue) = channel();
        let news = orders.clone();
        let forgets = Forgets::default();
        let forgot = Arc::clone(&forgets);
        std::thread::Builder::new()
            .name("oso-device-frames".into())
            .spawn(move || {
                let tells = (Box::new(tell) as Tell<_>, Box::new(seen) as Told);
                Serving::new(helpers(news), tells, forgot).run(&queue);
            })?;
        Ok(Self(orders, forgets))
    }

    /// One with no thread, for a test, and what has been asked of the looks kept since the last time.
    #[cfg(test)]
    pub(super) fn heard() -> (Self, impl Fn() -> Vec<AskKept>) {
        let (orders, queue) = channel();
        let kept = move || {
            let its = queue.try_iter().filter_map(|order| match order {
                Order::Kept(ask) => Some(ask),
                _ => None,
            });
            its.collect()
        };
        (Self(orders, Forgets::default()), kept)
    }

    pub(super) fn freed(&self) -> Freed {
        Freed(self.0.clone())
    }

    /// Shows the device: a helper starts, whose frames go into `frames`.
    pub(super) fn show(&self, id: DeviceId, run: u64, mut frames: LiveFrames) {
        let write = Box::new(move |size, stride, rows: &[u8]| frames.write(size, stride, rows));
        let _ = self.0.send(Order::Show { id, run, write });
    }

    /// Hides the device: its helper ends.
    pub(super) fn hide(&self, id: DeviceId) {
        let _ = self.0.send(Order::Hide(id));
    }

    /// The device's picture shows within `size` from now on.
    pub(super) fn fit(&self, id: DeviceId, run: u64, size: (u32, u32)) {
        let _ = self.0.send(Order::Fit(id, run, size));
    }

    pub(super) fn touch(&self, sent: Sent) {
        let _ = self.0.send(Order::Touch(sent));
    }

    pub(super) fn press(&self, id: DeviceId, run: u64, button: Button) {
        let _ = self.0.send(Order::Press(id, run, button));
    }

    pub(super) fn key(&self, id: DeviceId, run: u64, key: Typed, number: u64) {
        let _ = self.0.send(Order::Key {
            id,
            run,
            key,
            number,
            of: self.1.load(Ordering::Relaxed),
        });
    }

    pub(super) fn search(&self, id: DeviceId, run: u64, number: u64, press: Press) {
        let _ = self.0.send(Order::Search(id, run, number, press));
    }

    /// An agent looks at a device, shown or not.
    pub(super) fn look_at(&self, ask: Ask) {
        let _ = self.0.send(Order::LookAt(ask));
    }

    pub(super) fn leave_look(&self, number: u64) {
        let _ = self.0.send(Order::LeaveLook(number));
    }

    /// Something is asked of a look that was kept.
    pub(super) fn ask_kept(&self, ask: AskKept) {
        let _ = self.0.send(Order::Kept(ask));
    }

    pub(super) fn ask_handed(&self, id: DeviceId, run: u64, number: u64) {
        let _ = self.0.send(Order::Handed(id, run, number));
    }

    pub(super) fn forget(&self, id: DeviceId, run: u64) {
        self.1.fetch_add(1, Ordering::Release);
        let _ = self.0.send(Order::Forget(id, run));
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        let _ = self.0.send(Order::Leave);
    }
}

/// A device that shows.
struct Feed<I> {
    id: DeviceId,
    run: u64,
    pictures: Box<dyn Pictures>,
    write: Write<I>,
    /// The version of the last frame written.
    written: Option<u64>,
    /// Whether its device takes touches, as last told.
    hands: Option<bool>,
    /// The number of the last key that came, and up to which the helper is done, as last told.
    keys: (u64, u64),
    search: Option<Search>,
    still: Option<kept::Still>,
    typing: Option<kept::Still>,
    handed: Option<kept::Handing>,
    /// Frames come: its helper was not said to have stopped since the last.
    moving: bool,
}

/// What came of a look at a feed.
enum Look<I> {
    Nothing,
    /// Its newest frame waits for a buffer.
    Waits,
    Came(Came<I>),
}

impl<I> Feed<I> {
    fn look(&mut self) -> Look<I> {
        match self.pictures.state() {
            State::Ended(end) => Look::Came(Came::Ended(Ended::Helper(end))),
            State::Starting if std::mem::take(&mut self.moving) => Look::Came(Came::Stopped),
            // A frame there is may be the helper's that ended.
            State::Starting => Look::Nothing,
            State::Live => self.take_newest(),
        }
    }

    fn take_newest(&mut self) -> Look<I> {
        let Self { write, written, .. } = self;
        let mut wrote = None;
        self.pictures.newest(&mut |version, size, stride, rows| {
            if *written != Some(version) {
                wrote = Some((version, write(size, stride, rows)));
            }
        });
        match wrote {
            None => Look::Nothing,
            Some((version, Ok(image))) => {
                self.written = Some(version);
                self.moving = true;
                Look::Came(Came::Frame(image))
            }
            Some((_, Err(NotWritten::NoneFree))) => Look::Waits,
            Some((_, Err(NotWritten::Refused | NotWritten::Gone))) => {
                Look::Came(Came::Ended(Ended::NoBuffer))
            }
        }
    }
}

type Tell<I> = Box<dyn Fn(DeviceId, u64, Came<I>)>;
/// Tells what a look saw.
type Told = Box<dyn Fn(DeviceId, u64, Result<Sight, Blind>)>;

/// What the thread works with.
struct Serving<I> {
    start: Start,
    tell: Tell<I>,
    seen: Told,
    feeds: Vec<Feed<I>>,
    looking: Vec<looks::Looking>,
    forgets: Forgets,
}

impl<I> Serving<I> {
    fn new(start: Start, (tell, seen): (Tell<I>, Told), forgets: Forgets) -> Self {
        Self {
            start,
            tell,
            seen,
            forgets,
            feeds: Vec::new(),
            looking: Vec::new(),
        }
    }

    fn run(&mut self, queue: &Receiver<Order<I>>) {
        let mut waits: Option<Duration> = None;
        loop {
            let first = match waits {
                Some(wait) => queue.recv_timeout(wait),
                None => queue.recv().map_err(RecvTimeoutError::from),
            };
            let first = match first {
                Ok(order) => Some(order),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            // The last of the moves that no other order of a finger's followed yet.
            let mut moves: Option<Sent> = None;
            for order in first.into_iter().chain(queue.try_iter()) {
                if !matches!(order, Order::Look)
                    && let Some(before) = moves.take()
                    && !follows(&before, &order)
                {
                    self.touch(&before);
                }
                match order {
                    Order::Touch(sent) if sent.finger == Finger::Moves => moves = Some(sent),
                    Order::Touch(sent) => self.touch(&sent),
                    Order::Press(id, run, button) => {
                        if let Some(feed) = self.feed(&id, run) {
                            feed.pictures.press(button);
                        }
                    }
                    Order::Key {
                        id,
                        run,
                        key,
                        number,
                        of,
                    } => self.key((&id, run), (key, number), of),
                    Order::Forget(id, run) => {
                        if let Some(feed) = self.feed(&id, run) {
                            feed.pictures.forget_keys();
                        }
                    }
                    Order::Search(id, run, number, press) => {
                        if let Some(feed) = self.feed_mut(&id, run) {
                            feed.searches(number, press);
                        }
                    }
                    Order::Show { id, run, write } => self.show(id, run, write),
                    Order::Fit(id, run, size) => {
                        if let Some(feed) = self.feed(&id, run) {
                            feed.pictures.fit(size);
                        }
                    }
                    Order::Hide(id) => self.feeds.retain(|feed| feed.id != id),
                    Order::LookAt(ask) => self.looks_at(ask, Instant::now()),
                    Order::Kept(ask) => {
                        if let Some(feed) = self.feed_mut(&ask.id, ask.run) {
                            feed.asks_of_kept(ask);
                        }
                    }
                    Order::Handed(id, run, number) => {
                        if let Some(feed) = self.feed_mut(&id, run) {
                            feed.asks_handed(number);
                        }
                    }
                    Order::LeaveLook(number) => self.leaves_look(number),
                    Order::Look => {}
                    Order::Leave => return,
                }
            }
            if let Some(last) = moves {
                self.touch(&last);
            }
            let buffer = self.look().then_some(LOOK);
            let now = Instant::now();
            let over = self.look_on(now);
            waits = (over.map(|at| at.saturating_duration_since(now)).into_iter())
                .chain(buffer)
                .min();
        }
    }

    fn show(&mut self, id: DeviceId, run: u64, write: Write<I>) {
        self.feeds.retain(|feed| feed.id != id);
        match (self.start)(&id, Whose::Window) {
            Ok(pictures) => self.feeds.push(Feed {
                id,
                run,
                pictures,
                write,
                written: None,
                hands: None,
                keys: (0, 0),
                search: None,
                still: None,
                typing: None,
                handed: None,
                moving: false,
            }),
            Err(ended) => {
                log::info!("no live picture of a device: {ended:?}");
                (self.tell)(id, run, Came::Ended(ended));
            }
        }
    }

    /// The device of this run, if it still shows.
    fn feed(&self, id: &DeviceId, run: u64) -> Option<&Feed<I>> {
        (self.feeds.iter()).find(|feed| feed.id == *id && feed.run == run)
    }

    fn feed_mut(&mut self, id: &DeviceId, run: u64) -> Option<&mut Feed<I>> {
        (self.feeds.iter_mut()).find(|feed| feed.id == *id && feed.run == run)
    }

    /// `key`, the one of this number, unless keys were dropped since it was sent.
    fn key(&mut self, (id, run): (&DeviceId, u64), (key, number): (Typed, u64), of: u64) {
        let counts = self.forgets.load(Ordering::Acquire) == of;
        if let Some(feed) = self.feed_mut(id, run) {
            feed.keys.0 = number;
            if counts {
                feed.pictures.key(key);
            }
        }
    }

    fn touch(&self, sent: &Sent) {
        if let Some(feed) = self.feed(&sent.id, sent.run) {
            feed.pictures.touch(sent.finger, sent.at);
        }
    }

    /// Looks at each picture, and says whether one waits for a buffer.
    fn look(&mut self) -> bool {
        let (tell, mut waits) = (&self.tell, false);
        self.feeds.retain_mut(|feed| {
            let hands = feed.pictures.hands();
            if std::mem::replace(&mut feed.hands, hands) != hands {
                tell(feed.id.clone(), feed.run, Came::Hands(hands));
            }
            if let Some((number, seen)) = feed.found() {
                tell(feed.id.clone(), feed.run, Came::Elements(number, seen));
            }
            if let Some((number, there)) = feed.still_there() {
                tell(feed.id.clone(), feed.run, Came::Still(number, there));
            }
            if let Some((number, how)) = feed.typed() {
                tell(feed.id.clone(), feed.run, Came::Typed(number, how));
            }
            if let Some((number, on)) = feed.was_handed() {
                tell(feed.id.clone(), feed.run, Came::Handed(number, on));
            }
            let came = match feed.look() {
                Look::Nothing => None,
                Look::Waits => {
                    waits = true;
                    None
                }
                Look::Came(came) => Some(came),
            };
            let goes_on = !matches!(came, Some(Came::Ended(_)));
            if let Some(came) = came {
                tell(feed.id.clone(), feed.run, came);
            }
            // After an end, which drops those that waited: they were not pressed.
            let done = feed.keys.0.saturating_sub(feed.pictures.keys_wait());
            if goes_on && done > feed.keys.1 {
                feed.keys.1 = done;
                tell(feed.id.clone(), feed.run, Came::Keys(done));
            }
            goes_on
        });
        waits
    }
}

#[cfg(test)]
mod tests;
