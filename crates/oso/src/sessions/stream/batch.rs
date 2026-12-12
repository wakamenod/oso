//! `oso-native-batch`: a native session's events handed on in batches (ADR 0165), with a call's
//! request and a pause each at once, after the events before them.
//!
//! Must not depend on: the UI thread; it hands on through the function the app gives.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use super::read::Item;
use super::{BATCHES_PER_SECOND, Deliver, MAX_BATCH, Out};
use crate::sessions::native::wire::Event;

/// Hands the reader's events on in batches, at most [`BATCHES_PER_SECOND`] a second and
/// [`MAX_BATCH`] events each. If the reader is gone without saying the process ended, the end
/// is said as one with no status.
pub(super) fn batch(events: &Receiver<Item>, mut deliver: Deliver) {
    let every = Duration::from_secs(1) / BATCHES_PER_SECOND;
    let mut last: Option<Instant> = None;
    let mut batch = Vec::new();
    let flush = |batch: &mut Vec<Event>, deliver: &mut Deliver| {
        if !batch.is_empty() {
            deliver(Out::Events(std::mem::take(batch)));
        }
    };
    while let Ok(item) = events.recv() {
        let mut next = Some(item);
        let deadline = last.map_or_else(Instant::now, |last| last + every);
        loop {
            match next.take() {
                Some(Item::Event(event)) => batch.push(event),
                Some(Item::Asked(requested)) => {
                    flush(&mut batch, &mut deliver);
                    deliver(Out::Asked(requested));
                }
                Some(Item::Paused(rest, kept)) => {
                    flush(&mut batch, &mut deliver);
                    deliver(Out::Paused { rest, kept });
                }
                Some(Item::Ended { status, stderr }) => {
                    flush(&mut batch, &mut deliver);
                    return deliver(Out::Ended { status, stderr });
                }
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
                    flush(&mut batch, &mut deliver);
                    return deliver(Out::Ended {
                        status: None,
                        stderr: String::new(),
                    });
                }
            }
        }
        last = Some(Instant::now());
        flush(&mut batch, &mut deliver);
    }
    flush(&mut batch, &mut deliver);
    deliver(Out::Ended {
        status: None,
        stderr: String::new(),
    });
}
