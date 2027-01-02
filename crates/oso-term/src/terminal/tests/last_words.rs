//! The last words of a program that ends at once reach the last snapshot, also where the thread
//! reads them late, and also in a terminal another instance carried over (ADR 0120, "The last
//! words on macOS, as amended"). The program is no shell: macOS's own `/bin/sh` loses none.
//!
//! Must not depend on: the UI.

use std::time::Duration;

use super::handoff::{ROOM, export, hand_over};
use super::{Seen, sh};
use crate::event::End;
use crate::terminal::{Start, Terminal};
use oso_platform::process::Executable;

/// Ends at the first line it is sent, and prints it: the terminal's echo shows it once too.
fn head() -> Start {
    Start {
        executable: Executable::absolute("/usr/bin/head").expect("head"),
        args: ["-n", "1"].map(Into::into).into(),
        ..sh("")
    }
}

/// Has the program end while the thread reads nothing, for longer than macOS waits for a
/// reader, and then reads to the end.
fn ends_unread(seen: &mut Seen) {
    export(seen, &Terminal::library(), ROOM).expect("exported");
    seen.terminal.send(b"last-word\r".to_vec()).expect("queued");
    std::thread::sleep(Duration::from_millis(1500));
    seen.terminal.resume();
    seen.until(|s| s.end().is_some());
    let shown = seen.screen.iter().filter(|line| *line == "last-word");
    assert_eq!(shown.count(), 2, "{:?}", seen.screen);
}

#[test]
fn they_are_shown_however_late_they_are_read() {
    let mut seen = Seen::start(head());
    ends_unread(&mut seen);
    assert!(matches!(seen.end(), Some(End::Exited(status)) if status.success()));
}

#[test]
fn a_carried_terminal_shows_them_too() {
    let mut seen = hand_over(Seen::start(head()), &Terminal::library());
    ends_unread(&mut seen);
    assert!(matches!(seen.end(), Some(End::Closed)), "{:?}", seen.end());
}
