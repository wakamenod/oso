//! A host that ended with no end of `claude`'s said (ADR 0312, section 9): it crashed, or
//! something killed it. Its connection ends with no end line, while this oso neither let it go
//! nor sent it `SIGTERM`, and the host's process is gone soon after.
//!
//! Must not depend on: the app; the reader looks, on its own thread, before it hands on the
//! stream's end, so that the app finds the crash said when the end comes.
//!
//! - `claude`'s input ended and its output broke with its host, so it ends by itself; one still
//!   running [`CLAUDE_WAIT`] later is sent `SIGTERM` by `Carried`'s rules, by its ID and the start
//!   its host said, on a thread of its own: it is no child of this oso's.

use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::process::{Carried, Signal};

use super::{Host, Hosted, lock};

/// How long a host whose connection ended has to be gone, for its end to be a crash: the
/// connection closes as the process exits, and its parent reaps it soon after.
const GONE_WITHIN: Duration = Duration::from_secs(1);
/// How often a host is looked at meanwhile.
const GONE_POLL: Duration = Duration::from_millis(20);
/// How long `claude` has to end by itself once its host crashed (ADR 0312, section 9).
const CLAUDE_WAIT: Duration = Duration::from_secs(5);

/// Notes in `hosted` whether its host crashed, its connection having ended with no end of
/// `claude`'s: unless this oso let the host go or ended it, the host is gone within
/// [`GONE_WITHIN`]. One that still runs dropped this oso, and is listed as a host. A crash's
/// `claude` is then ended if it does not end by itself.
pub(super) fn look(hosted: &Hosted) {
    if hosted.let_go.load(Ordering::Acquire) {
        return;
    }
    let until = Instant::now() + GONE_WITHIN;
    while !hosted.host.gone() {
        if Instant::now() >= until {
            return;
        }
        thread::sleep(GONE_POLL);
    }
    log::warn!(
        "session host {}: ended unexpectedly, with its claude {}",
        hosted.host.id(),
        hosted.claude
    );
    hosted.crashed.store(true, Ordering::Release);
    end_claude_left(Carried::new(hosted.claude, hosted.claude_started));
}

/// Sends `claude`, whose host crashed, `SIGTERM` if it still runs after [`CLAUDE_WAIT`]: its
/// group while it leads one, else itself, each only while it is the process that started when
/// its host said.
fn end_claude_left(claude: Carried) {
    let ending = thread::Builder::new()
        .name("oso-host-crashed".into())
        .spawn(move || {
            thread::sleep(CLAUDE_WAIT);
            if !matches!(claude.runs(), Ok(true)) {
                return;
            }
            log::warn!(
                "claude {}: still running after its host ended: sent SIGTERM",
                claude.id()
            );
            if claude.signal_group(Signal::Terminate).is_err() {
                let _ = claude.signal(Signal::Terminate);
            }
        });
    if let Err(e) = ending {
        log::warn!(
            "claude {}: not looked at after its host ended: {e}",
            claude.id()
        );
    }
}

impl Host {
    /// Whether its process has ended: a child exited, or another's is gone or another process.
    fn gone(&self) -> bool {
        match self {
            Self::Child(child) => !matches!(lock(child).try_wait(), Ok(None)),
            Self::Attached(host) => !matches!(host.runs(), Ok(true)),
        }
    }
}
