//! An Android emulator's screen, through the interface that the emulator has for programs (ADR 0380,
//! step 3): its live picture as a [`Screen`], and the short runs of the helper ([`short`]) that
//! ask what oso may not ask itself, as only the helper sees the emulator's token.
//!
//! Must not depend on: a framework of Apple's, or `simulator`.
//!
//! - It speaks to an emulator that runs and that `found` takes, and to no other address. It starts
//!   none.
//! - The pictures come from one run of curl, at the size that oso asks for. For another size a second
//!   one starts, and the first ends once the second gave a picture, so that there is always one to show.
//!   A size asked for meanwhile waits, the newest alone: there is never a third for pictures.
//! - The emulator sends one as Android draws, and so none for a turn of a still screen. A new run begins with the
//!   picture as the device lies now, so oso asks for the same size again then.
//! - One that only watches has no hands: each new pair first lifts a finger that was left down, which may be the
//!   person's, while another helper shows the device.
//! - A thread for each run reads the pictures. Of each run one is being read, and one whole one is
//!   kept for all: three at most, of [`wire::MAX_PICTURE`] bytes each.
//! - A thread is told to go by the end of its run, and never waited for: it may wait for the lock of
//!   who ends the run.
//! - What the person's finger, the buttons and the keys do goes through `hands`, whose one run of curl is the third.

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use oso_device::channel::Channel;
use oso_device::limits::{BYTES_PER_PIXEL, Layout};
use oso_device::message::{Button, Finger, NoElements, Point, Typed};

use crate::search::Service;
use crate::serve::{News, NoScreen, Now, Screen, serve};
use crate::turn::Turn;

mod curl;
mod found;
mod hands;
mod short;
mod wire;

pub use curl::Curls;
use curl::{Failure, Out, Running};
use found::Found;
use hands::Hands;
pub use short::{Times, short_run};
use wire::Picture;

/// The sides that a picture fits in before oso said how large it shows it.
const FIRST: (u32, u32) = (1600, 1600);

/// Rows start at whole lines of the processor's cache, as a simulator's do.
const LINE: usize = 64;

/// How long a run for a new size has for its first picture before another may take its place.
const PATIENCE: Duration = Duration::from_secs(3);

/// The newest picture, and how the runs do.
#[derive(Default)]
struct Seen {
    /// The message that has it. Its bytes are used again.
    message: Vec<u8>,
    picture: Option<Picture>,
    /// Another for each picture.
    number: u64,
    /// The run whose pictures are shown, and the one that takes its place with its first. Nobody
    /// else's count, so one that was given up cannot stop the one that is shown.
    shows: u64,
    comes: Option<u64>,
    /// The runs that ended by themselves, and how.
    ended: Vec<(u64, Failure)>,
}

type Shared = Arc<Mutex<Seen>>;

fn lock(shared: &Mutex<Seen>) -> MutexGuard<'_, Seen> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A run that gives pictures.
struct Stream {
    /// Which it is. A later one has a higher number.
    number: u64,
    began: Instant,
    _running: Arc<Running>,
}

/// The screen of an emulator.
struct Emulator {
    /// It goes first, as the finger may be down. None if it only watches.
    hands: Option<Hands>,
    found: Found,
    curls: Curls,
    news: Arc<dyn Fn() + Send + Sync>,
    seen: Shared,
    /// Whose pictures are shown.
    shows: Stream,
    /// The one that is to take its place, for another size.
    comes: Option<Stream>,
    /// The number of the run that started last.
    last: u64,
    /// The size asked for last, if it waits.
    waits: Option<(u32, u32)>,
}

/// Shows the emulator whose device's ID is `id` over `channel`, until that closes or the emulator ends.
/// No run of `curls` is left then, also of a thread that hangs, and none starts any more. Without `touches` it only
/// watches.
///
/// # Errors
///
/// If oso's end does not keep to the protocol, or a thread cannot start.
pub fn show(
    channel: Channel,
    id: &str,
    home: &Path,
    curls: &Curls,
    touches: bool,
) -> io::Result<()> {
    let _ends = curls.at_the_end();
    let (id, home, curls) = (id.to_owned(), home.to_owned(), curls.clone());
    serve(channel, move |news| open(&id, &home, &curls, touches, news))
}

