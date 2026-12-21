//! The review thread's queue: carries wait aside in order across a newer request, a carry is
//! never counted as waiting, and each carry is answered as failed, in order, once the root is
//! revoked.
//!
//! Must not depend on: `app`, `dispatch` or winit; these drive the queue and the thread
//! directly, and run no git.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use oso_core::review::{Base, Review, Shape};

use super::tests::scratch_dir;
use super::{
    Asked, Report, Request, Reviewer, TrustedRoot, Waiting, next_request, pull, send_request,
};

/// A carry of the comments on `path`, of which a review with none has nothing to carry.
fn carry(path: &[u8]) -> Request {
    let shape = Arc::new(Shape::new(Base::Unknown, Vec::new()).unwrap());
    Request::Carry(Review::new().carry(path, shape))
}

/// What `request` is: `carry a` for a carry of `a`'s comments, else its kind.
fn what(request: Option<Request>) -> String {
    match request {
        None => "none".into(),
        Some(Request::Carry(carry)) => {
            let shown = format!("{carry:?}");
            let path = shown
                .strip_prefix("Carry { path: [")
                .and_then(|rest| rest.split(']').next())
                .unwrap_or_default();
            let bytes: Vec<u8> = path.split(", ").filter_map(|b| b.parse().ok()).collect();
            format!("carry {}", String::from_utf8_lossy(&bytes))
        }
        Some(Request::Open(_)) => "open".into(),
        Some(Request::Stage(_)) => "stage".into(),
        Some(Request::Look) => "look".into(),
        Some(Request::Refresh { first, .. }) => format!("refresh {}", first.len()),
        Some(Request::Baseline) => "baseline".into(),
        Some(Request::Jump(jump)) => format!("jump {}", jump.ticket),
        Some(Request::Since(ask)) => format!("since {}", &ask.tip.as_str()[..7]),
    }
}

struct Queue {
    send: Sender<Request>,
    queue: Receiver<Request>,
    held: RefCell<Waiting>,
    waiting: AtomicUsize,
}

impl Queue {
    fn new() -> Queue {
        let (send, queue) = mpsc::channel();
        Queue {
            send,
            queue,
            held: RefCell::new(Waiting::default()),
            waiting: AtomicUsize::new(0),
        }
    }

    fn ask(&self, request: Request) {
        assert!(send_request(&self.send, &self.waiting, request));
    }

    fn next(&self) -> String {
        what(next_request(&self.queue, &self.held, &self.waiting))
    }

    /// What the running request's carries take: the queue pulled, then the oldest held.
    fn carry_between_files(&self) -> String {
        pull(&self.queue, &self.held, &self.waiting);
        what(
            self.held
                .borrow_mut()
                .asides
                .pop_front()
                .map(crate::review::Aside::into_request),
        )
    }

    fn waiting(&self) -> usize {
        self.waiting.load(Ordering::SeqCst)
    }
}

#[test]
fn carries_stay_in_order_across_a_newer_request() {
    let q = Queue::new();
    q.ask(carry(b"a"));
    q.ask(Request::Refresh {
        first: Vec::new(),
        person: true,
    });
    q.ask(carry(b"b"));
    q.ask(carry(b"c"));
    q.ask(Request::Baseline);
    q.ask(carry(b"d"));
    assert_eq!(q.waiting(), 2);
    assert_eq!(q.next(), "carry a");
    // The refresh takes b and c aside, and stops at the baseline, which waits as the next.
    assert_eq!(q.next(), "refresh 0");
    assert_eq!(q.waiting(), 0);
    // Between the refresh's files: b first, while d waits in the queue behind the baseline.
    assert_eq!(q.carry_between_files(), "carry b");
    assert_eq!(q.next(), "baseline");
    // Between the baseline's runs: c, then d and e pulled after it.
    q.ask(carry(b"e"));
    assert_eq!(q.carry_between_files(), "carry c");
    assert_eq!(q.next(), "carry d");
    assert_eq!(q.next(), "carry e");
    assert_eq!(q.waiting(), 0);
}

#[test]
fn a_carry_is_never_counted_as_waiting() {
    let q = Queue::new();
    q.ask(carry(b"a"));
    assert_eq!(q.waiting(), 0, "sent");
    assert_eq!(q.carry_between_files(), "carry a");
    assert_eq!(q.waiting(), 0, "pulled");
    q.ask(carry(b"b"));
    assert_eq!(q.next(), "carry b");
    assert_eq!(q.waiting(), 0, "taken");
    q.ask(Request::Refresh {
        first: Vec::new(),
        person: true,
    });
    q.ask(carry(b"c"));
    assert_eq!(q.waiting(), 1);
    assert_eq!(q.next(), "refresh 0");
    assert_eq!(q.waiting(), 0, "taken aside by the refresh");
    assert_eq!(q.next(), "carry c");
    assert_eq!(q.waiting(), 0);
    // A send to a thread that has ended counts nothing either.
    let (send, queue) = mpsc::channel();
    drop(queue);
    let waiting = AtomicUsize::new(0);
    assert!(!send_request(&send, &waiting, Request::Baseline));
    assert!(!send_request(&send, &waiting, carry(b"d")));
    assert_eq!(waiting.load(Ordering::SeqCst), 0);
}

