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
use oso_device::message::{
    Asked, Button, Finger, NoElements, PROTOCOL_VERSION, Point, Told, Typed, Words,
};
use oso_platform::control::ControlStream;
use oso_platform::shared_map::SharedMap;

use super::{News, NoScreen, Now, SETTLES, Screen, serve_with};
use crate::search::Service;

mod elements;
mod settles;
mod typing;

/// What the made-up screen shows, which the test changes, and its picture's number.
type Shown = Arc<Mutex<(Now, u64)>>;

/// What the made-up device was asked with a finger, a button or a key.
#[derive(Debug, PartialEq, Eq)]
enum Did {
    Touch(Finger, u16),
    Press(Button),
    Key(u8),
}

/// Whether it takes touches, and what it was asked.
type Hands = Arc<Mutex<(Option<bool>, Vec<Did>)>>;

/// What a search asks next, if this Mac has what it takes.
type Asks = Arc<Mutex<Option<Box<dyn Service>>>>;

struct MadeUp(Shown, Hands, Asks);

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

    fn hands(&mut self) -> Option<bool> {
        self.1.lock().unwrap().0
    }

    fn touch(&mut self, finger: Finger, at: Point) {
        self.1.lock().unwrap().1.push(Did::Touch(finger, at.x));
    }

    fn press(&mut self, button: Button) {
        self.1.lock().unwrap().1.push(Did::Press(button));
    }

    /// It loses each press of Recents, and says so from a thread of its own.
    fn went(&mut self, told: Box<dyn FnOnce(bool) + Send>) {
        let went = self.1.lock().unwrap().1.last() != Some(&Did::Press(Button::Recents));
        std::thread::spawn(move || told(went));
    }

    fn key(&mut self, key: Typed) {
        self.1.lock().unwrap().1.push(Did::Key(key.code()));
    }

    fn elements(&mut self) -> Result<Box<dyn Service>, NoElements> {
        (self.2.lock().unwrap().take()).ok_or(NoElements::Missing)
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
    hands: Hands,
    service: Asks,
    news: News,
    ended: Receiver<()>,
}

impl Oso {
    /// With a helper whose device shows `now`, past its hello.
    fn new(now: Now) -> Self {
        Self::settling(now, SETTLES)
    }

