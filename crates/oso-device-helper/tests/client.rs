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
    use std::sync::mpsc::{Receiver, channel};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use oso_device::channel::Channel;
    use oso_device::client::{End, Live, Lives, State};
    use oso_device::limits::Layout;
    use oso_platform::control::ControlStream;
    use oso_platform::process::{Executable, start_time};

    use oso_device_helper::serve::{News, NoScreen, Now, Screen, serve};

    const PATIENCE: Duration = Duration::from_secs(20);

    /// How many pictures the moving screen shows before it stays.
    const PICTURES: u32 = 500;

    pub(super) fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        // Cargo's own arguments are none, or options.
        match args.first() {
            Some(udid) if !udid.starts_with('-') => helper(udid, args.get(1)),
            _ => {
                a_picture_that_moves_ends_with_its_last_one();
                a_device_that_turns_shows_its_new_size();
                off_and_missing_reach_oso();
                the_helper_goes_with_the_last_who_wants_it();
            }
        }
    }

    // --- The helper ---

    struct MadeUp(Arc<Mutex<(Now, u32)>>);

    impl Screen for MadeUp {
        fn now(&mut self) -> Now {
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
    }

    fn helper(udid: &str, xcode: Option<&String>) {
        assert_eq!(xcode.map(String::as_str), Some("/Xcode"));
        let channel = Channel::new(ControlStream::inherited().unwrap()).unwrap();
        let udid = udid.to_owned();
        serve(channel, move |news| {
            if udid == "missing" {
                return Err(NoScreen::Missing("SimDevice".into()));
            }
            let shown = Arc::new(Mutex::new((picture(phone()), std::process::id())));
            let screen = MadeUp(Arc::clone(&shown));
            std::thread::spawn(move || plays(&udid, &shown, &news));
            Ok(Box::new(screen))
        })
        .unwrap();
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
}
