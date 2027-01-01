//! A person's finger, presses and keys on their way to an Android emulator (ADR 0380, step 4): one run of
//! curl that stays open, and a thread that writes to it.
//!
//! Must not depend on: a picture, or oso's channel. It is told what the finger does.
//!
//! - All goes through one call, in its order: a press or a key never overtakes a finger.
//! - A key is a whole press in one write, so that a call that is lost leaves none down. No key is written
//!   anywhere else.
//! - Nothing goes right behind a key: a device that got 60 presses at once lost most of them. A key that comes
//!   after a pause waits for nothing.
//! - Who sends waits for nothing. While many wait, moves are left out, and never a down, an up, a press or a key.
//! - **A finger that went down comes up.** The interface keeps one that nobody lifts for 120 s. So it is lifted
//!   as this goes, and first of all in every new call: another helper may have been killed with it down.
//! - A call that ends is followed by another after a while. Until then the device takes no touch, and a finger
//!   that was down stays out until it goes down again.
//! - Whether a press went on is asked here ([`Hands::went`]): it did if its call took it and goes on for a moment
//!   after. Of one that was left out, or whose call ended, the answer is no.
//! - The look at who listens is before each call, as before all others ([`Curls`]).

use std::io::{self, Write};
use std::process::ChildStdin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use oso_device::message::{Button, Finger, Point, Typed};

use super::curl::{Curls, Failure, Running};
use super::found::Found;
use super::wire::{self, Part, framed};

/// How long a call has to fail before it counts as taken.
const TAKEN: Duration = Duration::from_millis(200);

/// How long after a call's end the next one starts, and how long at most after several in a row.
const PAUSE: Duration = Duration::from_secs(1);
const MOST_PAUSE: Duration = Duration::from_secs(30);

/// A call that lasted so long was a good one.
const GOOD: Duration = Duration::from_secs(10);

/// How long a call has to go on after it was asked whether it took a press, before the answer is yes. oso waits a second.
const LASTS: Duration = Duration::from_millis(100);

/// How long the last words have to get out as this goes.
const GOES: Duration = Duration::from_millis(500);

/// How long after a key the next thing goes at the earliest. A held key repeats more slowly on a Mac, so none falls behind.
const KEY_PAUSE: Duration = Duration::from_millis(20);

/// The most that wait before moves are left out.
const MOST_WAIT: usize = 256;

/// What the thread is told.
enum What {
    /// At a point of the whole screen, or of the part that a folded device shows.
    Finger(Finger, Point, Option<Part>),
    Press(Button),
    Key(Typed),
    /// Whether the last finger's up, or press, went on.
    Went(Answer),
    /// The call of this number has ended.
    Ended(u64),
    /// Nobody touches it any more.
    Leaves,
}

/// Who is told whether it went on: no, unless somebody says yes.
struct Answer(Option<Box<dyn FnOnce(bool) + Send>>);

impl Answer {
    fn yes(mut self) {
        if let Some(told) = self.0.take() {
            told(true);
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(told) = self.0.take() {
            told(false);
        }
    }
}

/// The way to an emulator's screen and buttons. Dropping it lifts the finger.
pub(super) struct Hands {
    to: Sender<What>,
    waiting: Arc<AtomicUsize>,
    takes: Arc<Mutex<Option<bool>>>,
    gone: Receiver<()>,
}

impl Hands {
    /// To `found`. It tells `news` when the emulator takes touches, and when it no longer does.
    pub(super) fn new(
        found: Found,
        curls: Curls,
        news: Arc<dyn Fn() + Send + Sync>,
    ) -> io::Result<Self> {
        let ((to, from), (goes, gone)) = (channel(), channel());
        let (waiting, takes) = (Arc::<AtomicUsize>::default(), Arc::default());
        let hand = Hand {
            found,
            curls,
            news,
            to: to.clone(),
            from,
            waiting: Arc::clone(&waiting),
            takes: Arc::clone(&takes),
            screen: None,
            finger: None,
            went: false,
            calls: 0,
        };
        std::thread::Builder::new().spawn(move || {
            hand.works();
            let _ = goes.send(());
        })?;
        Ok(Self {
            to,
            waiting,
            takes,
            gone,
        })
    }

