//! The hands on a simulator (ADR 0357, steps 3 and 4): its input service, whether that answers, and
//! the messages for a finger, a button and a key.
//!
//! Must not depend on: how the service's connection is got, or what oso is told; it says whether
//! touches are taken, and when to look again.
//!
//! - A connection to the service can be made, and takes messages, also while no service is behind it.
//!   So it is asked first, with a message that it must answer and that presses nothing: the end of
//!   no key.
//! - The service starts when it is first asked, and may fail while the device still boots. So one that
//!   does not answer is asked again, [`TRIES`] times in all.
//! - A service that goes takes the finger with it. The device takes no touch then, and it is asked
//!   again at once.
//! - A finger's place is a part of the screen as the simulator has it, upright, from 0 to 1.

use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchRetained, DispatchTime};
use oso_device::message::{Button, Finger, Typed};

use super::xpc::{Connection, Message, Object, Xpc};

/// The simulator's service for fingers and buttons.
pub(super) const SERVICE: &str = "com.apple.coredevice.feature.remote.hid.digitizer";
/// The same, as a message names it.
const FEATURE: &CStr = c"com.apple.coredevice.feature.remote.hid.digitizer";

/// How long it may take to answer: it may have to start first.
const PATIENCE: Duration = Duration::from_secs(4);
/// How long after it did not answer it is asked again: the system starts one that failed only some
/// seconds later.
const AGAIN: Duration = Duration::from_secs(4);
/// How often it is asked in a row.
const TRIES: u8 = 5;
/// How long after its first answer it may still lose what it gets.
const SETTLES: Duration = Duration::from_millis(200);
/// What was sent this long before the end may not have come to the device yet, and how long the end
/// waits for that. The helper has half a second for all of its end.
const FRESH: Duration = Duration::from_secs(1);
const DRAINS: Duration = Duration::from_millis(200);

/// The message for a key of a keyboard's.
const KEY: &CStr = c"IndigoKeyboardButtonEvent";
/// The page of the buttons in the HID usage tables (Consumer), the menu button and the power button.
const BUTTONS: u64 = 0x0c;
const HOME: u64 = 0x40;
const LOCK: u64 = 0x30;
/// A button or a key goes down, or up.
const DOWN: u64 = 1;
const UP: u64 = 2;

pub(super) struct Hands {
    /// None if this macOS lacks a call.
    xpc: Option<Arc<Xpc>>,
    queue: DispatchRetained<DispatchQueue>,
    /// Says that there is something to look at.
    news: Arc<dyn Fn() + Send + Sync>,
    at: At,
    /// How often it may still be asked.
    left: u8,
    /// Whether it takes touches, once that is known.
    takes: Option<bool>,
    /// When a finger or a button was sent last.
    sent: Option<Instant>,
}

enum At {
    /// It is asked from then on.
    Due(Instant),
    /// It was asked, and has until then.
    Asked(Connection, Arc<Heard>, Instant),
    Answers(Connection, Arc<Heard>),
    /// It is asked no more.
    Never,
}

/// What came of a connection, on its queue.
#[derive(Default)]
struct Heard {
    answered: AtomicBool,
    lost: AtomicBool,
}

