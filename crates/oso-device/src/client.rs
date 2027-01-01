//! oso's side of the live pictures (ADR 0357, steps 2 to 5): one [`Live`] a device, however
//! many ask for it, each with a thread, `oso-device-live`, that starts the helper, checks what it
//! says, copies its frames out and keeps the newest.
//!
//! Must not depend on: a window, a buffer, the UI thread or what a picture is drawn with.
//!
//! - [`Live::newest`] gives the newest whole frame at any time, also long after it came, as a
//!   still screen sends no other. A frame that comes takes its place; nothing piles up.
//! - The one who hears of news looks for it with [`Live::newest`] and [`Live::state`]. There is no
//!   second word of news before one of them was called.
//! - A helper that ends early, says a wrong thing or gives no frame in time is started again, at
//!   most [`EARLY_ENDS`] times in a row. A device that is off or gone, a part this Xcode does not
//!   have, and a helper of another build are ends at once. After an end nothing is started until
//!   [`Live::again`], and there is no newest frame: an old picture is never taken for the device
//!   as it is.
//! - A touch or a press goes to the helper that runs, if it said that the device takes them, and
//!   is lost otherwise: none is kept for later, when the screen may show something else.
//! - So does a key. How many the helper is not done with is counted, and starts at none with each
//!   helper.
//! - How large the picture shows is kept, and each helper is told it after its hello: the newest size
//!   alone, and last ([`Live::fit`]).
//! - When the last [`Live`] of a device goes, its helper is killed at once, without a wait: the
//!   thread reaps it. Only one whose device takes touches has [`GRACE`] to end by itself, as a
//!   finger may be down, or its end be on the way: such a helper lifts it first.
//! - Each helper leads a process group of its own, and the whole group is killed, before the helper is
//!   reaped: what a helper started, as `curl` for an emulator, ends with it, also if the helper had ended
//!   by itself (ADR 0380). If oso is killed nobody does that: the helper ends as its channel closes.

use std::ffi::{OsStr, OsString};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use oso_platform::control::ControlStream;
use oso_platform::process::{Child, Executable, PassedFd, Signal, Sink, Source, Spawn, spawn};

use crate::channel::Channel;
use crate::limits::{EARLY, EARLY_ENDS, FIRST_FRAME, Layout};
use crate::message::{Asked, Button, Finger, Point, Typed, Words};

mod elements;
mod fit;
mod handed;
mod names;
mod serve;
mod typing;

pub use elements::{Elements, Found, Look};
pub use handed::Handed;
pub use names::{Names, Things};
pub use typing::Typing;

/// A whole frame of a device's.
#[derive(Debug)]
pub struct Frame {
    version: u64,
    layout: Layout,
    pixels: Vec<u8>,
}

impl Frame {
    /// Higher than every frame's before it, of the same [`Live`].
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Its size, and how its rows lie.
    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Its rows from the top, in BGRA, [`Layout::frame_len`] bytes.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

/// How a live picture does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// The helper starts, or starts again: the newest frame is an older helper's, if there is one.
    Starting,
    /// Frames come, or the screen is still.
    Live,
    /// There is no live picture until [`Live::again`].
    Ended(End),
}

/// Why there is no live picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// The device is off.
    Off,
    /// There is no such device any more.
    Gone,
    /// This Xcode does not have the part of this name, which the helper needs.
    Missing(Words),
    /// The helper is of another build than oso, which must be started again.
    Mismatch,
    /// The helper could not be started, for this reason.
    NotStarted(String),
    /// It ended early [`EARLY_ENDS`] times in a row, the last time so.
    Broken(Why),
}

/// How a helper ended, which another might not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// It said why, in words of its own.
    Said(Words),
    /// It gave no frame in time.
    NoFrame,
    /// It ended, and said nothing.
    Died,
    /// It broke the protocol.
    Wrong,
    /// oso could not make the memory for its frames.
    NoMemory,
}

/// Called with a device's UDID or ID when there is news of its live picture, on the picture's thread.
type Tell = dyn Fn(&str) + Send + Sync;

/// Starts a helper for the simulator of this UDID with this Xcode, or for the emulator of this ID with
/// none, which may be one that only watches: its process, and oso's end of its channel. A test's helper is a
/// thread, and has no process.
type Launch =
    dyn Fn(&str, Option<&OsStr>, bool) -> io::Result<(Option<Child>, ControlStream)> + Send + Sync;

/// How long a helper that may hold a finger down has to lift it once oso closed its channel: long, as
/// it may get no time on a busy Mac. It goes by itself a little before that.
const GRACE: Duration = Duration::from_secs(3);