    /// Whether the emulator takes touches; `None` while that is not known.
    pub(super) fn takes(&self) -> Option<bool> {
        *self.takes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `at` is a point of the screen as it is not turned, or of this `part` of it while the device is folded.
    pub(super) fn touch(&self, finger: Finger, at: Point, part: Option<Part>) {
        let many = self.waiting.load(Ordering::Relaxed) >= MOST_WAIT;
        if !(many && finger == Finger::Moves) {
            self.tell(What::Finger(finger, at, part));
        }
    }

    pub(super) fn press(&self, button: Button) {
        self.tell(What::Press(button));
    }

    pub(super) fn key(&self, key: Typed) {
        self.tell(What::Key(key));
    }

    /// Says in `told` whether the last finger's up, or press, went on, once that is known.
    pub(super) fn went(&self, told: Box<dyn FnOnce(bool) + Send>) {
        self.tell(What::Went(Answer(Some(told))));
    }

    fn tell(&self, what: What) {
        self.waiting.fetch_add(1, Ordering::Relaxed);
        // It fails only once the thread is gone, and with it the emulator.
        let _ = self.to.send(what);
    }
}

impl Drop for Hands {
    fn drop(&mut self) {
        self.tell(What::Leaves);
        let _ = self.gone.recv_timeout(GOES);
    }
}

/// How a call was over for this side.
#[derive(PartialEq, Eq)]
enum Over {
    /// The call ended. Another may follow.
    Lost,
    /// Nobody touches it any more.
    Left,
}

/// The thread's.
struct Hand {
    found: Found,
    curls: Curls,
    news: Arc<dyn Fn() + Send + Sync>,
    /// For the end of a call.
    to: Sender<What>,
    from: Receiver<What>,
    waiting: Arc<AtomicUsize>,
    takes: Arc<Mutex<Option<bool>>>,
    /// The size of the whole screen, of an open device, once it is known.
    screen: Option<(u32, u32)>,
    /// Where the finger is, while it is down.
    finger: Option<(u32, u32)>,
    /// The last finger's up, or press, went into the call there is.
    went: bool,
    calls: u64,
}

impl Hand {
    fn works(mut self) {
        let mut pause = PAUSE;
        loop {
            let began = Instant::now();
            let ready = self.knows_the_screen().is_ok();
            // What came while the last call was gone is too late.
            if self.rests(Duration::ZERO) == Over::Left {
                return;
            }
            let over = match ready.then(|| self.opens()) {
                Some(Ok((running, asks))) => self.passes_on(&running, asks),
                Some(Err(_)) | None => Over::Lost,
            };
            // The screen says that the emulator went.
            if over == Over::Left || matches!(self.found.process.runs(), Ok(false)) {
                return;
            }
            self.says(false);
            if began.elapsed() > GOOD {
                pause = PAUSE;
            }
            if self.rests(pause) == Over::Left {
                return;
            }
            pause = (pause * 2).min(MOST_PAUSE);
        }
    }

    /// Asks once for the size of the screen. While the device is folded its picture does not say that of the whole,
    /// so what the emulator says of its hardware does, or else nothing is touched until it is open.
    fn knows_the_screen(&mut self) -> Result<(), Failure> {
        if self.screen.is_none() {
            let answer = (self.curls).call_for(&self.found, "getScreenshot", &[], wire::MAX_PNG)?;
            // There is no picture while its display is off.
            let mut screen = wire::screen(&answer);
            if wire::is_folded(&answer) {
                screen = wire::whole_screen(&self.curls.call(&self.found, "getStatus", &[])?);
            }
            self.screen = Some(screen.ok_or(Failure::Wrong)?);
        }
        Ok(())
    }

    /// Starts a call, whose end is told to this too.
    fn opens(&mut self) -> Result<(Running, ChildStdin), Failure> {
        let (running, asks, out) = self.curls.input(&self.found, "streamInputEvent")?;
        self.calls += 1;
        let (number, to) = (self.calls, self.to.clone());
        std::thread::Builder::new()
            .spawn(move || {
                // Its one answer comes at its end.
                let mut answer = out.answer;
                let _ = io::copy(&mut answer, &mut io::sink());
                let _ = to.send(What::Ended(number));
            })
            .map_err(|_| Failure::NoCurl)?;
        Ok((running, asks))
    }

