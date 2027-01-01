//! The helper's life with oso's real client (ADR 0357, step 2). This program is both: started by
//! cargo it is the test, in oso's place; started by the client, with a device's UDID and an
//! Xcode's path, it is the helper, whose channel is its descriptor 3 as the real one's. Its screen
//! is made up, and the UDID says which. It loads no framework and touches no simulator.
//!
//! Must not depend on: the test harness, which would run in the helper too.

fn main() {
    #[cfg(unix)]
    unix::main();
}

#[cfg(unix)]
mod unix {
    use std::ffi::OsStr;
    use std::io::{BufRead, BufReader, Write};
    use std::os::fd::AsFd;
    use std::path::Path;
    use std::sync::mpsc::{Receiver, channel};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use oso_device::channel::Channel;
    use oso_device::client::{End, Live, Lives, State};
    use oso_device::limits::Layout;
    use oso_device::message::{Asked, Button, Finger, NoElements, Point, Told, Typed, Words};
    use oso_platform::control::ControlStream;
    use oso_platform::process::{
        Child, Executable, PassedFd, Sink, Source, Spawn, end_now, spawn, start_time,
    };

    use oso_device_helper::search::Service;
    use oso_device_helper::serve::{News, NoScreen, Now, Screen, serve};

    /// What the UDID of a device begins with whose touches go to the file the rest names.
    const TOUCHED: &str = "touched ";
    /// The same of a device that takes [`SLOW_TOUCH`] for each.
    const SLOW: &str = "slow ";
    const SLOW_TOUCH: Duration = Duration::from_secs(1);

    const PATIENCE: Duration = Duration::from_secs(20);

    /// What this program is called with to be an oso that shows the device named next, until it is
    /// killed.
    const IS_OSO: &str = "is-oso";

    /// How long the made-up device takes for a touch, and the moves that take it 3.6 s.
    const TOUCH: Duration = Duration::from_millis(30);
    const MOVES: u16 = 120;

    /// How many pictures the moving screen shows before it stays.
    const PICTURES: u32 = 500;