/// A helper's times, which a test shortens.
#[derive(Debug, Clone, Copy)]
struct Times {
    /// From its start to its first frame, and from a new size to a frame of it.
    first_frame: Duration,
    /// An end within this of its start is early.
    early: Duration,
}

/// The live pictures of all devices.
pub struct Lives {
    launch: Arc<Launch>,
    tell: Arc<Tell>,
    times: Times,
    known: Vec<Weak<Held>>,
}

impl Lives {
    /// Those `program`, the helper, gives. `tell` is called with a device's UDID or ID when there is
    /// news of it, on a thread of its own: it only wakes who looks.
    pub fn new(program: Executable, tell: impl Fn(&str) + Send + Sync + 'static) -> Self {
        let launch = move |id: &str, xcode: Option<&OsStr>, watches: bool| {
            let args = arguments(id, xcode, watches);
            launch(&program, &args).map(|(child, stream)| (Some(child), stream))
        };
        Self {
            launch: Arc::new(launch),
            tell: Arc::new(tell),
            times: Times {
                first_frame: FIRST_FRAME,
                early: EARLY,
            },
            known: Vec::new(),
        }
    }

    /// The live picture of the simulator `udid`: the one there is, also when it ended, or a new one,
    /// whose helper starts now with the frameworks of the Xcode at `xcode`.
    pub fn live(&mut self, udid: &str, xcode: &OsStr) -> Live {
        self.of(udid, Some(xcode))
    }

    /// The same of the Android emulator whose device's ID is `id`, which runs already (ADR 0380).
    pub fn emulator(&mut self, id: &str) -> Live {
        self.of(id, None)
    }

    /// A live picture of that emulator for one look, in the size it comes in by itself and as the device is
    /// now: another than the one there may be, by a helper that only watches and never touches the device.
    pub fn watch_emulator(&self, id: &str) -> Live {
        self.new_one(id, None, true)
    }

    fn of(&mut self, id: &str, xcode: Option<&OsStr>) -> Live {
        self.known.retain(|held| held.strong_count() > 0);
        let known = self.known.iter().filter_map(Weak::upgrade);
        // An emulator's ID may read as a UDID.
        let same = |held: &Arc<Held>| held.0.id == id && held.0.emulator == xcode.is_none();
        if let Some(held) = known.into_iter().find(same) {
            return Live(held);
        }
        let live = self.new_one(id, xcode, false);
        self.known.push(Arc::downgrade(&live.0));
        live
    }

    fn new_one(&self, id: &str, xcode: Option<&OsStr>, watches: bool) -> Live {
        let shared = Arc::new(Shared {
            id: id.to_owned(),
            emulator: xcode.is_none(),
            watches,
            launch: Arc::clone(&self.launch),
            tell: Arc::clone(&self.tell),
            times: self.times,
            seen: Mutex::new(Seen::default()),
            writes: Mutex::new(()),
        });
        let held = Arc::new(Held(shared));
        start(&held.0, xcode);
        Live(held)
    }
}

/// A device's live picture. The helper ends when the last clone of it goes.
#[derive(Clone)]
pub struct Live(Arc<Held>);

impl Live {
    /// The simulator's UDID, or the ID of the emulator's device.
    pub fn id(&self) -> &str {
        &self.0.0.id
    }

    /// The newest whole frame; `None` before the first, and after an end.
    pub fn newest(&self) -> Option<Arc<Frame>> {
        let mut seen = self.0.0.seen();
        seen.told = false;
        seen.newest.clone()
    }

    /// How it does.
    pub fn state(&self) -> State {
        let mut seen = self.0.0.seen();
        seen.told = false;
        seen.state.clone()
    }

    /// Whether the device takes touches and presses; `None` while that is not known.
    pub fn hands(&self) -> Option<bool> {
        let mut seen = self.0.0.seen();
        seen.told = false;
        seen.hands
    }

    /// The finger does this at this point of the newest frame. Whether it was sent. It may wait
    /// for a helper that reads nothing, so it is not for the UI thread.
    pub fn touch(&self, finger: Finger, at: Point) -> bool {
        self.0.0.ask(Asked::Touch { finger, at })
    }

    /// Presses `button` and lets it go, as [`Self::touch`] does its part.
    pub fn press(&self, button: Button) -> bool {
        self.0.0.ask(Asked::Press(button))
    }

    /// Presses the key and lets it go, as [`Self::touch`] does its part.
    pub fn key(&self, key: Typed) -> bool {
        self.0.0.ask(Asked::Key(key))
    }

    /// How many keys the helper that runs got and is not done with.
    pub fn keys_wait(&self) -> u64 {
        let mut seen = self.0.0.seen();
        seen.told = false;
        seen.keys
    }