    /// The same, where a key waits until the finger is up for `settles`.
    fn settling(now: Now, settles: Duration) -> Self {
        let shown = Arc::new(Mutex::new((now, 1)));
        let hands = Hands::default();
        let service = Asks::default();
        let screen = MadeUp(Arc::clone(&shown), Arc::clone(&hands), Arc::clone(&service));
        let (channel, news, ended) = start_with(settles, || Ok(Box::new(screen)));
        Self {
            channel,
            shown,
            hands,
            service,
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

    /// The device takes touches from now on, or no more.
    fn takes(&self, takes: bool) {
        self.hands.lock().unwrap().0 = Some(takes);
        self.news.tell();
        assert_eq!(self.told(), Told::Hands(takes));
    }

    fn touch(&self, finger: Finger, x: u16) {
        let at = Point { x, y: 7 };
        self.channel.ask(Asked::Touch { finger, at }).unwrap();
    }

    fn key(&self, code: u8) {
        let key = Typed::new(code, 0).unwrap();
        self.channel.ask(Asked::Key(key)).unwrap();
    }

    /// What the device was asked, once oso's end is closed and the helper went. oso closes it
    /// after `first` of them: a move that still waits then is left out.
    fn did(self, first: usize) -> Vec<Did> {
        let until = Instant::now() + Duration::from_secs(20);
        while self.hands.lock().unwrap().1.len() < first {
            assert!(Instant::now() < until, "fewer than {first}");
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(self.channel);
        self.ended.recv_timeout(Duration::from_secs(20)).unwrap();
        std::mem::take(&mut self.hands.lock().unwrap().1)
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
    start_with(SETTLES, screen)
}

fn start_with(
    settles: Duration,
    screen: impl FnOnce() -> Result<Box<dyn Screen>, NoScreen> + Send + 'static,
) -> (Channel, News, Receiver<()>) {
    let (ours, theirs) = ControlStream::pair().unwrap();
    let ((say_news, news), (say_ended, ended)) = (channel(), channel());
    std::thread::spawn(move || {
        let theirs = Channel::new(theirs).unwrap();
        serve_with(theirs, settles, move |news| {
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
    let late = MadeUp(Arc::clone(&shown), Hands::default(), Asks::default());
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

#[test]
fn whether_the_device_takes_touches_is_told_once_it_is_known_and_when_it_changes() {
    let oso = Oso::new(Now::Nothing);
    oso.news.tell();
    oso.takes(true);
    oso.news.tell();
    oso.takes(false);
    oso.news.tell();
    assert!(oso.is_quiet());
}

#[test]
fn a_finger_and_the_buttons_reach_the_device_in_their_order() {
    let oso = Oso::new(Now::Nothing);
    oso.takes(true);
    oso.touch(Finger::Down, 1);
    oso.touch(Finger::Moves, 2);
    oso.touch(Finger::Up, 3);
    oso.channel.ask(Asked::Press(Button::Home)).unwrap();
    oso.channel.ask(Asked::Press(Button::Lock)).unwrap();
    assert_eq!(
        oso.did(5),
        [
            Did::Touch(Finger::Down, 1),
            Did::Touch(Finger::Moves, 2),
            Did::Touch(Finger::Up, 3),
            Did::Press(Button::Home),
            Did::Press(Button::Lock),
        ]
    );
}

#[test]
fn it_says_whether_the_last_touch_or_press_before_went_on_to_the_device() {
    let oso = Oso::new(Now::Nothing);
    let handed = |number, on| {
        oso.channel.ask(Asked::Handed { number }).unwrap();
        assert_eq!(oso.told(), Told::Handed { number, on });
    };
    handed(1, false);
    // The device takes none yet.
    oso.touch(Finger::Down, 1);
    oso.touch(Finger::Up, 1);
    handed(2, false);
    oso.takes(true);
    oso.touch(Finger::Down, 2);
    handed(3, false);
    oso.touch(Finger::Up, 2);
    handed(4, true);
    // Of a finger that is not down nothing goes on.
    oso.touch(Finger::Up, 2);
    handed(5, false);
    oso.channel.ask(Asked::Press(Button::Home)).unwrap();
    handed(6, true);
    // The helper passed it on, and the device's own side lost it.
    oso.channel.ask(Asked::Press(Button::Recents)).unwrap();
    handed(6, false);
    oso.takes(false);
    oso.channel.ask(Asked::Press(Button::Home)).unwrap();
    handed(7, false);
}

#[test]
fn a_finger_left_down_comes_up_where_it_was_and_one_that_is_not_down_does_nothing() {
    let oso = Oso::new(Now::Nothing);
    oso.takes(true);
    oso.touch(Finger::Moves, 1);
    oso.touch(Finger::Up, 2);
    oso.touch(Finger::Down, 3);
    oso.touch(Finger::Moves, 4);
    // Its end got lost.
    oso.touch(Finger::Down, 5);
    // And oso goes.
    assert_eq!(
        oso.did(4),
        [
            Did::Touch(Finger::Down, 3),
            Did::Touch(Finger::Moves, 4),
            Did::Touch(Finger::Up, 4),
            Did::Touch(Finger::Down, 5),
            Did::Touch(Finger::Up, 5),
        ]
    );
}

#[test]
fn a_device_that_takes_no_touches_gets_none_and_forgets_its_finger() {
    let oso = Oso::new(picture(upright()));
    // The frame that follows the memory says that the touch before it was read.
    let reads = |layout| {
        oso.gives(layout);
        assert_eq!(oso.told(), Told::Frame { place: 0 });
    };
    assert_eq!(oso.told(), Told::Size(upright()));
    oso.touch(Finger::Down, 1);
    reads(upright());
    oso.takes(true);
    oso.touch(Finger::Moves, 2);
    oso.touch(Finger::Down, 3);
    oso.shows(picture(on_its_side()), 2);
    assert_eq!(oso.told(), Told::Size(on_its_side()));
    reads(on_its_side());
    oso.takes(false);
    oso.channel.ask(Asked::Press(Button::Home)).unwrap();
    assert_eq!(oso.did(1), [Did::Touch(Finger::Down, 3)]);
}

#[test]
fn keys_go_in_their_order_and_oso_is_told_of_each_done_also_one_no_device_took() {
    let oso = Oso::new(Now::Nothing);
    oso.key(4);
    assert_eq!(oso.told(), Told::Typed, "before the device takes any");
    oso.takes(true);
    oso.touch(Finger::Down, 1);
    oso.key(5);
    oso.key(6);
    for _ in 0..2 {
        assert_eq!(oso.told(), Told::Typed);
    }
    let did = [Did::Touch(Finger::Down, 1), Did::Key(5), Did::Key(6)];
    // The finger comes up as oso goes.
    assert_eq!(oso.did(3)[..3], did);
}

#[test]
fn a_device_that_hangs_as_the_keys_go_back_types_none_it_had_not_begun_and_those_after() {
    let oso = Oso::new(Now::Nothing);
    oso.takes(true);
    let hands = Arc::clone(&oso.hands);
    let hangs = hands.lock().unwrap();
    oso.touch(Finger::Down, 1);
    oso.key(5);
    oso.key(6);
    // More of them than the channel holds: once the last is written, the first was read.
    for _ in 0..60_000 {
        oso.channel.ask(Asked::Forget).unwrap();
    }
    oso.key(7);
    drop(hangs);
    for _ in 0..3 {
        assert_eq!(oso.told(), Told::Typed, "also of those dropped");
    }
    assert_eq!(oso.did(2)[..2], [Did::Touch(Finger::Down, 1), Did::Key(7)]);
}

#[test]
fn a_key_that_still_waits_when_oso_goes_is_dropped() {
    let oso = Oso::new(Now::Nothing);
    oso.takes(true);
    let hands = Arc::clone(&oso.hands);
    let hangs = hands.lock().unwrap();
    oso.touch(Finger::Down, 1);
    oso.key(5);
    drop(oso.channel);
    // It goes with its screen still hanging.
    oso.ended.recv_timeout(Duration::from_secs(20)).unwrap();
    drop(hangs);
    let until = Instant::now() + Duration::from_secs(20);
    while Arc::strong_count(&oso.shown) > 1 {
        assert!(Instant::now() < until, "the screen goes");
        std::thread::sleep(Duration::from_millis(1));
    }
    // The finger only if it was down before oso went.
    let did = std::mem::take(&mut hands.lock().unwrap().1);
    assert!(!did.contains(&Did::Key(5)), "{did:?}");
}
