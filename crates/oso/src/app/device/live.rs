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
//! - Each picture asked for has a number, a `run`, which what is told of it names: what comes
//!   after its device was hidden is known by it.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

pub(super) use oso_device::client::End;
use oso_device::client::{Elements, Frame, Live, Lives, State, Why};
use oso_device::limits::FIRST_FRAME;
use oso_device::message::{Button, Finger, Point, Typed};
use oso_platform::process::Executable;
use oso_render::{LiveFrames, LiveImage, NotWritten};

use super::simctl::Udid;
use super::touch::Sent;
use elements::Search;
pub(super) use elements::{Press, Seen};

mod elements;

/// The helper's name, beside oso.
const HELPER: &str = "oso-device-helper";
/// Whether `order` is another move of the finger that `before` moved, in whose place it goes.
fn follows<I>(before: &Sent, order: &Order<I>) -> bool {
    matches!(order, Order::Touch(sent) if sent.finger == Finger::Moves
        && sent.run == before.run
        && sent.udid == before.udid)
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
    let why = match ended {
        Ended::NoHelper | Ended::Helper(End::Off | End::Gone) => return None,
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
    };
    Some(format!("No live picture: {why}"))
}

/// Writes a frame for the GPU: its size, the bytes of a row, and its rows.
type Write<I> = Box<dyn FnMut((u32, u32), u32, &[u8]) -> Result<I, NotWritten> + Send>;

enum Order<I> {
    Show {
        udid: Udid,
        run: u64,
        write: Write<I>,
    },
    Hide(Udid),
    Touch(Sent),
    Press(Udid, u64, Button),
    Key {
        udid: Udid,
        run: u64,
        key: Typed,
        number: u64,
        /// How often keys had been dropped when it was sent.
        of: u64,
    },
    /// The keys sent before this are dropped.
    Forget(Udid, u64),
    /// For the search of what can be pressed of this number, on the device of this run.
    Search(Udid, u64, u64, Press),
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
    /// Starts the thread, which gives what comes, with its device and run, to `tell`.
    ///
    /// # Errors
    ///
    /// If the thread could not start.
    pub(super) fn start(tell: impl Fn(Udid, u64, Came) + Send + 'static) -> std::io::Result<Self> {
        let (orders, queue) = channel();
        let news = orders.clone();
        let forgets = Forgets::default();
        let forgot = Arc::clone(&forgets);
        std::thread::Builder::new()
            .name("oso-device-frames".into())
            .spawn(move || Serving::new(helpers(news), Box::new(tell), forgot).run(&queue))?;
        Ok(Self(orders, forgets))
    }

    pub(super) fn freed(&self) -> Freed {
        Freed(self.0.clone())
    }

    /// Shows the device: a helper starts, whose frames go into `frames`.
    pub(super) fn show(&self, udid: Udid, run: u64, mut frames: LiveFrames) {
        let write = Box::new(move |size, stride, rows: &[u8]| frames.write(size, stride, rows));
        let _ = self.0.send(Order::Show { udid, run, write });
    }

    /// Hides the device: its helper ends.
    pub(super) fn hide(&self, udid: Udid) {
        let _ = self.0.send(Order::Hide(udid));
    }

    pub(super) fn touch(&self, sent: Sent) {
        let _ = self.0.send(Order::Touch(sent));
    }

    pub(super) fn press(&self, udid: Udid, run: u64, button: Button) {
        let _ = self.0.send(Order::Press(udid, run, button));
    }

    pub(super) fn key(&self, udid: Udid, run: u64, key: Typed, number: u64) {
        let _ = self.0.send(Order::Key {
            udid,
            run,
            key,
            number,
            of: self.1.load(Ordering::Relaxed),
        });
    }

    pub(super) fn search(&self, udid: Udid, run: u64, number: u64, press: Press) {
        let _ = self.0.send(Order::Search(udid, run, number, press));
    }

    pub(super) fn forget(&self, udid: Udid, run: u64) {
        self.1.fetch_add(1, Ordering::Release);
        let _ = self.0.send(Order::Forget(udid, run));
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        let _ = self.0.send(Order::Leave);
    }
}

