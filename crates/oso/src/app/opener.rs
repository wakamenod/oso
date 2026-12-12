//! Waiting for the system's opener, which a feature's thread started on a page (ADR 0127, step
//! 5a; ADR 0191): a short wait for its exit, then a thread of its own that reaps it.
//!
//! Must not depend on: what was opened; the caller says it.

pub(super) mod address;

use std::thread;
use std::time::{Duration, Instant};

use oso_platform::process::Child;

/// How long the system's opener is waited for before it is reaped on a thread of its own.
const OPENER_WAIT: Duration = Duration::from_secs(2);

/// What starting the opener on `shown`, the address as the echo area says it, came to: `child`
/// is waited for a little, then reaped on a thread of its own.
pub(super) fn opened(child: std::io::Result<Child>, shown: &str) -> String {
    let mut child = match child {
        Ok(child) => child,
        Err(e) => return format!("Cannot open {shown}: {e}"),
    };
    let deadline = Instant::now() + OPENER_WAIT;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return format!("Opened {shown}"),
            Ok(Some(status)) => {
                return format!("The system's opener failed ({status}) for {shown}");
            }
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(e) => return format!("Cannot open {shown}: {e}"),
        }
    }
    // An opener that waits for the browser is reaped on a thread of its own.
    let reaped = thread::Builder::new()
        .name("oso-opener-reap".into())
        .spawn(move || {
            let _ = child.wait();
        });
    if let Err(e) = reaped {
        log::warn!("cannot wait for the system's opener: {e}");
    }
    format!("Opening {shown}")
}
