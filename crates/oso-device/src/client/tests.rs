//! A live picture with a fake helper (ADR 0357, step 2): a thread at the other end of the channel,
//! which speaks the protocol well or badly. One test starts a process, a shell, to see it killed.
//! No test loads a framework of Apple's or starts a simulator.
//!
//! Must not depend on: the real helper.

use std::ffi::OsStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use oso_platform::control::ControlStream;
use oso_platform::process::{Executable, start_time};
use oso_platform::shared_map::SharedMapWriter;

use super::{End, Live, Lives, State, Times, Why, launch};
use crate::channel::Channel;
use crate::limits::{EARLY_ENDS, Layout};
use crate::message::{Asked, Button, Finger, PROTOCOL_VERSION, Point, Told, Words};

mod elements;
mod handed;
mod keys;
mod last;
mod names;

const UDID: &str = "11111111-2222-3333-4444-555555555555";

/// The most a test waits for what must come.
const PATIENCE: Duration = Duration::from_secs(20);

const TIMES: Times = Times {
    first_frame: PATIENCE,
    early: PATIENCE,
};

/// The helper's end, and the memory it was given.
struct Helper {
    channel: Channel,
    memory: Option<(Layout, SharedMapWriter)>,
}

impl Helper {
    fn tell(&self, told: &Told) {
        self.channel.tell(told).unwrap();
    }

    fn hello(&self) {
        self.tell(&Told::Hello {
            version: PROTOCOL_VERSION,
        });
    }

    /// Says `layout`, and takes the memory that comes for it, past what is freed of the old.
    fn size(&mut self, layout: Layout) {
        self.tell(&Told::Size(layout));
        loop {
            if let (Asked::Memory { len }, fd) = self.channel.asked().unwrap() {
                let len = usize::try_from(len).unwrap();
                assert_eq!(len, layout.memory_len());
                let writer = SharedMapWriter::open(fd.unwrap(), len).unwrap();
                self.memory = Some((layout, writer));
                return;
            }
        }
    }

    /// Writes a frame of `byte` into `place`, says so, and waits until it is given back.
    fn frame(&mut self, place: u8, byte: u8) {
        let (layout, writer) = self.memory.as_mut().unwrap();
        let start = layout.start_of(place).unwrap();
        writer.bytes_mut()[start..start + layout.frame_len()].fill(byte);
        self.tell(&Told::Frame { place });
        let (asked, _) = self.channel.asked().unwrap();
        assert_eq!(asked, Asked::Free { place });
    }

    /// Waits until oso ends it, and gives what oso asked until then.
    fn ended(&self) -> Vec<Asked> {
        std::iter::from_fn(|| self.channel.asked().ok().map(|(asked, _)| asked)).collect()
    }
}

/// Pictures whose helpers are `helper`, which gets which start it is, from 0.
struct Fakes {
    lives: Lives,
    news: Receiver<String>,
    starts: Arc<AtomicUsize>,
    helpers: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

fn fakes(times: Times, helper: impl Fn(usize, Helper) + Send + Sync + 'static) -> Fakes {
    let (say, news) = channel();
    let starts = Arc::new(AtomicUsize::new(0));
    let (count, helper) = (Arc::clone(&starts), Arc::new(helper));
    let helpers = Arc::new(Mutex::new(Vec::new()));
    let threads = Arc::clone(&helpers);
    let lives = Lives {
        launch: Arc::new(move |_, _| {
            let (ours, theirs) = ControlStream::pair()?;
            let (start, helper) = (count.fetch_add(1, Ordering::SeqCst), Arc::clone(&helper));
            let channel = Channel::new(theirs)?;
            let helper = std::thread::spawn(move || {
                helper(
                    start,
                    Helper {
                        channel,
                        memory: None,
                    },
                );
            });
            threads.lock().unwrap().push(helper);
            Ok((None, ours))
        }),
        tell: Arc::new(move |udid| {
            let _ = say.send(udid.to_owned());
        }),
        times,
        known: Vec::new(),
    };
    Fakes {
        lives,
        news,
        starts,
        helpers,
    }
}

impl Fakes {
    fn live(&mut self) -> Live {
        self.lives.live(UDID, OsStr::new("/Xcode"))
    }