    /// Has the helper drop the keys it has not begun, if any wait.
    pub fn forget_keys(&self) {
        if self.keys_wait() > 0 {
            self.0.0.ask(Asked::Forget);
        }
    }

    /// Tries again after an end, a simulator's with the frameworks of the Xcode at `xcode`. Nothing
    /// while it has not ended.
    pub fn again(&self, xcode: &OsStr) {
        let shared = &self.0.0;
        {
            let mut seen = shared.seen();
            if !matches!(seen.state, State::Ended(_)) {
                return;
            }
            seen.state = State::Starting;
        }
        start(shared, (!shared.emulator).then_some(xcode));
    }
}

/// What the clones of a [`Live`] hold together. Its thread holds only what is in it, so that it
/// goes with the last of them.
struct Held(Arc<Shared>);

impl Drop for Held {
    fn drop(&mut self) {
        let mut seen = self.0.seen();
        seen.closed = true;
        let touches = seen.hands == Some(true);
        if let Some(running) = &mut seen.running {
            if touches {
                running.stream.shutdown();
            } else {
                running.end();
            }
        }
    }
}

/// What a [`Live`] and its thread share.
struct Shared {
    /// The simulator's UDID, or the ID of the emulator's device.
    id: String,
    emulator: bool,
    /// Its helper only watches.
    watches: bool,
    launch: Arc<Launch>,
    tell: Arc<Tell>,
    times: Times,
    seen: Mutex<Seen>,
    /// Held while a message is written to the helper, so that no two are mixed. Never taken with
    /// `seen` held.
    writes: Mutex<()>,
}

struct Seen {
    state: State,
    newest: Option<Arc<Frame>>,
    /// Whether the device takes touches, as the helper that runs said.
    hands: Option<bool>,
    /// How many keys the helper that runs is not done with.
    keys: u64,
    /// The search of its screen that is not over, and the number of the last one.
    search: Option<elements::Search>,
    searches: u32,
    /// The same of a look for names.
    names: Option<names::Looks>,
    looks: u32,
    /// The last question whether a touch went on, and its answer.
    handed: Option<(u32, Handed)>,
    asks: u32,
    /// How large the picture shows, as last asked for, and whether the helper that runs said its hello
    /// and so may be told.
    fits: Option<(u32, u32)>,
    greeted: bool,
    /// The newest version given, also when its frame is gone.
    version: u64,
    /// News was told, and nobody has looked yet.
    told: bool,
    /// The last [`Live`] went.
    closed: bool,
    /// The helper that runs, which its thread takes out again before it reaps it.
    running: Option<Running>,
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            state: State::Starting,
            newest: None,
            hands: None,
            keys: 0,
            search: None,
            searches: 0,
            names: None,
            looks: 0,
            handed: None,
            asks: 0,
            fits: None,
            greeted: false,
            version: 0,
            told: false,
            closed: false,
            running: None,
        }
    }
}

/// A helper that runs, as far as ending it from another thread needs.
struct Running {
    child: Option<Child>,
    stream: ControlStream,
}

impl Running {
    /// Waits until it ended by itself, for [`GRACE`] at most. Its channel is closed.
    fn goes(&mut self) {
        let until = Instant::now() + GRACE;
        while let Some(child) = &mut self.child
            && matches!(child.exited(), Ok(false))
            && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Ends it and what it started, so that a read of its channel ends too. It waits for nothing.
    fn end(&mut self) {
        self.stream.shutdown();
        if let Some(child) = &mut self.child {
            // It is not reaped yet, so the group's number is still its own.
            let _ = child.signal_group(Signal::Kill);
        }
    }
}

impl Shared {
    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes what is seen, and tells of it if nobody was told of news they have not seen yet.
    /// What `change` gives back is dropped after the lock.
    fn change<T>(&self, change: impl FnOnce(&mut Seen) -> T) -> T {
        let (changed, tell) = {
            let mut seen = self.seen();
            let changed = change(&mut seen);
            let tell = !seen.told && !seen.closed;
            seen.told |= tell;
            (changed, tell)
        };
        if tell {
            (self.tell)(&self.id);
        }
        changed
    }