/// The screen of the emulator whose device's ID is `id`, of the person whose home directory `home` is.
///
/// # Errors
///
/// If it does not run or cannot be reached.
fn open(
    id: &str,
    home: &Path,
    curls: &Curls,
    touches: bool,
    news: News,
) -> Result<Box<dyn Screen>, NoScreen> {
    let found = found::one(home, id).ok_or(NoScreen::Off)?;
    let tell = Arc::new(move || news.tell());
    let hands = touches.then(|| Hands::new(found.clone(), curls.clone(), tell.clone()));
    let hands =
        (hands.transpose()).map_err(|error| NoScreen::Failed(format!("no thread: {error}")))?;
    let screen = Emulator::new(found, curls.clone(), tell, hands);
    let screen = screen.map_err(|failure| NoScreen::Failed(failure.words().into()))?;
    Ok(Box::new(screen))
}

impl Emulator {
    fn new(
        found: Found,
        curls: Curls,
        news: Arc<dyn Fn() + Send + Sync>,
        hands: Option<Hands>,
    ) -> Result<Self, Failure> {
        let seen = Shared::default();
        lock(&seen).shows = 1;
        let shows = stream(&found, &curls, (1, FIRST), &seen, &news)?;
        Ok(Self {
            hands,
            found,
            curls,
            news,
            seen,
            shows,
            comes: None,
            last: 1,
            waits: None,
        })
    }

    /// Brings the runs up to date: one that gave its first picture takes the place of the one before,
    /// and a size that waited gets its own.
    fn settle(&mut self) {
        let mut seen = lock(&self.seen);
        let shows = seen.shows;
        if let Some(comes) = self.comes.take_if(|comes| comes.number == shows) {
            seen.ended.retain(|(run, _)| *run >= shows);
            self.shows = comes;
        }
        let ended = |of: &Stream| seen.ended.iter().any(|(run, _)| *run == of.number);
        // The picture before stays.
        let failed = self.comes.take_if(|comes| ended(comes));
        let late = (self.comes.as_ref()).is_none_or(|comes| comes.began.elapsed() > PATIENCE);
        let next = if late { self.waits.take() } else { None };
        if next.is_some() {
            self.last += 1;
            seen.comes = Some(self.last);
        }
        drop(seen);
        drop(failed);
        if let Some(size) = next {
            // The place is free before the next one starts.
            self.comes = None;
            let next = (self.last, size);
            self.comes = stream(&self.found, &self.curls, next, &self.seen, &self.news).ok();
            if self.comes.is_none() {
                self.waits = Some(size);
            }
        }
    }
}

impl Screen for Emulator {
    fn now(&mut self) -> Now {
        self.settle();
        let seen = lock(&self.seen);
        let ended = seen
            .ended
            .iter()
            .find(|(run, _)| *run == self.shows.number)
            .map(|(_, failure)| *failure);
        if let Some(failure) = ended {
            return match self.found.process.runs() {
                Ok(false) => Now::Off,
                _ => Now::Unfit(failure.words()),
            };
        }
        match &seen.picture {
            Some(picture) => Now::Picture {
                width: picture.width,
                height: picture.height,
                stride: stride(picture.width),
            },
            None => Now::Nothing,
        }
    }

    fn copy(&mut self, layout: Layout, not: Option<u64>, out: &mut [u8]) -> Option<u64> {
        let seen = lock(&self.seen);
        let picture = seen.picture.as_ref().filter(|picture| {
            let its = (picture.width, picture.height, stride(picture.width));
            let wanted =
                [layout.width(), layout.height(), layout.stride()].map(|side| side as usize);
            [its.0, its.1, its.2] == wanted
        })?;
        if not != Some(seen.number) {
            let pixels = seen.message.get(picture.pixels.clone())?;
            blue_first(pixels, picture.width, layout.stride() as usize, out);
        }
        Some(seen.number)
    }

    fn fit(&mut self, width: u32, height: u32) {
        let waited = self.waits.replace((width, height)).is_some();
        self.settle();
        if self.waits.is_some() && !waited {
            // The screen is looked at when there is news. A run that stays silent gives none.
            let news = Arc::clone(&self.news);
            let _ = std::thread::Builder::new().spawn(move || {
                std::thread::sleep(PATIENCE);
                news();
            });
        }
    }

    fn hands(&mut self) -> Option<bool> {
        self.hands.as_ref()?.takes()
    }

