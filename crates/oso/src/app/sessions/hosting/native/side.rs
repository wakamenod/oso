//! A native session's side questions in the app (ADR 0239): the time-out of the question in
//! flight, written to its CLI as a cancel. Its answers and progress come through the control
//! layer (`control`), and its process's end through `end`. The rules are
//! `sessions::native::side`'s; `/btw`, the float and its keys are the ADR's second part.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - A cancel that cannot be written is dropped: the question is noted as timed out either way,
//!   and its id is forgotten, so a late answer is none.

use std::time::Instant;

use super::NativeSessions;

/// When a native session's side question in flight stops waiting, if one does.
pub(super) fn deadline(natives: &NativeSessions) -> Option<Instant> {
    (natives.map.values())
        .filter_map(|native| native.side.deadline())
        .min()
}

/// Gives up each native session's side question not answered by `now`, and tells its CLI.
pub(super) fn due(natives: &mut NativeSessions, now: Instant) {
    for native in natives.map.values_mut() {
        let Some(line) = native.side.due(native.control.as_mut(), now) else {
            continue;
        };
        if let Some(stream) = native.stream.as_ref()
            && stream.side(line).is_err()
        {
            log::info!("native session: a side question's cancel was not written");
        }
    }
}
