//! A size that a terminal draws at before its program is told of it (ADR 0371).
//!
//! Must not depend on: a debugger.

use super::*;

/// A program that is not told its terminal's new size (ADR 0371): what it writes wraps at the new one, and it has the old one
/// until it is told.
#[test]
fn a_size_can_be_drawn_at_before_the_program_is_told_of_it() {
    // Some shells' `read` fails as the signal interrupts it: then it reads again, once.
    let script = "trap 'echo told' WINCH; echo ready; while read line || read line; do stty size; \
         echo 0123456789012345678901234567890123456789; done";
    let mut seen = Seen::start(sh(script));
    let row = |seen: &Seen, wanted: &str| seen.screen.iter().any(|row| row.trim_end() == wanted);
    seen.until(|seen| row(seen, "ready"));
    seen.terminal.resize_untold(size(30, 8));
    seen.until(|seen| seen.size == (30, 8));
    seen.terminal.send(b"\r".to_vec()).unwrap();
    // 40 letters in 30 columns: the rest is on the next row, and nothing is lost.
    seen.until(|seen| row(seen, "012345678901234567890123456789") && row(seen, "0123456789"));
    assert!(row(&seen, "6 40"), "{:?}", seen.screen);
    assert!(!row(&seen, "told"), "{:?}", seen.screen);
    seen.terminal.resize(size(30, 8));
    seen.terminal.send(b"\r".to_vec()).unwrap();
    seen.until(|seen| row(seen, "told"));
    seen.until(|seen| row(seen, "8 30"));
}