impl Hands {
    pub(super) fn new(
        xpc: Option<Xpc>,
        queue: DispatchRetained<DispatchQueue>,
        news: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            xpc: xpc.map(Arc::new),
            queue,
            news: Arc::new(news),
            at: At::Due(Instant::now()),
            left: TRIES,
            takes: None,
            sent: None,
        }
    }

    /// Whether the device takes touches; `None` while that is not known. It asks when that is due,
    /// over what `connect` gives, and waits for nothing.
    pub(super) fn look(
        &mut self,
        now: Instant,
        connect: impl FnOnce(&Xpc) -> Option<Object>,
    ) -> Option<bool> {
        match &self.at {
            At::Asked(_, heard, _) if heard.answered.load(Ordering::Acquire) => {
                // What it says of its end comes after this, and is seen at the next look.
                if let At::Asked(connection, heard, _) = std::mem::replace(&mut self.at, At::Never)
                {
                    self.at = At::Answers(connection, heard);
                }
                self.left = TRIES;
                self.takes = Some(true);
            }
            At::Asked(_, heard, until) if heard.lost.load(Ordering::Acquire) || now >= *until => {
                self.fails(now);
            }
            At::Answers(_, heard) if heard.lost.load(Ordering::Acquire) => {
                self.takes = Some(false);
                self.asks(now, connect);
            }
            At::Due(due) if now >= *due => self.asks(now, connect),
            _ => {}
        }
        self.takes
    }

    /// The finger does this, at this point of the screen.
    pub(super) fn touch(&mut self, finger: Finger, (x, y): (f64, f64)) {
        let does = match finger {
            Finger::Down => 0,
            Finger::Moves => 1,
            Finger::Up => 2,
        };
        self.sends(c"IndigoDigitizerEvent", |xpc| {
            let point = xpc.message()?.part(c"x", x).part(c"y", y);
            let event = xpc.message()?.with(c"pointOne", &point);
            // Not from an edge, and on the device's own screen.
            let event = event.count(c"eventType", does).count(c"edge", 0);
            Some(event.count(c"target", 0))
        });
    }

    /// Presses `button` and lets it go.
    pub(super) fn press(&mut self, button: Button) {
        let code = match button {
            Button::Home => HOME,
            Button::Lock => LOCK,
            // An iPhone has no such buttons.
            Button::Back | Button::Recents => return,
        };
        for state in [DOWN, UP] {
            self.sends(c"IndigoButtonEvent", |xpc| {
                let event = xpc.message()?.count(c"usagePage", BUTTONS);
                Some(event.count(c"usageCode", code).count(c"state", state))
            });
        }
    }

    /// Presses `key` with what is held down with it, and lets all of it go, the other way round.
    pub(super) fn key(&mut self, key: Typed) {
        let down = key.held().chain([key.code()]).map(|code| (code, DOWN));
        let up = [key.code()].into_iter().chain(key.held().rev());
        for (code, state) in down.chain(up.map(|code| (code, UP))) {
            self.sends(KEY, |xpc| {
                Some(
                    xpc.message()?
                        .count(c"usageCode", code.into())
                        .count(c"state", state),
                )
            });
        }
    }

    /// Waits a moment, at the end, until the service has what was sent just now: a finger that comes
    /// up only then must not be lost with the connection.
    pub(super) fn leaves(&mut self) {
        let fresh = self.sent.is_some_and(|sent| sent.elapsed() < FRESH);
        if let (true, Some(xpc), At::Answers(connection, _)) = (fresh, &self.xpc, &self.at)
            && let Some(question) = question(xpc)
        {
            let (say, said) = mpsc::channel();
            connection.ask(&question, &self.queue, move |_| {
                let _ = say.send(());
            });
            let _ = said.recv_timeout(DRAINS);
        }
        self.at = At::Never;
    }

    /// Asks the service whether it is there.
    fn asks(&mut self, now: Instant, connect: impl FnOnce(&Xpc) -> Option<Object>) {
        let Some(xpc) = &self.xpc else {
            self.takes = Some(false);
            self.at = At::Never;
            return;
        };
        let Some((object, question)) = connect(xpc).zip(question(xpc)) else {
            return self.fails(now);
        };
        let heard = Arc::new(Heard::default());
        let (its, news) = (Arc::clone(&heard), Arc::clone(&self.news));
        let connection = Connection::open(Arc::clone(xpc), object, &self.queue, move || {
            its.lost.store(true, Ordering::Release);
            news();
        });
        let (its, news, queue) = (
            Arc::clone(&heard),
            Arc::clone(&self.news),
            self.queue.clone(),
        );
        connection.ask(&question, &self.queue, move |answered| {
            let (its, news) = (Arc::clone(&its), Arc::clone(&news));
            if answered.is_some() {
                later(&queue, SETTLES, move || {
                    its.answered.store(true, Ordering::Release);
                    news();
                });
            } else {
                its.lost.store(true, Ordering::Release);
                news();
            }
        });
        self.at = At::Asked(connection, heard, now + PATIENCE);
        self.wakes(PATIENCE);
    }

    /// It did not answer.
    fn fails(&mut self, now: Instant) {
        self.takes = Some(false);
        self.left -= 1;
        if self.left == 0 {
            self.at = At::Never;
        } else {
            self.at = At::Due(now + AGAIN);
            self.wakes(AGAIN);
        }
    }

    /// Has news told in that time.
    fn wakes(&self, after: Duration) {
        let news = Arc::clone(&self.news);
        later(&self.queue, after, move || news());
    }

    /// Sends a message of this kind with what `payload` makes, if the service answers.
    fn sends<'a>(&'a mut self, kind: &CStr, payload: impl FnOnce(&'a Xpc) -> Option<Message<'a>>) {
        if let (Some(xpc), At::Answers(connection, _)) = (&self.xpc, &self.at)
            && let Some(message) = payload(xpc).and_then(|it| message(xpc, kind, false, &it))
        {
            connection.send(&message);
            self.sent = Some(Instant::now());
        }
    }
}

