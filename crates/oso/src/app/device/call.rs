//! A program's run on the devices' thread, from its start to its end: with a limit, with a bound on what
//! is read of it, and stopped from the UI thread by its [`Handle`].
//!
//! Must not depend on: which program it is, or what it is asked.

use std::process::ExitStatus;
use std::time::{Duration, Instant};

use oso_platform::process::Child;

use super::simctl::{Failed, Handle};
use crate::git::{Long, Next};

/// How often a run that says nothing is looked at.
const POLL: Duration = Duration::from_millis(20);

/// Waits for the end of `child`, `program`'s, which leads a process group of its own and has its output
/// piped: how it ended, and the first bytes it wrote. One that writes over `most` bytes is ended; with no
/// `most` they are dropped unread. `meanwhile` is done while it says nothing, and stops it by a no. One that
/// `goes_on` is not ended by a stop of its handle, only by its limit and oso's exit.
pub(super) fn to_its_end(
    (program, child): (&str, Child),
    input: Option<Vec<u8>>,
    (limit, most): (Duration, Option<usize>),
    (handle, goes_on, meanwhile): (&Handle, bool, &mut dyn FnMut() -> bool),
) -> Result<(ExitStatus, Vec<u8>), Failed> {
    let mut long = Long::adopt(child, input).map_err(|e| Failed::NotStarted(e.to_string()))?;
    handle.runs(Some(long.ender()));
    let begun = Instant::now();
    let (mut wrote, mut late, mut over) = (Vec::new(), false, false);
    let status = loop {
        if handle.ends(goes_on) {
            long.stop();
        } else if begun.elapsed() >= limit {
            late = true;
            long.stop();
        }
        match long.next(POLL) {
            Ok(Next::Out(piece)) => {
                let Some(most) = most else {
                    continue;
                };
                let room = most.saturating_sub(wrote.len());
                if piece.len() > room {
                    over = true;
                    long.stop();
                }
                wrote.extend_from_slice(&piece[..room.min(piece.len())]);
            }
            Ok(Next::Quiet) => {
                if !meanwhile() {
                    long.stop();
                }
            }
            Ok(Next::Ended(status)) => break Ok(status),
            Err(e) => break Err(e.to_string()),
        }
    };
    // Reaped: its number may be another's by now.
    handle.runs(None);
    match status {
        _ if late => Err(Failed::TimedOut(limit)),
        _ if over => Err(Failed::Said(format!("{program} wrote more than oso reads"))),
        _ if long.stopped() => Err(Failed::Stopped),
        Err(why) => Err(Failed::Said(why)),
        Ok(status) => Ok((status, wrote)),
    }
}
