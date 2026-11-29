//! The live rows' read while the view is scrolled back (ADR 0121, "A scrolled-back terminal's
//! state, as amended"), measured on this machine: blocks of rows, crafted screens and a full
//! scrollback. Measurements, not checks; the read's checks are in `raw::snapshot`'s tests.
//!
//! Must not depend on: the thread or the policy.

use super::Ghostty;
use super::tests::{XTVERSION, size};
use crate::engine::Engine;
use crate::limits;
use crate::snapshot::Scroll;

/// The live rows' read while the view is scrolled back (ADR 0121, Q6 as amended), measured on
/// this machine: `cargo test --release -p oso-term --lib measure_live_rows -- --ignored
/// --nocapture`. Each case fills a screen, scrolls the view back and times `live_rows` for 40
/// rows (p50 and p99 of 200): full rows, a blank screen but its last row (every row read), and
/// rows of joined emoji.
#[test]
#[ignore = "a measurement, not a check"]
fn measure_live_rows() {
    use std::io::Write;
    use std::time::Instant;
    type Fill = Box<dyn Fn(u16, u16) -> String>;
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
    let fills: [(&str, Fill); 6] = [
        (
            "full",
            Box::new(|columns, rows| {
                (0..rows)
                    .map(|r| format!("{:x>w$}", r, w = usize::from(columns)))
                    .collect::<Vec<_>>()
                    .join("\r\n")
            }),
        ),
        (
            "blank but the last",
            Box::new(|_, rows| format!("{}> ", "\r\n".repeat(usize::from(rows)))),
        ),
        (
            "written blanks but the last",
            Box::new(|columns, rows| {
                let blank = " ".repeat(usize::from(columns));
                format!("{}> ", format!("{blank}\r\n").repeat(usize::from(rows)))
            }),
        ),
        (
            "erased styled blanks but the last",
            Box::new(|_, rows| format!("{}> ", "\x1b[44m\x1b[2K\r\n".repeat(usize::from(rows)))),
        ),
        (
            "30 marks a cell",
            Box::new(|columns, rows| {
                let cell = format!("e{}", "\u{301}".repeat(30));
                (0..rows)
                    .map(|_| cell.repeat(usize::from(columns)))
                    .collect::<Vec<_>>()
                    .join("\r\n")
            }),
        ),
        (
            "joined emoji",
            Box::new(move |columns, rows| {
                (0..rows)
                    .map(|_| family.repeat(usize::from(columns / 2)))
                    .collect::<Vec<_>>()
                    .join("\r\n")
            }),
        ),
    ];
    let mut err = std::io::stderr();
    for (columns, rows) in [(80, 50), (400, 100), (1000, 500)] {
        for (name, fill) in &fills {
            let mut e = Ghostty::new(size(columns, rows), 1000, XTVERSION).expect("an engine");
            e.feed("old\r\n".repeat(200).as_bytes());
            e.feed(fill(columns, rows).as_bytes());
            e.scroll(Scroll::Lines(-50));
            let mut out = Vec::new();
            let mut times = Vec::new();
            for _ in 0..200 {
                let started = Instant::now();
                assert!(e.live_rows(40, &mut out));
                times.push(started.elapsed());
            }
            times.sort();
            let bytes: usize = out.iter().map(String::len).sum();
            let _ = writeln!(
                err,
                "live_rows {columns}x{rows} {name}: p50 {:?} p99 {:?} ({} rows, {bytes} bytes)",
                times[100],
                times[198],
                out.len()
            );
        }
    }
}

/// The live rows' read of written blank rows under a full scrollback, with the view deep in
/// it: `cargo test --release -p oso-term --lib measure_live_rows_under_a_full_scrollback --
/// --ignored --nocapture`. Each format walks the library's pages, which is why rows are read in
/// blocks (ADR 0121, "A scrolled-back terminal's state, as amended").
#[test]
#[ignore = "a measurement, not a check"]
fn measure_live_rows_under_a_full_scrollback() {
    use std::io::Write;
    use std::time::Instant;
    let mut err = std::io::stderr();
    let mut e =
        Ghostty::new(size(1000, 500), limits::SCROLLBACK_MAX, XTVERSION).expect("an engine");
    let line = format!("{}\r\n", "h".repeat(200));
    for _ in 0..limits::SCROLLBACK_MAX + 1000 {
        e.feed(line.as_bytes());
    }
    let blank = " ".repeat(1000);
    e.feed(format!("{}> ", format!("{blank}\r\n").repeat(500)).as_bytes());
    e.scroll(Scroll::Lines(-90_000));
    let mut out = Vec::new();
    let mut times = Vec::new();
    for _ in 0..200 {
        let started = Instant::now();
        assert!(e.live_rows(40, &mut out));
        times.push(started.elapsed());
    }
    times.sort();
    let _ = writeln!(
        err,
        "live_rows 1000x500 written blanks, full scrollback scrolled deep: p50 {:?} p99 {:?}",
        times[100], times[198]
    );
}
