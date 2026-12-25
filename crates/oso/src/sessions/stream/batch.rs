//! `oso-native-batch`: a native session's events handed on in batches (ADR 0165), with a call's
//! request and a pause each at once, after the events before them.
//!
//! Must not depend on: the UI thread; it hands on through the function the app gives.
//!
//! - On a stream through a host, each hand-on acks the host's log up to the last line seen
//!   before it: an ack says the app has the line (ADR 0312, step 3b).

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use super::read::Item;
use super::{BATCHES_PER_SECOND, Deliver, MAX_BATCH, Out};
use crate::sessions::driver::event::Event;

/// What acks a host's log up to a line, on a stream through a host.
pub(super) type Acks = Box<dyn FnMut(u64) + Send>;

/// The function the app gives, and what acks what it was given.
struct Hand {
    deliver: Deliver,
    acks: Option<Acks>,
    /// The last line seen, and the last acked.
    seen: Option<u64>,
    acked: Option<u64>,
}

impl Hand {
    /// Hands `out` on, then acks what was seen before it.
    fn on(&mut self, out: Out) {
        (self.deliver)(out);
        self.ack();
    }

    /// Hands on the events in `batch`, if any, then acks what was seen: every item seen before
    /// was handed on, as items come in order.
    fn flush(&mut self, batch: &mut Vec<Event>) {
        if !batch.is_empty() {
            (self.deliver)(Out::Events(std::mem::take(batch)));
        }
        self.ack();
    }

    fn ack(&mut self) {
        if let Some(acks) = &mut self.acks
            && let Some(seen) = self.seen
            && self.acked != Some(seen)
        {
            acks(seen);
            self.acked = Some(seen);
        }
    }
}

/// Hands the reader's events on in batches, at most [`BATCHES_PER_SECOND`] a second and
/// [`MAX_BATCH`] events each. If the reader is gone without saying the process ended, the end
/// is said as one with no status. With `acks`, the host's log is acked as each hand-on goes.
pub(super) fn batch(events: &Receiver<Item>, deliver: Deliver, acks: Option<Acks>) {
    let every = Duration::from_secs(1) / BATCHES_PER_SECOND;
    let mut last: Option<Instant> = None;
    let mut batch = Vec::new();
    let mut hand = Hand {
        deliver,
        acks,
        seen: None,
        acked: None,
    };
    while let Ok(item) = events.recv() {
        let mut next = Some(item);
        let deadline = last.map_or_else(Instant::now, |last| last + every);
        loop {
            match next.take() {
                Some(Item::Event(event)) => batch.push(event),
                Some(Item::Asked(requested)) => {
                    hand.flush(&mut batch);
                    hand.on(Out::Asked(requested));
                }
                Some(Item::Past(past)) => {
                    hand.flush(&mut batch);
                    hand.on(Out::Past(past));
                }
                Some(Item::Paused(rest, kept)) => {
                    hand.flush(&mut batch);
                    hand.on(Out::Paused { rest, kept });
                }
                Some(Item::Ended { status, stderr }) => {
                    hand.flush(&mut batch);
                    return hand.on(Out::Ended { status, stderr });
                }
                Some(Item::Seen(seq)) => hand.seen = Some(seq),
                None => {}
            }
            let now = Instant::now();
            if batch.len() >= MAX_BATCH || now >= deadline {
                break;
            }
            match events.recv_timeout(deadline.saturating_duration_since(now)) {
                Ok(item) => next = Some(item),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    hand.flush(&mut batch);
                    return hand.on(Out::Ended {
                        status: None,
                        stderr: String::new(),
                    });
                }
            }
        }
        last = Some(Instant::now());
        hand.flush(&mut batch);
    }
    hand.flush(&mut batch);
    hand.on(Out::Ended {
        status: None,
        stderr: String::new(),
    });
}