    /// Sends the helper `asked`, if the device takes it. Whether it was sent. Keys and a search are
    /// forgotten also by a helper whose device takes no touch any more, as it may take some again.
    fn ask(&self, asked: Asked) -> bool {
        let stream = {
            let mut seen = self.seen();
            let ends = matches!(
                asked,
                Asked::Forget
                    | Asked::Leave { .. }
                    | Asked::LeaveNames { .. }
                    | Asked::StopTyping { .. }
            );
            // To look takes no touch, only a screen that is there.
            let looks = matches!(asked, Asked::Names { .. }) && seen.state == State::Live;
            let takes = ends || looks || seen.hands == Some(true);
            let running = seen.running.as_ref().filter(|_| takes);
            let stream = running.and_then(|running| running.stream.try_clone().ok());
            // Counted first, as the helper may be done with it before the write returns.
            seen.keys += u64::from(stream.is_some() && matches!(asked, Asked::Key(_)));
            stream
        };
        let Some(channel) = stream.and_then(|stream| Channel::new(stream).ok()) else {
            return false;
        };
        let _writes = self.writes.lock().unwrap_or_else(PoisonError::into_inner);
        let sent = channel.ask(asked).is_ok();
        if !sent {
            // Half a message may be there: the picture's thread sees the end, and starts another.
            channel.stream().shutdown();
        }
        sent
    }

    /// `end` is how it does from now on, with no frame left.
    fn ends(&self, end: End) {
        drop(self.change(|seen| {
            seen.state = State::Ended(end);
            seen.newest.take()
        }));
    }
}

/// Starts the thread of `shared`'s picture.
fn start(shared: &Arc<Shared>, xcode: Option<&OsStr>) {
    let (its, xcode) = (Arc::clone(shared), xcode.map(OsStr::to_owned));
    let thread = std::thread::Builder::new().name("oso-device-live".into());
    if let Err(error) = thread.spawn(move || run(&its, xcode.as_deref())) {
        shared.ends(End::NotStarted(error.to_string()));
    }
}

/// How a helper's turn ended.
#[derive(Debug, PartialEq, Eq)]
enum Turn {
    /// The last [`Live`] went.
    Closed,
    /// No other helper is started.
    Over(End),
    /// Another might do better.
    Again(Why),
}

/// Runs helpers one after another until the picture ends.
fn run(shared: &Shared, xcode: Option<&OsStr>) {
    let mut ends = 0;
    loop {
        let started = Instant::now();
        let why = match turn(shared, xcode, started) {
            Turn::Closed => return,
            Turn::Over(end) => return shared.ends(end),
            Turn::Again(why) => why,
        };
        ends = if started.elapsed() < shared.times.early {
            ends + 1
        } else {
            0
        };
        if ends >= EARLY_ENDS {
            return shared.ends(End::Broken(why));
        }
        shared.change(|seen| seen.state = State::Starting);
    }
}

/// One helper's turn, from its start until it is reaped.
fn turn(shared: &Shared, xcode: Option<&OsStr>, started: Instant) -> Turn {
    let launched = (shared.launch)(&shared.id, xcode, shared.watches)
        .and_then(|(child, stream)| Ok((stream.try_clone()?, Running { child, stream })));
    let (stream, mut running) = match launched {
        Ok(launched) => launched,
        Err(error) => return Turn::Over(End::NotStarted(error.to_string())),
    };
    {
        let mut seen = shared.seen();
        if seen.closed {
            running.end();
        }
        seen.running = Some(running);
    }
    let turn = serve::serve(shared, stream, started + shared.times.first_frame);
    let (running, closed, touches) = {
        let mut seen = shared.seen();
        let touches = seen.hands.take() == Some(true);
        seen.keys = 0;
        seen.greeted = false;
        (seen.search, seen.names, seen.handed) = (None, None, None);
        (seen.running.take(), seen.closed, touches)
    };
    if let Some(mut running) = running {
        if closed && touches {
            running.goes();
        }
        running.end();
        if let Some(child) = &mut running.child {
            let _ = child.wait();
        }
    }
    if closed { Turn::Closed } else { turn }
}

/// What the helper is asked for: a simulator with this Xcode, or an emulator, which it may only watch.
fn arguments(id: &str, xcode: Option<&OsStr>, watches: bool) -> Vec<OsString> {
    let how = if watches { "watch" } else { "show" };
    match xcode {
        Some(xcode) => vec![id.into(), xcode.to_owned()],
        None => vec!["emulator".into(), how.into(), id.into()],
    }
}

/// `program`'s process with `args`, and oso's end of its channel.
fn launch(program: &Executable, args: &[OsString]) -> io::Result<(Child, ControlStream)> {
    use std::os::fd::AsFd;

    let (ours, theirs) = ControlStream::pair()?;
    let child = spawn(&Spawn {
        executable: program,
        args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: true,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: Some(PassedFd::new(theirs.as_fd())),
        args_logged: true,
    })?;
    Ok((child, ours))
}

#[cfg(test)]
mod tests;