    /// Passes on what comes, until the call ends or nobody is there. `running` goes after it.
    fn passes_on(&mut self, _running: &Running, mut asks: ChildStdin) -> Over {
        let left_down = self.finger.take().unwrap_or_default();
        if write(&mut asks, &[wire::finger(left_down, false)]).is_err() {
            return Over::Lost;
        }
        self.went = false;
        // When it counts as taken, and who is told then that a press went on.
        let mut opens = Some(Instant::now() + TAKEN);
        let mut asked: Option<(Answer, Instant)> = None;
        let mut last_key = None;
        loop {
            let due = (opens.into_iter())
                .chain(asked.as_ref().map(|(_, at)| *at))
                .min();
            let wait = due.map_or(Duration::MAX, |at| {
                at.saturating_duration_since(Instant::now())
            });
            let what = match self.from.recv_timeout(wait) {
                Ok(What::Went(answer)) => {
                    self.waiting.fetch_sub(1, Ordering::Relaxed);
                    asked = self.went.then(|| (answer, Instant::now() + LASTS));
                    continue;
                }
                Ok(what) => what,
                Err(RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    if opens.take_if(|at| now >= *at).is_some() {
                        self.says(true);
                    }
                    if let Some((answer, _)) = asked.take_if(|(_, at)| now >= *at) {
                        answer.yes();
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return Over::Left,
            };
            let is_key = matches!(what, What::Key(_));
            let ends = matches!(what, What::Finger(Finger::Up, ..) | What::Press(_));
            let messages = match self.hears(what) {
                Heard::Says(messages) => messages,
                Heard::Nothing => continue,
                Heard::Over(Over::Lost) => return Over::Lost,
                Heard::Over(Over::Left) => {
                    self.leaves(asks);
                    return Over::Left;
                }
            };
            std::thread::sleep(still_to_wait(last_key, Instant::now()));
            if write(&mut asks, &messages).is_err() {
                return Over::Lost;
            }
            if is_key {
                last_key = Some(Instant::now());
            } else {
                self.went = ends;
            }
        }
    }

    /// What `what` means for the call there is.
    fn hears(&mut self, what: What) -> Heard {
        match what {
            What::Ended(number) if number == self.calls => return Heard::Over(Over::Lost),
            What::Ended(_) => return Heard::Nothing,
            What::Finger(..) | What::Press(_) | What::Key(_) | What::Went(_) | What::Leaves => {
                self.waiting.fetch_sub(1, Ordering::Relaxed);
            }
        }
        match what {
            What::Finger(finger, at, part) => {
                let at = self.on_screen(at, part);
                match (finger, self.finger) {
                    (Finger::Down, _) | (Finger::Moves, Some(_)) => self.finger = Some(at),
                    (Finger::Up, Some(_)) => self.finger = None,
                    (Finger::Moves | Finger::Up, None) => return Heard::Nothing,
                }
                Heard::Says(vec![wire::finger(at, finger != Finger::Up)])
            }
            What::Key(key) => Heard::Says(wire::typed(key)),
            What::Press(button) => Heard::Says(vec![wire::pressed(match button {
                Button::Home => "GoHome",
                Button::Lock => "Power",
                Button::Back => "GoBack",
                Button::Recents => "AppSwitch",
            })]),
            What::Leaves => Heard::Over(Over::Left),
            What::Ended(_) | What::Went(_) => Heard::Nothing,
        }
    }

    /// The last words: the finger comes up, and curl has a moment to say it.
    fn leaves(&mut self, mut asks: ChildStdin) {
        if let Some(at) = self.finger.take() {
            let _ = write(&mut asks, &[wire::finger(at, false)]);
        }
        // curl ends once all of its input is sent and answered.
        drop(asks);
        let until = Instant::now() + GOES;
        while let Ok(what) =
            (self.from).recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            if matches!(what, What::Ended(number) if number == self.calls) {
                break;
            }
        }
    }

    /// Waits for `pause` with no call. What came by then is of a finger that nobody feels, and is left out.
    fn rests(&mut self, pause: Duration) -> Over {
        let until = Instant::now() + pause;
        loop {
            match (self.from).recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(What::Leaves) | Err(RecvTimeoutError::Disconnected) => return Over::Left,
                Ok(What::Ended(_)) => {}
                Ok(What::Finger(..) | What::Press(_) | What::Key(_) | What::Went(_)) => {
                    self.waiting.fetch_sub(1, Ordering::Relaxed);
                }
                Err(RecvTimeoutError::Timeout) => return Over::Lost,
            }
        }
    }

    /// `at` as the emulator takes it: in the pixels of the whole screen, of which a folded device shows this `part`.
    /// One that does not fit in there is the outer screen of a Pixel Fold. The protocol says that a place counts in
    /// its own pixels, but a trial showed that the emulator measures it by the whole screen's too.
    fn on_screen(&self, at: Point, part: Option<Part>) -> (u32, u32) {
        let whole = self.screen.unwrap_or((1, 1));
        let inside = |part: &Part| {
            let end = |at: u32, size: u32| u64::from(at) + u64::from(size);
            end(part.at.0, part.size.0) <= whole.0.into()
                && end(part.at.1, part.size.1) <= whole.1.into()
        };
        let part = part.filter(inside).unwrap_or(Part {
            at: (0, 0),
            size: whole,
        });
        let (width, height) = part.size;
        let along = |part: u16, side: u32| {
            let along = u64::from(part) * u64::from(side - 1) / u64::from(u16::MAX);
            u32::try_from(along).unwrap_or(0)
        };
        (
            part.at.0 + along(at.x, width),
            part.at.1 + along(at.y, height),
        )
    }

    fn says(&self, takes: bool) {
        let before = (self.takes.lock().unwrap_or_else(PoisonError::into_inner)).replace(takes);
        if before != Some(takes) {
            (self.news)();
        }
    }
}

/// What comes of what the thread is told.
enum Heard {
    /// These messages, all at once.
    Says(Vec<Vec<u8>>),
    Nothing,
    Over(Over),
}

/// How long what is to go now still waits for the last key.
fn still_to_wait(last_key: Option<Instant>, now: Instant) -> Duration {
    last_key.map_or(Duration::ZERO, |last| {
        KEY_PAUSE.saturating_sub(now.saturating_duration_since(last))
    })
}

fn write(asks: &mut ChildStdin, messages: &[Vec<u8>]) -> io::Result<()> {
    let framed: Vec<Vec<u8>> = messages.iter().map(|message| framed(message)).collect();
    asks.write_all(&framed.concat())
}

#[cfg(test)]
mod tests;