    fn starts(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }

    /// Looks at each news until `is` holds.
    fn until(&self, live: &Live, is: impl Fn(&Live) -> bool) {
        while !is(live) {
            assert_eq!(self.news.recv_timeout(PATIENCE).unwrap(), UDID);
        }
    }

    /// Lets `live` go and waits for each helper to end. What a helper found wrong fails the test only here:
    /// a panic in its thread is just another helper that ended.
    fn over(self, live: Live) {
        drop(live);
        let until = Instant::now() + PATIENCE;
        let helpers = std::mem::take(&mut *self.helpers.lock().unwrap());
        for helper in helpers {
            while !helper.is_finished() {
                assert!(Instant::now() < until, "a helper goes on");
                std::thread::sleep(Duration::from_millis(1));
            }
            if let Err(wrong) = helper.join() {
                std::panic::resume_unwind(wrong);
            }
        }
    }

    fn end(&self, live: &Live) -> End {
        self.until(live, |live| matches!(live.state(), State::Ended(_)));
        match live.state() {
            State::Ended(end) => end,
            other => panic!("{other:?}"),
        }
    }
}

fn version(live: &Live) -> u64 {
    live.newest().map_or(0, |frame| frame.version())
}

/// Two pixels a row and two bytes more at its end.
fn small() -> Layout {
    Layout::new(2, 3, 10).unwrap()
}

#[test]
fn a_frame_is_copied_out_and_stays_for_who_asks_late() {
    let mut fakes = fakes(TIMES, |_, mut helper| {
        helper.hello();
        helper.size(small());
        for place in 0..3 {
            helper.frame(place, 10 + place);
        }
        helper.ended();
    });
    let live = fakes.live();
    fakes.until(&live, |live| version(live) == 3);
    assert_eq!(live.state(), State::Live);
    // The screen is still from here on: nothing more is said, and the frame is there each time.
    for _ in 0..2 {
        let frame = live.newest().unwrap();
        assert_eq!(frame.layout(), small());
        assert_eq!(frame.pixels(), [12; 30]);
    }
}

#[test]
fn a_frame_someone_holds_keeps_its_pixels_while_others_come() {
    let (go, wait) = channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    let mut fakes = fakes(TIMES, move |_, mut helper| {
        helper.hello();
        helper.size(small());
        helper.frame(0, 1);
        wait.lock().unwrap().recv().unwrap();
        for byte in 2..=9 {
            helper.frame(0, byte);
        }
        helper.ended();
    });
    let live = fakes.live();
    fakes.until(&live, |live| version(live) == 1);
    let held = live.newest().unwrap();
    go.send(()).unwrap();
    fakes.until(&live, |live| version(live) == 9);
    assert_eq!(held.pixels(), [1; 30]);
    assert_eq!(live.newest().unwrap().pixels(), [9; 30]);
}

#[test]
fn a_device_that_turns_gets_new_memory_of_its_new_size() {
    let mut fakes = fakes(TIMES, |_, mut helper| {
        helper.hello();
        helper.size(small());
        helper.frame(2, 1);
        helper.size(Layout::new(3, 2, 12).unwrap());
        helper.frame(0, 2);
        helper.ended();
    });
    let live = fakes.live();
    fakes.until(&live, |live| version(live) == 2);
    let frame = live.newest().unwrap();
    let layout = frame.layout();
    assert_eq!((layout.width(), layout.height()), (3, 2));
    assert_eq!(frame.pixels(), [2; 24]);
}

#[test]
fn two_who_want_one_device_share_its_helper_which_ends_with_the_last() {
    let (say, ended) = channel();
    let mut fakes = fakes(TIMES, move |_, mut helper| {
        helper.hello();
        helper.size(small());
        helper.frame(0, 1);
        helper.ended();
        let _ = say.send(());
    });
    let (first, second) = (fakes.live(), fakes.live());
    fakes.until(&second, |live| version(live) == 1);
    assert_eq!(version(&first), 1);
    drop(first);
    assert!(ended.recv_timeout(Duration::from_millis(100)).is_err());
    assert_eq!(fakes.starts(), 1);
    drop(second);
    ended.recv_timeout(PATIENCE).unwrap();
    // Another who comes then gets a new one.
    let third = fakes.live();
    fakes.until(&third, |live| version(live) == 1);
    assert_eq!(fakes.starts(), 2);
}

#[test]
fn a_device_that_goes_off_leaves_no_picture_and_starts_nothing_until_asked() {
    let mut fakes = fakes(TIMES, |start, mut helper| {
        helper.hello();
        helper.size(small());
        helper.frame(0, 1);
        if start == 0 {
            helper.tell(&Told::Off);
        }
        helper.ended();
    });
    let live = fakes.live();
    assert_eq!(fakes.end(&live), End::Off);
    assert!(live.newest().is_none());
    // Who asks for the device now gets the same end, not another helper.
    assert_eq!(fakes.live().state(), State::Ended(End::Off));
    assert_eq!(fakes.starts(), 1);
    live.again(OsStr::new("/Xcode"));
    fakes.until(&live, |live| live.newest().is_some());
    assert_eq!(version(&live), 2, "the versions go on");
    live.again(OsStr::new("/Xcode"));
    assert_eq!((live.state(), fakes.starts()), (State::Live, 2));
}

#[test]
fn an_end_another_helper_would_not_change_is_told_at_once() {
    for (told, end) in [
        (Told::Gone, End::Gone),
        (
            Told::Missing(Words::new("SimDeviceIO")),
            End::Missing(Words::new("SimDeviceIO")),
        ),
    ] {
        let mut fakes = fakes(TIMES, move |_, helper| {
            helper.hello();
            helper.tell(&told);
        });
        let live = fakes.live();
        assert_eq!((fakes.end(&live), fakes.starts()), (end, 1));
    }
}

#[test]
fn a_helper_of_another_build_older_or_newer_is_refused_and_asked_nothing() {
    for version in [PROTOCOL_VERSION - 1, PROTOCOL_VERSION + 1] {
        let (say, asked) = channel();
        let mut fakes = fakes(TIMES, move |_, helper| {
            helper.tell(&Told::Hello { version });
            let _ = say.send(helper.ended());
        });
        let live = fakes.live();
        assert_eq!((fakes.end(&live), fakes.starts()), (End::Mismatch, 1));
        assert!(!live.touch(Finger::Down, Point { x: 1, y: 1 }));
        assert_eq!(live.ask_handed(), None);
        assert_eq!(asked.recv_timeout(PATIENCE).unwrap(), []);
    }
}

#[test]
fn three_early_ends_in_a_row_are_the_last() {
    type Bad = fn(usize, Helper);
    let cases: [(&str, Bad, Why); 7] = [
        ("nothing said", |_, _| {}, Why::Died),
        (
            "a frame, then its end",
            |_, mut helper| {
                helper.hello();
                helper.size(small());
                helper.frame(0, 1);
            },
            Why::Died,
        ),
        (
            "a reason",
            |start, helper| {
                helper.hello();
                helper.tell(&Told::Failed(Words::new(&format!("no display {start}"))));
            },
            Why::Said(Words::new("no display 2")),
        ),
        ("no hello", |_, helper| helper.tell(&Told::Off), Why::Wrong),
        (
            "a frame before the memory",
            |_, helper| {
                helper.hello();
                helper.tell(&Told::Frame { place: 0 });
                helper.ended();
            },
            Why::Wrong,
        ),
        (
            "a size that lies",
            |_, helper| {
                helper.hello();
                let mut size = Told::Size(small()).encode();
                size[5..9].copy_from_slice(&5000u32.to_le_bytes());
                helper.channel.stream().send_with_fds(&size, &[]).unwrap();
                assert_eq!(helper.ended(), [], "it made memory");
            },
            Why::Wrong,
        ),
        (
            "half a message",
            |_, helper| {
                helper.hello();
                let size = Told::Size(small()).encode();
                (helper.channel.stream().send_with_fds(&size[..9], &[])).unwrap();
            },
            Why::Died,
        ),
    ];
    for (what, helper, why) in cases {
        let mut fakes = fakes(TIMES, helper);
        let live = fakes.live();
        assert_eq!(fakes.end(&live), End::Broken(why), "{what}");
        assert_eq!(fakes.starts(), EARLY_ENDS as usize, "{what}");
        assert!(live.newest().is_none(), "{what}");
        fakes.over(live);
    }
}

#[test]
fn a_helper_with_no_frame_in_time_is_ended() {
    let times = Times {
        first_frame: Duration::from_millis(50),
        ..TIMES
    };
    let mut fakes = fakes(times, |_, mut helper| {
        helper.hello();
        helper.size(small());
        helper.ended();
    });
    let live = fakes.live();
    assert_eq!(fakes.end(&live), End::Broken(Why::NoFrame));
    assert_eq!(fakes.starts(), 3);
}

#[test]
fn a_new_size_with_no_frame_of_it_in_time_ends_the_helper() {
    let times = Times {
        first_frame: Duration::from_millis(300),
        ..TIMES
    };
    // The sizes that go on do not put the bound off.
    for sizes in [1, usize::MAX] {
        let mut fakes = fakes(times, move |_, mut helper| {
            helper.hello();
            helper.size(small());
            helper.frame(0, 1);
            for _ in 0..sizes {
                if helper.channel.tell(&Told::Size(small())).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            helper.ended();
        });
        let live = fakes.live();
        assert_eq!(fakes.end(&live), End::Broken(Why::NoFrame));
        assert!(live.0.0.seen().version >= 1, "there was a frame first");
    }
}

#[test]
fn a_helper_that_ran_for_long_is_started_again_with_its_last_frame_kept() {
    let times = Times {
        early: Duration::ZERO,
        ..TIMES
    };
    let mut fakes = fakes(times, |start, mut helper| {
        helper.hello();
        helper.size(small());
        // More ends than would be the last, were they early.
        if start < 5 {
            helper.frame(0, 1);
        } else {
            helper.ended();
        }
    });
    let live = fakes.live();
    fakes.until(&live, |live| {
        version(live) == 5 && live.state() == State::Starting
    });
    assert_eq!(live.newest().unwrap().pixels(), [1; 30]);
}

#[test]
fn news_is_told_once_until_someone_looks() {
    let (go, wait) = channel::<()>();
    let (say, sent) = channel();
    let wait = std::sync::Mutex::new(wait);
    let mut fakes = fakes(TIMES, move |_, mut helper| {
        helper.hello();
        helper.size(small());
        loop {
            for byte in 0..5 {
                helper.frame(0, byte);
            }
            let _ = say.send(());
            if wait.lock().unwrap().recv().is_err() {
                return;
            }
        }
    });
    let live = fakes.live();
    for round in 1..=2 {
        sent.recv_timeout(PATIENCE).unwrap();
        // A place is given back before its frame is the newest: look once all five are.
        fakes.news.recv_timeout(PATIENCE).unwrap();
        let until = Instant::now() + PATIENCE;
        while live.0.0.seen().version < 5 * round {
            assert!(Instant::now() < until);
            std::thread::yield_now();
        }
        assert!(fakes.news.try_recv().is_err(), "told twice");
        assert_eq!(version(&live), 5 * round);
        go.send(()).unwrap();
    }
}

#[test]
fn a_helper_that_cannot_start_is_not_tried_again() {
    let mut fakes = fakes(TIMES, |_, _| {});
    fakes.lives.launch = Arc::new(|_, _| Err(std::io::Error::other("no such helper")));
    let live = fakes.live();
    assert_eq!(fakes.end(&live), End::NotStarted("no such helper".into()));
}

#[test]
fn a_picture_let_go_while_its_helper_starts_ends_it() {
    let (go, wait) = channel::<()>();
    let (say, ended): (Sender<()>, _) = channel();
    let wait = std::sync::Mutex::new(wait);
    let mut fakes = fakes(TIMES, move |_, helper| {
        helper.ended();
        let _ = say.send(());
    });
    let start = Arc::clone(&fakes.lives.launch);
    fakes.lives.launch = Arc::new(move |udid, xcode| {
        wait.lock().unwrap().recv().unwrap();
        start(udid, xcode)
    });
    drop(fakes.live());
    go.send(()).unwrap();
    ended.recv_timeout(PATIENCE).unwrap();
    assert!(fakes.news.try_recv().is_err(), "nobody is there to be told");
}

#[test]
fn a_helpers_process_is_killed_and_reaped_when_its_picture_goes() {
    // Its hello, and a sleep that reads nothing and so does not see its channel close. The second
    // takes touches too, so it gets a moment to end by itself, which it does not.
    let hello = format!(r"\005\000\000\000\001\{PROTOCOL_VERSION:03o}\000\000\000");
    for (hands, says) in [(None, ""), (Some(true), r"\002\000\000\000\010\001")] {
        let script = format!("printf '{hello}{says}' >&3; exec sleep 60");
        let mut fakes = fakes(TIMES, |_, _| {});
        fakes.lives.launch = Arc::new(move |udid, xcode| {
            let sh = Executable::absolute("/bin/sh").unwrap();
            let args = [
                "-c".into(),
                script.clone().into(),
                udid.into(),
                xcode.to_owned(),
            ];
            launch(&sh, &args).map(|(child, stream)| (Some(child), stream))
        });
        let live = fakes.live();
        let until = Instant::now() + PATIENCE;
        let pid = loop {
            let seen = live.0.0.seen();
            let child = (seen.running.as_ref()).and_then(|running| running.child.as_ref());
            if let Some(child) = child.filter(|_| seen.hands == hands) {
                break child.id();
            }
            drop(seen);
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(start_time(pid).unwrap().is_some());
        drop(live);
        while start_time(pid).is_ok_and(|started| started.is_some()) {
            assert!(Instant::now() < until, "it runs on");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_touch_goes_to_a_helper_whose_device_takes_it_and_to_no_other() {
    let at = Point { x: 5, y: 9 };
    let (say, asked) = channel();
    let mut fakes = fakes(TIMES, move |start, mut helper| {
        helper.hello();
        helper.size(small());
        if start == 0 {
            helper.tell(&Told::Hands(true));
        }
        helper.frame(0, 1);
        if start == 0 {
            let _ = say.send(
                [helper.channel.asked(), helper.channel.asked()].map(|asked| asked.unwrap().0),
            );
            return;
        }
        let _ = say.send([Asked::Free { place: 0 }; 2]);
        assert_eq!(helper.ended(), []);
    });
    let live = fakes.live();
    fakes.until(&live, |live| version(live) == 1);
    assert_eq!(live.hands(), Some(true));
    assert!(live.touch(Finger::Down, at) && live.press(Button::Home));
    assert_eq!(
        asked.recv_timeout(PATIENCE).unwrap(),
        [
            Asked::Touch {
                finger: Finger::Down,
                at
            },
            Asked::Press(Button::Home)
        ]
    );
    // That helper ended, and of the next it is not known yet.
    fakes.until(&live, |live| version(live) == 2);
    assert_eq!(live.hands(), None);
    assert!(!live.touch(Finger::Up, at) && !live.press(Button::Lock));
    asked.recv_timeout(PATIENCE).unwrap();
    fakes.over(live);
}