    fn touch(&mut self, finger: Finger, at: Point) {
        let (turn, part) = (lock(&self.seen).picture.as_ref())
            .map_or((Turn::None, None), |picture| (picture.turn, picture.part));
        if let Some(hands) = &self.hands {
            hands.touch(finger, unturned(turn, at), part);
        }
    }

    fn press(&mut self, button: Button) {
        if let Some(hands) = &self.hands {
            hands.press(button);
        }
    }

    fn went(&mut self, told: Box<dyn FnOnce(bool) + Send>) {
        match &self.hands {
            Some(hands) => hands.went(told),
            None => told(false),
        }
    }

    fn key(&mut self, key: Typed) {
        if let Some(hands) = &self.hands {
            hands.key(key);
        }
    }

    fn elements(&mut self) -> Result<Box<dyn Service>, NoElements> {
        Err(NoElements::Missing)
    }
}

/// Where `at` of a picture that is turned so is on the screen itself.
fn unturned(turn: Turn, at: Point) -> Point {
    let whole = f64::from(u16::MAX);
    let (x, y) = turn.back((f64::from(at.x) / whole, f64::from(at.y) / whole));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a part from 0 to 1 of a u16's most"
    )]
    let part = |part: f64| (part * whole).round() as u16;
    Point {
        x: part(x),
        y: part(y),
    }
}

/// The bytes from a row to the next.
fn stride(width: usize) -> usize {
    (width * BYTES_PER_PIXEL as usize).next_multiple_of(LINE)
}

/// Writes `pixels`, red, green and blue, into `out` as blue, green, red and opaque, with rows of `width`
/// pixels that start `stride` bytes apart.
fn blue_first(pixels: &[u8], width: usize, stride: usize, out: &mut [u8]) {
    let rows = pixels.chunks_exact(width * wire::PIXEL);
    for (from, to) in rows.zip(out.chunks_exact_mut(stride)) {
        let (from, _) = from.as_chunks::<{ wire::PIXEL }>();
        let (to, _) = to.as_chunks_mut::<{ BYTES_PER_PIXEL as usize }>();
        for (&[red, green, blue], to) in from.iter().zip(to) {
            *to = [blue, green, red, 0xff];
        }
    }
}

/// Starts the run `number` for pictures that fit in `size`, and the thread that reads them.
fn stream(
    found: &Found,
    curls: &Curls,
    (number, size): (u64, (u32, u32)),
    seen: &Shared,
    news: &Arc<dyn Fn() + Send + Sync>,
) -> Result<Stream, Failure> {
    let (running, out) = curls.stream(found, "streamScreenshot", &wire::pictures(size))?;
    let running = Arc::new(running);
    let (its, seen, news) = (Arc::downgrade(&running), Arc::clone(seen), Arc::clone(news));
    std::thread::Builder::new()
        .spawn(move || {
            let Some(failure) = reads(out, number, &seen, &*news) else {
                return;
            };
            // Gone if somebody ended it, who knows that then.
            if let Some(running) = its.upgrade() {
                let failure = failure.unwrap_or_else(|said| Failure::of(running.ended(), &said));
                drop(running);
                lock(&seen).ended.push((number, failure));
                news();
            }
        })
        .map_err(|_| Failure::NoCurl)?;
    Ok(Stream {
        number,
        began: Instant::now(),
        _running: running,
    })
}

/// Reads the run's pictures until they end: why, or what curl said. `None` once nobody wants them.
fn reads(
    mut out: Out,
    number: u64,
    seen: &Mutex<Seen>,
    news: &(dyn Fn() + Send + Sync),
) -> Option<Result<Failure, String>> {
    let mut message = Vec::new();
    loop {
        match wire::next(&mut out.answer, &mut message, wire::MAX_PICTURE) {
            Ok(true) => {}
            Ok(false) => return Some(Err(curl::said(out.status))),
            // Cut short: curl ended, and says how.
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                return Some(Err(curl::said(out.status)));
            }
            Err(_) => return Some(Ok(Failure::Wrong)),
        }
        let Some(picture) = wire::picture(&message) else {
            return Some(Ok(Failure::Wrong));
        };
        {
            let mut seen = lock(seen);
            if seen.comes == Some(number) {
                seen.comes = None;
                seen.shows = number;
            }
            if seen.shows != number {
                return None;
            }
            std::mem::swap(&mut seen.message, &mut message);
            seen.picture = Some(picture);
            seen.number += 1;
        }
        news();
    }
}

#[cfg(test)]
mod tests;