#[test]
fn queued_carries_are_answered_as_failed_in_order_once_the_root_is_revoked() {
    let dir = scratch_dir("queue-revoked");
    let root = TrustedRoot::for_tests(dir.clone());
    let (sent, got) = mpsc::channel();
    let reviewer = Reviewer::start(root.clone(), None, move |report| {
        let asked = match report {
            Report::Failed { asked, .. } => Some(asked),
            _ => None,
        };
        sent.send(asked).is_ok()
    })
    .unwrap();
    root.revoke();
    // Whether the thread takes the refresh before `c` comes or with it aside, `c` is answered
    // after it; a request after `c` might go first, as a newer request does, so none is sent.
    for request in [
        carry(b"a"),
        carry(b"b"),
        Request::Refresh {
            first: Vec::new(),
            person: true,
        },
        carry(b"c"),
    ] {
        assert!(reviewer.ask(request));
    }
    let answers: Vec<Option<Asked>> = (0..4)
        .map(|_| got.recv_timeout(Duration::from_secs(20)).unwrap())
        .collect();
    let carry = Some(Asked::Carry);
    assert_eq!(answers, [carry, carry, Some(Asked::Refresh), carry]);
    assert!(
        got.recv_timeout(Duration::from_millis(50)).is_err(),
        "no more"
    );
    drop(reviewer);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A jump with the host's `ticket`, to a side of no text.
fn jump(ticket: u64) -> Request {
    Request::Jump(crate::review::jump::Jump {
        ticket,
        ask: crate::review::jump::Ask::Side {
            bytes: Arc::from(&b""[..]),
        },
        tree: None,
    })
}

#[test]
fn a_jump_waits_with_the_carries_uncounted_and_only_the_latest_waiting_stays() {
    let q = Queue::new();
    q.ask(Request::Refresh {
        first: Vec::new(),
        person: true,
    });
    q.ask(carry(b"a"));
    q.ask(jump(1));
    q.ask(jump(2));
    assert_eq!(q.waiting(), 1, "only the refresh");
    assert_eq!(q.next(), "refresh 0");
    // Between the refresh's files: the carry, then the latest jump alone.
    assert_eq!(q.carry_between_files(), "carry a");
    assert_eq!(q.carry_between_files(), "jump 2");
    assert_eq!(q.carry_between_files(), "none");
    // With nothing running, a jump is answered next, and a later one pulled drops the earlier.
    q.ask(jump(3));
    assert_eq!(q.next(), "jump 3");
    q.ask(jump(4));
    q.ask(jump(5));
    assert_eq!(q.carry_between_files(), "jump 5");
    assert_eq!(q.waiting(), 0);
}

/// An ask of what changed since a pull request's last review, to the tip of `n`s.
fn since(n: u8) -> Request {
    let id = |b: u8| crate::git::Id::parse(&[b; 40]).unwrap();
    Request::Since(crate::review::commits::SinceAsk {
        from: crate::review::commits::Checkpoint {
            base: id(b'a'),
            head: id(b'b'),
        },
        base: id(b'c'),
        tip: id(b'0' + n),
    })
}

#[test]
fn a_since_ask_waits_uncounted_behind_a_reading_the_latest_alone_and_never_between_files() {
    let q = Queue::new();
    q.ask(Request::Open(super::Scope::Uncommitted));
    q.ask(since(1));
    q.ask(since(2));
    q.ask(carry(b"a"));
    assert_eq!(q.waiting(), 1, "only the open is counted");
    assert_eq!(q.next(), "open");
    // Between the open's files: the carry, never the ask.
    assert_eq!(q.carry_between_files(), "carry a");
    assert_eq!(q.carry_between_files(), "none");
    // Once nothing else waits, the latest ask alone.
    assert_eq!(q.next(), "since 2222222");
    // Held while a refresh runs, the ask goes before a look.
    q.ask(Request::Refresh {
        first: Vec::new(),
        person: false,
    });
    q.ask(Request::Look);
    q.ask(since(3));
    assert_eq!(q.next(), "refresh 0");
    assert_eq!(q.next(), "since 3333333", "before the look");
    assert_eq!(q.next(), "look");
}
