//! The helper's life step by step, with a made-up screen and the test in oso's place. The whole
//! of it with oso's real client is in `tests/client.rs`.
//!
//! Must not depend on: a framework of Apple's.

use std::os::fd::AsFd;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use oso_device::channel::Channel;
use oso_device::limits::Layout;
use oso_device::message::{PROTOCOL_VERSION, Told, Words};
use oso_platform::control::ControlStream;
use oso_platform::shared_map::SharedMap;

use super::{News, NoScreen, Now, Screen, serve};

/// What the made-up screen shows, which the test changes, and its picture's number.
type Shown = Arc<Mutex<(Now, u64)>>;

struct MadeUp(Shown);

impl Screen for MadeUp {
    fn now(&mut self) -> Now {
        self.0.lock().unwrap().0
    }

    fn copy(&mut self, layout: Layout, not: Option<u64>, out: &mut [u8]) -> Option<u64> {
        let (now, number) = *self.0.lock().unwrap();
        assert_eq!(out.len(), layout.frame_len());
        if now != picture(layout) {
            return None;
        }
        if not != Some(number) {
            out.fill(u8::try_from(number).unwrap());
        }
        Some(number)
    }
}

fn picture(layout: Layout) -> Now {
    Now::Picture {
        width: layout.width() as usize,
        height: layout.height() as usize,
        stride: layout.stride() as usize,
    }
}

fn upright() -> Layout {
    Layout::new(3, 5, 16).unwrap()
}

fn on_its_side() -> Layout {
    Layout::new(5, 3, 32).unwrap()
}

/// oso's end, the screen, the helper's news, and word that it ended.
struct Oso {
    channel: Channel,
    shown: Shown,
    news: News,
    ended: Receiver<()>,
}

impl Oso {
    /// With a helper whose device shows `now`, past its hello.
    fn new(now: Now) -> Self {
        let shown = Arc::new(Mutex::new((now, 1)));
        let screen = MadeUp(Arc::clone(&shown));
        let (channel, news, ended) = start(|| Ok(Box::new(screen)));
        Self {
            channel,
            shown,
            news,
            ended,
        }
    }

    fn told(&self) -> Told {
        told(&self.channel)
    }

    /// Whether nothing is told for a moment. It ends the channel's use.
    fn is_quiet(&self) -> bool {
        let soon = Instant::now() + Duration::from_millis(100);
        self.channel
            .told(Some(soon))
            .is_err_and(|error| error.kind() == std::io::ErrorKind::TimedOut)
    }

    fn shows(&self, now: Now, number: u64) {
        *self.shown.lock().unwrap() = (now, number);
        self.news.tell();
    }

    fn gives(&self, layout: Layout) -> SharedMap {
        let map = SharedMap::create(layout.memory_len()).unwrap();
        let len = u32::try_from(map.len()).unwrap();
        self.channel.give_memory(len, map.as_fd()).unwrap();
        map
    }
}

fn told(channel: &Channel) -> Told {
    let patience = Instant::now() + Duration::from_secs(20);
    channel.told(Some(patience)).unwrap()
}

fn start(
    screen: impl FnOnce() -> Result<Box<dyn Screen>, NoScreen> + Send + 'static,
) -> (Channel, News, Receiver<()>) {
    let (ours, theirs) = ControlStream::pair().unwrap();
    let ((say_news, news), (say_ended, ended)) = (channel(), channel());
    std::thread::spawn(move || {
        let theirs = Channel::new(theirs).unwrap();
        serve(theirs, move |news| {
            say_news.send(news).unwrap();
            screen()
        })
        .unwrap();
        let _ = say_ended.send(());
    });
    let ours = Channel::new(ours).unwrap();
    let version = PROTOCOL_VERSION;
    assert_eq!(told(&ours), Told::Hello { version });
    (ours, news.recv().unwrap(), ended)
}

/// The byte of the frame in `place`, which it has in every one.
fn byte(map: &SharedMap, layout: Layout, place: u8) -> u8 {
    let mut frame = Vec::new();
    let start = layout.start_of(place).unwrap();
    map.copy_out(start, layout.frame_len(), &mut frame).unwrap();
    assert!(frame.iter().all(|&byte| byte == frame[0]));
    frame[0]
}

#[test]
fn a_frame_goes_only_into_a_free_place_and_the_newest_waits_for_one() {
    let oso = Oso::new(picture(upright()));
    assert_eq!(oso.told(), Told::Size(upright()));
    let map = oso.gives(upright());
    for place in 0..3 {
        assert_eq!(oso.told(), Told::Frame { place });
        oso.shows(picture(upright()), u64::from(place) + 2);
    }
    // All three are oso's: what comes now waits, and only the newest is kept.
    oso.shows(picture(upright()), 5);
    oso.shows(picture(upright()), 6);
    assert_eq!(
        [0, 1, 2].map(|place| byte(&map, upright(), place)),
        [1, 2, 3]
    );
    oso.channel.free(1).unwrap();
    assert_eq!(oso.told(), Told::Frame { place: 1 });
    assert_eq!(
        [0, 1, 2].map(|place| byte(&map, upright(), place)),
        [1, 6, 3]
    );
    // The same picture is not sent again, whoever says news and whatever is freed.
    oso.news.tell();
    oso.channel.free(0).unwrap();
    assert!(oso.is_quiet());
}