/// Who looks at a frame: its version, its size, the bytes of a row, and its rows.
type See<'a> = dyn FnMut(u64, (u32, u32), u32, &[u8]) + 'a;

/// A device's live picture, as the thread reads it: [`Live`], or a test's.
trait Pictures {
    fn state(&self) -> State;
    /// Gives the newest frame to `look`.
    fn newest(&self, look: &mut See<'_>);
    fn hands(&self) -> Option<bool>;
    fn touch(&self, finger: Finger, at: Point);
    fn press(&self, button: Button);
    fn key(&self, key: Typed);
    /// How many keys the helper that runs is not done with.
    fn keys_wait(&self) -> u64;
    fn forget_keys(&self);
    fn find_elements(&self) -> Option<u32>;
    fn elements(&self, search: u32) -> Option<Elements>;
    fn look_at(&self, search: u32, at: u16) -> bool;
    fn look(&self, search: u32) -> Option<elements::Look>;
    fn leave_elements(&self, search: u32);
}

impl Pictures for Live {
    fn state(&self) -> State {
        self.state()
    }

    fn newest(&self, look: &mut See<'_>) {
        if let Some(frame) = self.newest() {
            let frame: &Frame = &frame;
            let layout = frame.layout();
            let size = (layout.width(), layout.height());
            look(frame.version(), size, layout.stride(), frame.pixels());
        }
    }

    fn hands(&self) -> Option<bool> {
        self.hands()
    }

    // One that is not sent finds a helper that ended, which is told of itself.
    fn touch(&self, finger: Finger, at: Point) {
        self.touch(finger, at);
    }

    fn press(&self, button: Button) {
        self.press(button);
    }

    fn key(&self, key: Typed) {
        self.key(key);
    }

    fn keys_wait(&self) -> u64 {
        self.keys_wait()
    }

    fn forget_keys(&self) {
        self.forget_keys();
    }

    fn find_elements(&self) -> Option<u32> {
        self.find_elements()
    }

    fn elements(&self, search: u32) -> Option<Elements> {
        self.elements(search)
    }

    fn look_at(&self, search: u32, at: u16) -> bool {
        self.look_at(search, at)
    }

    fn look(&self, search: u32) -> Option<elements::Look> {
        self.look(search)
    }

    fn leave_elements(&self, search: u32) {
        self.leave_elements(search);
    }
}

/// Starts a device's helper, or says why there is none.
type Start = Box<dyn FnMut(&Udid) -> Result<Box<dyn Pictures>, Ended>>;

/// Starts the helpers with the program beside oso, whose news go to `news`.
fn helpers<I: Send + 'static>(news: Sender<Order<I>>) -> Start {
    let mut lives: Option<Lives> = None;
    Box::new(move |udid| {
        let lives = match &mut lives {
            Some(lives) => lives,
            none => {
                let news = news.clone();
                none.insert(Lives::new(helper().ok_or(Ended::NoHelper)?, move |_| {
                    let _ = news.send(Order::Look);
                }))
            }
        };
        let xcode: OsString = (crate::app::servers::developer_dir())
            .ok_or(Ended::NoXcode)?
            .into();
        Ok(Box::new(lives.live(udid.as_str(), &xcode)))
    })
}

/// The helper beside oso's executable, where links lead.
fn helper() -> Option<Executable> {
    let path = match dev_helper() {
        Some(path) => path,
        None => (std::env::current_exe().ok()?.canonicalize().ok()?).with_file_name(HELPER),
    };
    path.is_file()
        .then(|| Executable::absolute(path).ok())
        .flatten()
}

/// A dev build's end-to-end flow's stand-in helper, at the path `OSO_DEV_DEVICE_HELPER` names.
#[cfg(feature = "dev")]
fn dev_helper() -> Option<PathBuf> {
    std::env::var_os("OSO_DEV_DEVICE_HELPER").map(PathBuf::from)
}

#[cfg(not(feature = "dev"))]
fn dev_helper() -> Option<PathBuf> {
    None
}

