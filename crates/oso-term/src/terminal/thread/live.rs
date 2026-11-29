//! The live screen's rows while the view is scrolled back, as `Terminal::read_live` asks them
//! (ADR 0120's host API; ADR 0121, Q6 as amended): a hosted session's state is read from the
//! live screen, and the view the person scrolled back shows other lines. They are read only
//! when they may differ from the last read: after output or a resize, or as the view leaves
//! the bottom. Moving the view over the scrollback reads nothing.
//!
//! Must not depend on: the PTY or the policy; the thread tells it what happened.

use crate::engine::Engine;
use crate::limits;
use crate::snapshot::Snapshot;

/// What the thread keeps for the live rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::terminal) struct Live {
    /// How many rows the UI asked for; 0, the default, reads none.
    rows: u16,
    /// Output or a resize came since the last read, or the UI asked: the rows may differ.
    due: bool,
    /// How far the view was scrolled back in the last snapshot built.
    scrolled: usize,
}

impl Live {
    /// The UI asks for the last `rows` rows, at most `limits::LIVE_ROWS_MAX`; 0 stops it.
    pub(in crate::terminal) fn ask(&mut self, rows: u16) {
        self.rows = rows.min(limits::LIVE_ROWS_MAX);
        self.due = true;
    }

    /// Output or a resize reached the engine: the live rows may have changed.
    pub(in crate::terminal) fn touched(&mut self) {
        self.due = true;
    }

