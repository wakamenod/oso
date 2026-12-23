//! Output that has not settled, through a terminal's thread (ADR 0120, Q4 as amended): a line
//! cleared and drawn again in two writes is not shown cleared, one left cleared is, and what
//! must not wait does not. The waits are long ones, so that a slow runner decides nothing.
//!
//! Must not depend on: the UI.

use std::time::Duration;

use super::{Marker, Seen, sh};
use crate::limits::{WAITS, Waits};

/// Longer than any test runs.
const NEVER: Duration = Duration::from_secs(60);

/// Output waits for good, but the first after input, however late a slow runner prints it.
const FOR_INPUT: Waits = Waits {
    hold: NEVER,
    quiet: NEVER,
    most: NEVER,
    after_input: NEVER,
};

/// Reads one key with `sh`, raw.
const KEY: &str = "dd bs=1 count=1 >/dev/null 2>&1";

/// Gives the thread time to send what it should not, and says whether `text` stayed shown.
fn stays(seen: &mut Seen, text: &str) -> bool {
    (0..3).all(|_| {
        std::thread::sleep(Duration::from_millis(100));
        seen.take();
        seen.shows(text)
    })
}

#[test]
fn a_line_cleared_and_drawn_again_in_two_writes_is_not_shown_cleared() {
    let raw = Marker::new("settle-raw");
    let (go, cleared) = (Marker::new("settle-go"), Marker::new("settle-cleared"));
    let script = format!(
        "stty raw -echo; {}; {KEY}; printf 'frame 1'; {}; printf '\\r\\033[2K'; {}; \
         {KEY}; printf 'frame 2'; read x",
        raw.touch(),
        go.awaited(),
        cleared.touch(),
    );
    let mut seen = Seen::start_waiting(sh(&script), FOR_INPUT);
    raw.wait();
    seen.terminal.send(b"a".to_vec()).expect("queued");
    seen.until(|s| s.shows("frame 1"));
    // The program clears the line, and writes the next frame only at the next key.
    go.make();
    cleared.wait();
    assert!(stays(&mut seen, "frame 1"), "{:?}", seen.screen);
    let before = seen.snapshots;
    seen.terminal.send(b"b".to_vec()).expect("queued");
    seen.until(|s| s.snapshots > before);
    assert!(seen.shows("frame 2"), "{:?}", seen.screen);
}

#[test]
fn a_line_left_cleared_is_shown_so() {
    let go = Marker::new("settle-left");
    let mut seen = Seen::start(sh(&format!(
        "printf 'frame 1'; {}; printf '\\r\\033[2K'; read x",
        go.awaited()
    )));
    seen.until(|s| s.shows("frame 1"));
    go.make();
    seen.until(|s| !s.shows("frame 1"));
}

#[test]
fn output_that_is_never_quiet_long_enough_is_shown() {
    let waits = Waits {
        quiet: NEVER,
        ..WAITS
    };
    let mut seen = Seen::start_waiting(sh("printf 'shown'; read x"), waits);
    seen.until(|s| s.shows("shown"));
}

#[test]
fn what_is_typed_echoes_with_no_wait() {
    let mut seen = Seen::start_waiting(sh("read x"), FOR_INPUT);
    seen.terminal.send(b"typed".to_vec()).expect("queued");
    seen.until(|s| s.shows("typed"));
}

#[test]
fn a_password_prompt_is_said_while_output_waits() {
    let off = Marker::new("settle-off");
    let mut seen = Seen::start_waiting(
        sh(&format!(
            "stty -echo; printf 'waits'; {}; read x",
            off.touch()
        )),
        FOR_INPUT,
    );
    off.wait();
    // No output answers this key: its look sees the prompt.
    seen.terminal.send(b"s".to_vec()).expect("queued");
    seen.until(|s| s.echo_off);
}

#[test]
fn output_waiting_when_a_restart_stops_the_reading_is_shown() {
    let printed = Marker::new("settle-export");
    let mut seen = Seen::start_waiting(
        sh(&format!("printf 'last'; {}; read x", printed.touch())),
        FOR_INPUT,
    );
    printed.wait();
    std::thread::sleep(Duration::from_millis(300));
    seen.take();
    assert!(!seen.shows("last"), "{:?}", seen.screen);
    let _exported = seen.terminal.export("a library", 64 << 20);
    seen.until(|s| s.shows("last"));
}