fn later(queue: &DispatchQueue, after: Duration, does: impl FnOnce() + Send + 'static) {
    if let Ok(when) = DispatchTime::try_from(after) {
        // It gives no error: the crate says it of times that this type cannot hold.
        let _ = queue.after(when, does);
    }
}

/// What the service must answer, and does nothing for: the end of the key 0, which is none.
fn question(xpc: &Xpc) -> Option<Message<'_>> {
    let no_key = xpc.message()?.count(c"usageCode", 0).count(c"state", UP);
    message(xpc, KEY, true, &no_key)
}

fn message<'a>(
    xpc: &'a Xpc,
    kind: &CStr,
    asks: bool,
    payload: &Message<'_>,
) -> Option<Message<'a>> {
    let message = xpc.message()?.text(c"messageType", kind);
    let message = message.text(c"featureIdentifier", FEATURE);
    Some(message.is(c"isBarrier", asks).with(c"payload", payload))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use dispatch2::DispatchQueue;
    use oso_device::message::{Button, COMMAND, Finger, SHIFT, Typed};

    use super::super::xpc::{Object, Xpc, peer::Peer};
    use super::{AGAIN, Hands, PATIENCE, SERVICE, TRIES};

    fn hands() -> (Hands, Receiver<()>) {
        let (tell, news) = channel();
        let queue = DispatchQueue::new("dev.oso.hands", None);
        let hands = Hands::new(Xpc::load(), queue, move || {
            let _ = tell.send(());
        });
        (hands, news)
    }

    /// Looks at each news until it is `takes`.
    fn until(hands: &mut Hands, news: &Receiver<()>, peer: &Peer, takes: Option<bool>) {
        while hands.look(Instant::now(), |_| peer.connection()) != takes {
            news.recv_timeout(Duration::from_secs(20)).unwrap();
        }
    }

    fn said(kind: &str, asks: bool, what: &str) -> (String, String, bool, String) {
        (kind.into(), SERVICE.into(), asks, what.into())
    }

    fn question() -> (String, String, bool, String) {
        said("IndigoKeyboardButtonEvent", true, "0x0 0x0 2")
    }

    #[test]
    fn a_service_that_answers_gets_the_finger_and_the_buttons_in_order() {
        let (peer, (mut hands, news)) = (Peer::new(Some(Duration::ZERO)), hands());
        // Before it answered, nothing goes to it.
        hands.touch(Finger::Down, (0.5, 0.5));
        assert_eq!(hands.look(Instant::now(), |_| peer.connection()), None);
        hands.touch(Finger::Down, (0.5, 0.5));
        until(&mut hands, &news, &peer, Some(true));
        hands.touch(Finger::Down, (0.25, 0.5));
        hands.touch(Finger::Moves, (0.25, 0.75));
        hands.touch(Finger::Up, (0.0, 1.0));
        hands.press(Button::Home);
        hands.press(Button::Lock);
        assert_eq!(peer.said(), question());
        for what in [
            "0 0.250 0.500 0 0",
            "1 0.250 0.750 0 0",
            "2 0.000 1.000 0 0",
        ] {
            assert_eq!(peer.said(), said("IndigoDigitizerEvent", false, what));
        }
        for what in ["0xc 0x40 1", "0xc 0x40 2", "0xc 0x30 1", "0xc 0x30 2"] {
            assert_eq!(peer.said(), said("IndigoButtonEvent", false, what));
        }
        // The end is after all of them.
        hands.leaves();
        assert_eq!(peer.said(), question());
        hands.touch(Finger::Down, (0.5, 0.5));
        assert!(peer.is_quiet());
    }

    #[test]
    fn a_key_goes_down_and_up_within_what_is_held_with_it() {
        let (peer, (mut hands, news)) = (Peer::new(Some(Duration::ZERO)), hands());
        until(&mut hands, &news, &peer, Some(true));
        assert_eq!(peer.said(), question());
        hands.key(Typed::new(4, 0).unwrap());
        hands.key(Typed::new(25, SHIFT | COMMAND).unwrap());
        for what in [
            "0x0 0x4 1",
            "0x0 0x4 2",
            "0x0 0xe1 1",
            "0x0 0xe3 1",
            "0x0 0x19 1",
            "0x0 0x19 2",
            "0x0 0xe3 2",
            "0x0 0xe1 2",
        ] {
            assert_eq!(peer.said(), said("IndigoKeyboardButtonEvent", false, what));
        }
        assert!(peer.is_quiet());
    }

    #[test]
    fn the_end_waits_until_a_slow_service_has_the_finger_that_came_up() {
        let peer = Peer::new(Some(Duration::from_millis(20)));
        let (mut hands, news) = hands();
        until(&mut hands, &news, &peer, Some(true));
        assert_eq!(peer.has(), [question()]);
        hands.touch(Finger::Down, (0.5, 0.5));
        hands.touch(Finger::Up, (0.5, 0.5));
        hands.leaves();
        let touch = |what| said("IndigoDigitizerEvent", false, what);
        let all = [
            touch("0 0.500 0.500 0 0"),
            touch("2 0.500 0.500 0 0"),
            question(),
        ];
        assert_eq!(peer.has(), all);
    }

    #[test]
    fn a_service_that_never_answers_is_asked_a_few_times_and_gets_nothing_else() {
        let (peer, (mut hands, _news)) = (Peer::new(None), hands());
        let mut now = Instant::now();
        assert_eq!(hands.look(now, |_| peer.connection()), None);
        for left in (0..TRIES).rev() {
            assert_eq!(peer.said(), question());
            now += PATIENCE;
            assert_eq!(hands.look(now, |_| peer.connection()), Some(false));
            hands.touch(Finger::Down, (0.5, 0.5));
            let early = hands.look(now, |_| -> Option<Object> { panic!("too early") });
            assert_eq!(early, Some(false));
            now += AGAIN;
            if left > 0 {
                assert_eq!(hands.look(now, |_| peer.connection()), Some(false));
            }
        }
        let never = hands.look(now + AGAIN, |_| -> Option<Object> { panic!("asked again") });
        assert_eq!(never, Some(false));
        assert!(peer.is_quiet());
    }

    #[test]
    fn a_service_that_dies_takes_no_touch_until_it_answers_again() {
        let (peer, (mut hands, news)) = (Peer::new(Some(Duration::ZERO)), hands());
        until(&mut hands, &news, &peer, Some(true));
        assert_eq!(peer.said(), question());
        peer.dies();
        until(&mut hands, &news, &peer, Some(false));
        hands.touch(Finger::Moves, (0.5, 0.5));
        until(&mut hands, &news, &peer, Some(true));
        assert_eq!(peer.said(), question());
        assert!(peer.is_quiet(), "a finger of before is not sent on");
    }

    #[test]
    fn with_no_way_to_the_service_there_is_no_touch() {
        let (_, news) = hands();
        drop(news);
        let queue = DispatchQueue::new("dev.oso.hands", None);
        let mut hands = Hands::new(None, queue, || {});
        let asked = hands.look(Instant::now(), |_| -> Option<Object> { panic!("no calls") });
        assert_eq!(asked, Some(false));
    }
}