/// A device that shows.
struct Feed<I> {
    udid: Udid,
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

type Tell<I> = Box<dyn Fn(Udid, u64, Came<I>)>;

/// What the thread works with.
struct Serving<I> {
    start: Start,
    tell: Tell<I>,
    feeds: Vec<Feed<I>>,
    forgets: Forgets,
}

impl<I> Serving<I> {
    fn new(start: Start, tell: Tell<I>, forgets: Forgets) -> Self {
        Self {
            start,
            tell,
            forgets,
            feeds: Vec::new(),
        }
    }

    fn run(&mut self, queue: &Receiver<Order<I>>) {
        let mut waits = false;
        loop {
            let first = if waits {
                queue.recv_timeout(LOOK)
            } else {
                queue.recv().map_err(RecvTimeoutError::from)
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
                    Order::Press(udid, run, button) => {
                        if let Some(feed) = self.feed(&udid, run) {
                            feed.pictures.press(button);
                        }
                    }
                    Order::Key {
                        udid,
                        run,
                        key,
                        number,
                        of,
                    } => {
                        let counts = self.forgets.load(Ordering::Acquire) == of;
                        if let Some(feed) = self.feed_mut(&udid, run) {
                            feed.keys.0 = number;
                            if counts {
                                feed.pictures.key(key);
                            }
                        }
                    }
                    Order::Forget(udid, run) => {
                        if let Some(feed) = self.feed(&udid, run) {
                            feed.pictures.forget_keys();
                        }
                    }
                    Order::Search(udid, run, number, press) => {
                        if let Some(feed) = self.feed_mut(&udid, run) {
                            feed.searches(number, press);
                        }
                    }
                    Order::Show { udid, run, write } => self.show(udid, run, write),
                    Order::Hide(udid) => self.feeds.retain(|feed| feed.udid != udid),
                    Order::Look => {}
                    Order::Leave => return,
                }
            }
            if let Some(last) = moves {
                self.touch(&last);
            }
            waits = self.look();
        }
    }

    fn show(&mut self, udid: Udid, run: u64, write: Write<I>) {
        self.feeds.retain(|feed| feed.udid != udid);
        match (self.start)(&udid) {
            Ok(pictures) => self.feeds.push(Feed {
                udid,
                run,
                pictures,
                write,
                written: None,
                hands: None,
                keys: (0, 0),
                search: None,
                moving: false,
            }),
            Err(ended) => {
                log::info!("no live picture of a device: {ended:?}");
                (self.tell)(udid, run, Came::Ended(ended));
            }
        }
    }

    /// The device of this run, if it still shows.
    fn feed(&self, udid: &Udid, run: u64) -> Option<&Feed<I>> {
        (self.feeds.iter()).find(|feed| feed.udid == *udid && feed.run == run)
    }

    fn feed_mut(&mut self, udid: &Udid, run: u64) -> Option<&mut Feed<I>> {
        (self.feeds.iter_mut()).find(|feed| feed.udid == *udid && feed.run == run)
    }

    fn touch(&self, sent: &Sent) {
        if let Some(feed) = self.feed(&sent.udid, sent.run) {
            feed.pictures.touch(sent.finger, sent.at);
        }
    }

    /// Looks at each picture, and says whether one waits for a buffer.
    fn look(&mut self) -> bool {
        let (tell, mut waits) = (&self.tell, false);
        self.feeds.retain_mut(|feed| {
            let hands = feed.pictures.hands();
            if std::mem::replace(&mut feed.hands, hands) != hands {
                tell(feed.udid.clone(), feed.run, Came::Hands(hands));
            }
            if let Some((number, seen)) = feed.found() {
                tell(feed.udid.clone(), feed.run, Came::Elements(number, seen));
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
                tell(feed.udid.clone(), feed.run, came);
            }
            // After an end, which drops those that waited: they were not pressed.
            let done = feed.keys.0.saturating_sub(feed.pictures.keys_wait());
            if goes_on && done > feed.keys.1 {
                feed.keys.1 = done;
                tell(feed.udid.clone(), feed.run, Came::Keys(done));
            }
            goes_on
        });
        waits
    }
}

#[cfg(test)]
mod tests;