    pub(super) fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        // Cargo's own arguments are none, options, or words that choose tests by name: with those
        // none runs, so that a helper started without its Xcode never starts helpers of its own.
        match (args.first(), args.get(1)) {
            (Some(udid), Some(xcode)) if xcode.starts_with('/') => helper(udid, xcode),
            (Some(word), Some(udid)) if word == IS_OSO => is_oso(udid),
            (Some(word), _) if !word.starts_with('-') => {}
            _ => all_at_once(&[
                a_picture_that_moves_ends_with_its_last_one,
                a_device_that_turns_shows_its_new_size,
                off_and_missing_reach_oso,
                the_helper_goes_with_the_last_who_wants_it,
                || the_helper_goes_with_oso_also_while_its_screen_hangs("still"),
                || the_helper_goes_with_oso_also_while_its_screen_hangs("hangs"),
                || the_helper_goes_with_oso_also_while_its_screen_hangs("hangs at its end"),
                the_helper_goes_when_oso_itself_is_killed,
                a_thread_that_panics_ends_the_helper_with_a_reason,
                a_finger_comes_up_before_the_helper_goes,
                a_finger_comes_up_when_oso_is_killed_however_much_waits,
            ]),
        }
    }

    /// Each in a thread of its own, as most of their time is a helper's real limits. One that fails says so,
    /// and this program then ends badly, once all are done.
    fn all_at_once(checks: &[fn()]) {
        std::thread::scope(|all| {
            for check in checks {
                all.spawn(check);
            }
        });
    }

    // --- The helper ---

    /// What it shows, and its UDID, which says which of its calls never returns or panics, or the file
    /// that gets a line for each touch.
    struct MadeUp(Arc<Mutex<(Now, u32)>>, String, bool);

    impl MadeUp {
        /// The file that gets a line for each touch.
        fn log(&self) -> Option<&str> {
            (self.1.strip_prefix(TOUCHED)).or_else(|| self.1.strip_prefix(SLOW))
        }

        /// Writes what the device got into the file its UDID names, if it does.
        fn notes(&self, line: &str) {
            if let Some(path) = self.log() {
                let log = std::fs::File::options()
                    .create(true)
                    .append(true)
                    .open(path);
                writeln!(log.unwrap(), "{line}").unwrap();
            }
        }

        fn hangs(&self, udid: &str) {
            if self.1 == udid {
                loop {
                    std::thread::park();
                }
            }
        }
    }

    impl Drop for MadeUp {
        fn drop(&mut self) {
            self.hangs("hangs at its end");
        }
    }

    impl Screen for MadeUp {
        fn now(&mut self) -> Now {
            self.hangs("hangs");
            if self.1 == "panics" && std::mem::replace(&mut self.2, true) {
                // In the thread that does what oso asks: the first look is another's.
                panic!("made up");
            }
            self.0.lock().unwrap().0
        }

        fn copy(&mut self, layout: Layout, not: Option<u64>, out: &mut [u8]) -> Option<u64> {
            let (now, number) = *self.0.lock().unwrap();
            if now != picture(layout) {
                return None;
            }
            if not != Some(number.into()) {
                for four in out.chunks_exact_mut(4) {
                    four.copy_from_slice(&number.to_le_bytes());
                }
            }
            Some(number.into())
        }

        fn hands(&mut self) -> Option<bool> {
            // The others say nothing of it.
            self.log().map(|_| true)
        }

        fn touch(&mut self, finger: Finger, at: Point) {
            // Slower than oso's end of it.
            std::thread::sleep(if self.1.starts_with(SLOW) {
                SLOW_TOUCH
            } else {
                TOUCH
            });
            self.notes(&format!("{finger:?} {}", at.x));
        }

        fn press(&mut self, button: Button) {
            self.notes(&format!("{button:?}"));
        }

        fn key(&mut self, key: Typed) {
            self.notes(&format!("{key:?}"));
        }

        fn elements(&mut self) -> Result<Box<dyn Service>, NoElements> {
            Err(NoElements::Missing)
        }
    }

    fn helper(udid: &str, xcode: &str) {
        assert_eq!(xcode, "/Xcode");
        let channel = Channel::new(ControlStream::inherited().unwrap()).unwrap();
        let udid = udid.to_owned();
        let served = serve(channel, move |news| {
            if udid == "missing" {
                return Err(NoScreen::Missing("SimDevice".into()));
            }
            let shown = Arc::new(Mutex::new((picture(phone()), std::process::id())));
            let screen = MadeUp(Arc::clone(&shown), udid.clone(), false);
            std::thread::spawn(move || plays(&udid, &shown, &news));
            Ok(Box::new(screen))
        });
        end_now(i32::from(served.is_err()))
    }

    /// What the device of this name does.
    fn plays(udid: &str, shown: &Mutex<(Now, u32)>, news: &News) {
        let shows = |now, number| {
            *shown.lock().unwrap() = (now, number);
            news.tell();
        };
        match udid {
            "moves" => (1..=PICTURES).for_each(|number| shows(picture(phone()), number)),
            "turns" => {
                for number in 1..=20 {
                    let layout = if number % 2 == 0 { turned() } else { phone() };
                    shows(picture(layout), number);
                    std::thread::sleep(Duration::from_millis(3));
                }
            }
            "off" => shows(Now::Off, 0),
            _ => {}
        }
    }

    fn picture(layout: Layout) -> Now {
        Now::Picture {
            width: layout.width() as usize,
            height: layout.height() as usize,
            stride: layout.stride() as usize,
        }
    }

    /// An iPhone 17's frame, with the ends of its rows.
    fn phone() -> Layout {
        Layout::new(1206, 2622, 4864).unwrap()
    }

    fn turned() -> Layout {
        Layout::new(2622, 1206, 10_496).unwrap()
    }

    // --- oso ---

    struct Oso {
        lives: Lives,
        news: Receiver<()>,
    }

    impl Oso {
        fn new() -> Self {
            let this = Executable::absolute(std::env::current_exe().unwrap()).unwrap();
            let (say, news) = channel();
            let lives = Lives::new(this, move |_| {
                let _ = say.send(());
            });
            Self { lives, news }
        }

        fn live(&mut self, udid: &str) -> Live {
            self.lives.live(udid, OsStr::new("/Xcode"))
        }

        fn until(&self, live: &Live, what: &str, is: impl Fn(&Live) -> bool) {
            while !is(live) {
                let news = self.news.recv_timeout(PATIENCE);
                assert!(news.is_ok(), "{what}: {:?}", live.state());
            }
        }
    }

    /// The newest frame's size and number, which every four bytes of it say.
    fn newest(live: &Live) -> Option<(Layout, u32)> {
        let frame = live.newest()?;
        let mut numbers = (frame.pixels().chunks_exact(4))
            .map(|four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]));
        let first = numbers.next()?;
        assert!(numbers.all(|number| number == first), "a torn frame");
        Some((frame.layout(), first))
    }

    fn a_picture_that_moves_ends_with_its_last_one() {
        let mut oso = Oso::new();
        let live = oso.live("moves");
        let last = Some((phone(), PICTURES));
        oso.until(&live, "the last picture", |live| newest(live) == last);
        assert_eq!(live.state(), State::Live);
    }

    fn a_device_that_turns_shows_its_new_size() {
        let mut oso = Oso::new();
        let live = oso.live("turns");
        let last = Some((turned(), 20));
        oso.until(&live, "the last turn", |live| newest(live) == last);
    }

    fn off_and_missing_reach_oso() {
        let mut oso = Oso::new();
        let live = oso.live("off");
        oso.until(&live, "off", |live| live.state() == State::Ended(End::Off));
        assert!(live.newest().is_none());
        let live = oso.live("missing");
        oso.until(&live, "missing", |live| {
            matches!(live.state(), State::Ended(End::Missing(name)) if name.as_str() == "SimDevice")
        });
    }

    fn the_helper_goes_with_the_last_who_wants_it() {
        let mut oso = Oso::new();
        let (one, other) = (oso.live("still"), oso.live("still"));
        oso.until(&one, "a picture", |live| newest(live).is_some());
        // The still screen's number is the helper's process.
        let (_, pid) = newest(&other).unwrap();
        drop(one);
        assert!(start_time(pid).unwrap().is_some());
        drop(other);
        let until = Instant::now() + PATIENCE;
        while start_time(pid).is_ok_and(|started| started.is_some()) {
            assert!(Instant::now() < until, "the helper runs on");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The helper of `udid`, started with no client, and oso's end of its channel, past the hello.
    fn alone(udid: &str) -> (Child, Channel) {
        let this = Executable::absolute(std::env::current_exe().unwrap()).unwrap();
        let (ours, theirs) = ControlStream::pair().unwrap();
        let child = spawn(&Spawn {
            executable: &this,
            args: &[udid.into(), "/Xcode".into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Null,
            // As the client starts it.
            own_process_group: true,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: Some(PassedFd::new(theirs.as_fd())),
            args_logged: true,
        })
        .unwrap();
        let oso = Channel::new(ours).unwrap();
        assert!(matches!(told(&oso), Told::Hello { .. }));
        (child, oso)
    }

    fn told(oso: &Channel) -> Told {
        oso.told(Some(Instant::now() + PATIENCE)).unwrap()
    }

    /// Waits for the helper's own end: how long it took, and whether it was a good one.
    fn ends(child: &mut Child, udid: &str) -> (Duration, bool) {
        let since = Instant::now();
        while !child.exited().unwrap() {
            if since.elapsed() > PATIENCE {
                let _ = child.kill();
                panic!("{udid}: the helper stays behind");
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        (since.elapsed(), child.wait().unwrap().success())
    }

    /// oso is killed: its end of the channel closes, and nobody is left to end the helper.
    fn the_helper_goes_with_oso_also_while_its_screen_hangs(udid: &str) {
        let (mut child, oso) = alone(udid);
        if udid != "hangs" {
            assert_eq!(told(&oso), Told::Size(phone()));
        }
        // What oso asked last waits for the screen, which may never answer.
        oso.free(0).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(!child.exited().unwrap(), "{udid}: it waits for oso");
        drop(oso);
        let (took, good) = ends(&mut child, udid);
        let ms = took.as_millis();
        let _ = writeln!(std::io::stderr(), "{udid}: gone {ms} ms after oso");
        assert!(good, "{udid}");
        // 3 s at most, and room for a loaded machine.
        assert!(took < Duration::from_secs(10), "{udid}: {took:?}");
    }

    /// Shows `udid` with the real client, and says the number of the helper's process.
    fn is_oso(udid: &str) {
        let mut oso = Oso::new();
        let live = oso.live(udid);
        oso.until(&live, "a picture", |live| newest(live).is_some());
        let (_, pid) = newest(&live).unwrap();
        let mut out = std::io::stdout();
        writeln!(out, "{pid}").unwrap();
        loop {
            std::thread::park();
        }
    }

    /// The helper is in no group of oso's, so nothing but the end of its channel ends it.
    fn the_helper_goes_when_oso_itself_is_killed() {
        let this = Executable::absolute(std::env::current_exe().unwrap()).unwrap();
        let mut oso = spawn(&Spawn {
            executable: &this,
            args: &[IS_OSO.into(), "still".into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let mut says = String::new();
        let _ = BufReader::new(oso.stdout.take().unwrap()).read_line(&mut says);
        let runs = |pid| start_time(pid).is_ok_and(|started| started.is_some());
        let pid = says.trim().parse().ok().filter(|&pid| runs(pid));
        oso.kill().unwrap();
        oso.wait().unwrap();
        let pid = pid.expect("a helper that runs");
        let until = Instant::now() + PATIENCE;
        while runs(pid) {
            assert!(Instant::now() < until, "the helper runs on without oso");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn a_thread_that_panics_ends_the_helper_with_a_reason() {
        let (mut child, oso) = alone("panics");
        assert_eq!(told(&oso), Told::Size(phone()));
        oso.free(0).unwrap();
        // oso's end stays open, and the helper goes by itself.
        let why = Words::new("a fault in the helper");
        assert_eq!(told(&oso), Told::Failed(why));
        assert!(!ends(&mut child, "panics").1, "a bad end");
    }

    fn a_finger_comes_up_before_the_helper_goes() {
        let mut oso = Oso::new();
        let log =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("touched-{}", std::process::id()));
        let comes_to = |whole: &str| {
            let until = Instant::now() + PATIENCE;
            while std::fs::read_to_string(&log).unwrap_or_default() != whole {
                assert!(Instant::now() < until, "not {whole:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        // Left down, and lifted at the last moment, also with a helper that needs a second for it, as
        // on a busy Mac: each time the device sees its end.
        for (udid, lifts) in [(TOUCHED, false), (TOUCHED, true), (SLOW, false)] {
            let _ = std::fs::remove_file(&log);
            let live = oso.live(&format!("{udid}{}", log.display()));
            oso.until(&live, "touches", |live| live.hands() == Some(true));
            assert!(live.touch(Finger::Down, Point { x: 7, y: 0 }));
            comes_to("Down 7\n");
            if lifts {
                assert!(live.touch(Finger::Up, Point { x: 7, y: 0 }));
            }
            drop(live);
            comes_to("Down 7\nUp 7\n");
        }
        std::fs::remove_file(&log).unwrap();
    }

    /// oso is killed with the finger down, and more moves wait than the device takes in the time
    /// the helper has left. What would begin after them never does.
    fn a_finger_comes_up_when_oso_is_killed_however_much_waits() {
        let log =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("killed-{}", std::process::id()));
        for more in [false, true] {
            let _ = std::fs::remove_file(&log);
            let (mut child, oso) = alone(&format!("{TOUCHED}{}", log.display()));
            while told(&oso) != Told::Hands(true) {}
            let touch = |finger, x| {
                let at = Point { x, y: 0 };
                oso.ask(Asked::Touch { finger, at }).unwrap();
            };
            touch(Finger::Down, 0);
            // Only a finger that is down comes up: what oso's end overtakes never begins.
            let until = Instant::now() + PATIENCE;
            while std::fs::read_to_string(&log).unwrap_or_default() != "Down 0\n" {
                assert!(Instant::now() < until, "the finger does not go down");
                std::thread::sleep(Duration::from_millis(1));
            }
            (1..=MOVES).for_each(|x| touch(Finger::Moves, x));
            if more {
                touch(Finger::Up, MOVES);
                oso.ask(Asked::Press(Button::Home)).unwrap();
                touch(Finger::Down, 700);
                touch(Finger::Moves, 701);
            }
            drop(oso);
            let (took, good) = ends(&mut child, "killed");
            assert!(good && took < Duration::from_secs(10), "{took:?}");
            let touched = std::fs::read_to_string(&log).unwrap();
            assert!(touched.ends_with(&format!("\nUp {MOVES}\n")), "{touched}");
            assert!(!touched.contains("Home") && !touched.contains("Down 7"));
        }
        std::fs::remove_file(&log).unwrap();
    }
}
