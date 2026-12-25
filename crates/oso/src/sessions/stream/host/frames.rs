//! What oso sends a session's host besides the agent's input (ADR 0312, step 3b): the thread that writes
//! each frame, and the pins.
//!
//! Must not depend on: `app` or what the lines say.

use std::sync::mpsc::{Receiver, Sender};

use oso_platform::control::{ControlStream, Cut};
use oso_session_host::wire::{ToHost, write_frame};

use crate::sessions::stream::batch::Acks;

/// What acks the host's log up to a line.
pub(super) fn acks(frames: Sender<Vec<u8>>) -> Acks {
    Box::new(move |seq| {
        let _ = frames.send(ToHost::Ack(seq).to_bytes());
    })
}

/// Writes each frame `to_write` gives to `connection`, until every sender has gone or a write
/// fails; then cuts the reader, and the host reads the end.
pub(super) fn write_frames(mut connection: ControlStream, cut: &Cut, to_write: &Receiver<Vec<u8>>) {
    while let Ok(frame) = to_write.recv() {
        if write_frame(&mut connection, &frame).is_err() {
            break;
        }
    }
    cut.cut();
}

/// Pins in the host's log each line of `now` that is not `pinned` yet, then unpins the others.
pub(super) fn pin_all(now: Vec<u64>, pinned: &mut Vec<u64>, frames: &Sender<Vec<u8>>) {
    if now == *pinned {
        return;
    }
    let pin = now.iter().filter(|seq| !pinned.contains(seq));
    let unpin = pinned.iter().filter(|seq| !now.contains(seq));
    let sent = (pin.map(|seq| ToHost::Pin(*seq)))
        .chain(unpin.map(|seq| ToHost::Unpin(*seq)))
        .try_for_each(|frame| frames.send(frame.to_bytes()));
    if sent.is_ok() {
        *pinned = now;
    }
}
