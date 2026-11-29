//! The local time zone's offset from UTC, for what day it is (ADR 0193): read on a thread of its
//! own, `oso-utc-offset`, at start and once a minute, as reading it may read the time zone's file,
//! and sent to the UI thread when it changes, which keeps it in the editor.
//!
//! Must not depend on: editor state; it reads the offset and sends it.

use std::time::{Duration, SystemTime};

use oso_platform::file_meta;

use super::{UserEvent, Waker};

/// How often the offset is read again, so that a change of zone or of summer time is taken
/// within a minute.
const EVERY: Duration = Duration::from_secs(60);

/// Starts the thread that reads the offset, which ends once the event loop is gone.
pub(super) fn start(waker: &Waker) {
    let waker = waker.clone();
    let started = std::thread::Builder::new()
        .name("oso-utc-offset".into())
        .spawn(move || {
            watch(
                || file_meta::utc_offset_at(SystemTime::now()),
                |offset| waker.send(UserEvent::UtcOffset(offset)),
                || std::thread::sleep(EVERY),
            );
        });
    if let Err(e) = started {
        log::warn!("not reading the local time zone: dates are UTC's: {e}");
    }
}

/// Reads the offset with `read`, sends it with `send` the first time and whenever it changed, and
/// waits with `wait` between reads, until `send` says no one takes it.
fn watch(read: impl Fn() -> Option<i32>, send: impl Fn(Option<i32>) -> bool, wait: impl Fn()) {
    let mut sent = None;
    loop {
        let offset = read();
        if sent != Some(offset) {
            if !send(offset) {
                return;
            }
            sent = Some(offset);
        }
        wait();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::watch;

    #[test]
    fn it_sends_the_first_reading_and_each_change_until_no_one_takes_it() {
        let readings = [
            Some(3600),
            Some(3600),
            None,
            Some(7200),
            Some(7200),
            Some(0),
        ];
        let at = Cell::new(0);
        let sent = RefCell::new(Vec::new());
        watch(
            || readings[at.get()],
            |offset| {
                sent.borrow_mut().push(offset);
                // The loop is gone once the last reading is sent.
                at.get() + 1 < readings.len()
            },
            || at.set(at.get() + 1),
        );
        assert_eq!(*sent.borrow(), [Some(3600), None, Some(7200), Some(0)]);
    }
}
