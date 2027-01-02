//! The thread of a terminal that has no child of its own: another program opens it by its name, and oso holds its other end
//! until that one has it (ADR 0371).
//!
//! Must not depend on: the UI thread's state, or who opens it.
//!
//! - Without the hold the terminal would end before anybody has opened it, or as soon as one that only looked has closed it.
//! - The opener has it once the terminal has a foreground group, which it gets as the opener makes it its controlling one.
//!   Then the master takes the end, as it does of a child's ([`Master::keep`]), and the terminal ends with the opener.

use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use oso_platform::process::pty::{Master, Slave};

use super::{Channels, Running, send_end};
use crate::engine::Engine as _;
use crate::engine::ghostty::Ghostty;
use crate::limits::{self, Waits};
use crate::policy;
use crate::snapshot::Snapshot;
use crate::terminal::opened::Screen;

/// How often it is looked whether somebody has the terminal.
const LOOK_EVERY: Duration = Duration::from_millis(20);

/// The end that is held for the one who is to open the terminal, and until when.
#[derive(Default)]
pub(super) struct Opener(Option<(Slave, Instant)>);

impl Opener {
    /// Gives the end to `master` if somebody has the terminal, or closes it if nobody came in time. Gives when to look again
    /// while it is held.
    pub(super) fn look(&mut self, master: &mut Master, now: Instant) -> Option<Duration> {
        let (_, until) = self.0.as_ref()?;
        let is_there = matches!(master.foreground_group(), Ok(Some(_)));
        if is_there || now >= *until {
            if let Some((end, _)) = self.0.take().filter(|_| is_there) {
                master.keep(end);
            }
            // The terminal may have ended by this: it is read again at once.
            return Some(Duration::ZERO);
        }
        Some(LOOK_EVERY)
    }

    /// Nobody is waited for any longer.
    pub(super) fn comes_no_more(&mut self) {
        self.0 = None;
    }
}

/// Runs the terminal of `ends` to its end, as [`super::run`] does. It holds the second of them for at most `within`.
pub(in crate::terminal) fn run(
    (master, slave): (Master, Slave),
    screen: Screen,
    within: Duration,
    waits: Waits,
    channels: Channels<'_>,
) {
    channels.shared.mark_started();
    let size = limits::clamp(screen.size);
    let mut last = Snapshot::new(size);
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let scrollback = screen.scrollback.min(limits::SCROLLBACK_MAX);
        let mut engine = Ghostty::new(size, scrollback, policy::XTVERSION)
            .ok_or_else(|| io::Error::other("the terminal engine could not start"))?;
        engine.set_palette(&screen.palette);
        let mut running = Running::with(master, None, engine, size, waits, channels);
        running.opener = Opener(Some((slave, Instant::now() + within)));
        let end = running.run();
        last = running.finish();
        Ok((!running.released()).then_some(end))
    }));
    send_end(outcome, last, channels);
}