#[test]
fn a_device_that_turns_tells_its_size_once_and_writes_nothing_until_the_memory_comes() {
    let oso = Oso::new(picture(upright()));
    assert_eq!(oso.told(), Told::Size(upright()));
    let old = oso.gives(upright());
    assert_eq!(oso.told(), Told::Frame { place: 0 });
    oso.shows(picture(on_its_side()), 2);
    assert_eq!(oso.told(), Told::Size(on_its_side()));
    // A place of the old memory comes back, and it turns again: no other size is told yet.
    oso.channel.free(0).unwrap();
    oso.shows(picture(upright()), 3);
    oso.gives(on_its_side());
    assert_eq!(oso.told(), Told::Size(upright()));
    let new = oso.gives(upright());
    assert_eq!(oso.told(), Told::Frame { place: 0 });
    assert_eq!(byte(&new, upright(), 0), 3);
    assert_eq!(
        byte(&old, upright(), 0),
        1,
        "nothing more went into the old one"
    );
}

#[test]
fn a_device_that_is_on_with_no_picture_yet_is_waited_for() {
    let oso = Oso::new(Now::Nothing);
    oso.shows(Now::Nothing, 1);
    oso.shows(picture(upright()), 1);
    assert_eq!(oso.told(), Told::Size(upright()));
}

#[test]
fn off_and_gone_are_the_last_word() {
    for (now, last) in [(Now::Off, Told::Off), (Now::Gone, Told::Gone)] {
        let oso = Oso::new(picture(upright()));
        assert_eq!(oso.told(), Told::Size(upright()));
        oso.shows(now, 2);
        assert_eq!(oso.told(), last);
        oso.shows(picture(on_its_side()), 3);
        oso.gives(upright());
        assert!(oso.is_quiet());
    }
}

#[test]
fn a_picture_past_the_limits_is_a_reason_not_a_size() {
    for (width, height, stride) in [(5000, 10, 20_000), (10, 10, 39), (usize::MAX, 1, 4)] {
        let oso = Oso::new(Now::Picture {
            width,
            height,
            stride,
        });
        let told = oso.told();
        assert!(
            matches!(&told, Told::Failed(why) if why.as_str().contains("pixels")),
            "{told:?}"
        );
    }
}

#[test]
fn a_picture_that_cannot_be_handed_on_is_a_reason() {
    let oso = Oso::new(Now::Unfit("another format"));
    assert_eq!(oso.told(), Told::Failed(Words::new("another format")));
}

#[test]
fn memory_of_another_length_or_that_nobody_asked_for_is_refused() {
    let oso = Oso::new(picture(upright()));
    assert_eq!(oso.told(), Told::Size(upright()));
    oso.gives(on_its_side());
    assert!(matches!(oso.told(), Told::Failed(_)));
    let oso = Oso::new(picture(upright()));
    assert_eq!(oso.told(), Told::Size(upright()));
    oso.gives(upright());
    assert_eq!(oso.told(), Told::Frame { place: 0 });
    oso.gives(upright());
    assert!(matches!(oso.told(), Told::Failed(_)));
}

#[test]
fn why_there_is_no_screen_is_told() {
    for (why, last) in [
        (NoScreen::Off, Told::Off),
        (NoScreen::Gone, Told::Gone),
        (
            NoScreen::Missing("SimDevice".into()),
            Told::Missing(Words::new("SimDevice")),
        ),
        (
            NoScreen::Failed("no service".into()),
            Told::Failed(Words::new("no service")),
        ),
    ] {
        let (channel, _, ended) = start(|| Err(why));
        assert_eq!(told(&channel), last);
        drop(channel);
        ended.recv_timeout(Duration::from_secs(20)).unwrap();
    }
}

#[test]
fn the_helper_ends_with_its_channel_while_its_screen_is_still_awaited() {
    let (goes_on, waits) = channel::<()>();
    let shown = Arc::new(Mutex::new((picture(upright()), 1)));
    let late = MadeUp(Arc::clone(&shown));
    let (ours, news, ended) = start(move || {
        let _ = waits.recv();
        Ok(Box::new(late))
    });
    news.tell();
    drop(ours);
    ended.recv_timeout(Duration::from_secs(20)).unwrap();
    // The screen that comes after that goes as it came.
    drop(goes_on);
    let patience = Instant::now() + Duration::from_secs(20);
    while Arc::strong_count(&shown) > 1 {
        assert!(Instant::now() < patience, "the screen is kept");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_helper_ends_with_its_channel_and_lets_its_screen_go() {
    let oso = Oso::new(picture(upright()));
    assert_eq!(oso.told(), Told::Size(upright()));
    drop(oso.channel);
    oso.ended.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(Arc::strong_count(&oso.shown), 1, "the screen is gone");
    // News that comes late finds nobody.
    oso.news.tell();
}