    /// After a snapshot was built into `next`: reads the live rows into it while the view is
    /// scrolled back and they may differ from the last read. Returns whether it put them in,
    /// which is a change worth sending. A read the engine refuses puts nothing in, and is
    /// tried again with the next snapshot built.
    pub(in crate::terminal) fn read(
        &mut self,
        engine: &mut impl Engine,
        next: &mut Snapshot,
    ) -> bool {
        let left_the_bottom = self.scrolled == 0 && next.scrolled > 0;
        self.scrolled = next.scrolled;
        if next.scrolled == 0 {
            // At the bottom the snapshot's rows are the live screen.
            self.due = false;
            return false;
        }
        if self.rows == 0 || !(self.due || left_the_bottom) {
            return false;
        }
        let mut rows = Vec::new();
        if !engine.live_rows(usize::from(self.rows), &mut rows) {
            self.due = true;
            return false;
        }
        next.live = Some(rows);
        self.due = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use oso_platform::process::pty::Size;

    use super::Live;
    use crate::engine::Engine;
    use crate::engine::ghostty::Ghostty;
    use crate::engine::ghostty::tests::XTVERSION;
    use crate::limits;
    use crate::snapshot::{Scroll, Snapshot};

    fn size(columns: u16, rows: u16) -> Size {
        Size {
            columns,
            rows,
            width: 0,
            height: 0,
        }
    }

    /// A terminal of 20 × 4 with 30 lines written, so that the view can scroll back.
    fn engine() -> (Ghostty, Snapshot) {
        let mut engine = Ghostty::new(size(20, 4), 100, XTVERSION).expect("an engine");
        for n in 0..30 {
            engine.feed(format!("line {n}\r\n").as_bytes());
        }
        engine.feed(b"live prompt");
        let mut next = Snapshot::new(size(20, 4));
        engine.snapshot(&mut next, &mut Vec::new());
        (engine, next)
    }

    fn build(engine: &mut Ghostty, next: &mut Snapshot) {
        let mut spare = Vec::new();
        next.clear(&mut spare);
        engine.snapshot(next, &mut spare);
    }

    #[test]
    fn nothing_is_read_at_the_bottom_or_unasked() {
        let (mut engine, mut next) = engine();
        let mut live = Live::default();
        live.ask(limits::LIVE_ROWS_MAX);
        assert!(!live.read(&mut engine, &mut next), "at the bottom");
        assert_eq!(next.live, None);

        let mut unasked = Live::default();
        engine.scroll(Scroll::Lines(-5));
        build(&mut engine, &mut next);
        assert!(!unasked.read(&mut engine, &mut next));
        assert_eq!(next.live, None);
    }

    #[test]
    fn the_view_leaving_the_bottom_reads_the_live_rows_and_scrolling_on_does_not() {
        let (mut engine, mut next) = engine();
        let mut live = Live::default();
        live.ask(3);
        assert!(!live.read(&mut engine, &mut next));
        engine.scroll(Scroll::Lines(-5));
        build(&mut engine, &mut next);
        assert!(next.scrolled > 0);
        assert!(live.read(&mut engine, &mut next));
        assert_eq!(
            next.live.as_deref(),
            Some(
                &[
                    "line 28".to_owned(),
                    "line 29".to_owned(),
                    "live prompt".to_owned()
                ][..]
            ),
            "the live screen's last rows, not the view's"
        );
        engine.scroll(Scroll::Lines(-2));
        build(&mut engine, &mut next);
        assert!(
            !live.read(&mut engine, &mut next),
            "the view moved, the live rows did not"
        );
        assert_eq!(next.live, None);
    }

    #[test]
    fn output_under_a_scrolled_view_reads_them_again() {
        let (mut engine, mut next) = engine();
        let mut live = Live::default();
        live.ask(2);
        live.read(&mut engine, &mut next);
        engine.scroll(Scroll::Lines(-5));
        build(&mut engine, &mut next);
        assert!(live.read(&mut engine, &mut next));
        engine.feed(b"\r\n> idle");
        live.touched();
        build(&mut engine, &mut next);
        assert!(next.scrolled > 0, "output keeps the view where it is");
        assert!(live.read(&mut engine, &mut next));
        assert_eq!(
            next.live.as_deref(),
            Some(&["live prompt".to_owned(), "> idle".to_owned()][..])
        );
        engine.scroll(Scroll::Bottom);
        build(&mut engine, &mut next);
        assert!(!live.read(&mut engine, &mut next), "back at the bottom");
        assert_eq!(next.live, None);
    }

    /// A snapshot's cost while the wheel moves the view, with and without the live rows' read,
    /// on this machine: `cargo test --release -p oso-term --lib measure_wheel -- --ignored
    /// --nocapture`. A 400 × 100 screen, the view moved a line at a time 200 times, with no
    /// output between moves, then with a line of output before each (p50 and p99).
    #[test]
    #[ignore = "a measurement, not a check"]
    fn measure_wheel() {
        use std::io::Write;
        use std::time::Instant;
        let mut err = std::io::stderr();
        for output in [false, true] {
            for asked in [false, true] {
                let mut engine =
                    Ghostty::new(size(400, 100), 10_000, XTVERSION).expect("an engine");
                for n in 0..2000 {
                    engine.feed(format!("{n:x>399}\r\n").as_bytes());
                }
                let mut next = Snapshot::new(size(400, 100));
                let mut spare = Vec::new();
                engine.snapshot(&mut next, &mut spare);
                let mut live = Live::default();
                if asked {
                    live.ask(limits::LIVE_ROWS_MAX);
                }
                engine.scroll(Scroll::Lines(-300));
                let mut times = Vec::new();
                for n in 0..200 {
                    if output {
                        engine.feed(format!("out {n}\r\n").as_bytes());
                        live.touched();
                    }
                    engine.scroll(Scroll::Lines(-1));
                    let started = Instant::now();
                    engine.snapshot(&mut next, &mut spare);
                    live.read(&mut engine, &mut next);
                    times.push(started.elapsed());
                    next.clear(&mut spare);
                }
                times.sort();
                let _ = writeln!(
                    err,
                    "wheel 400x100 output {output} read_live {asked}: p50 {:?} p99 {:?}",
                    times[100], times[198]
                );
            }
        }
    }
}
