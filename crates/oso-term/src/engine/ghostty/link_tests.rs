//! OSC 8 links as a snapshot's rows and copy mode's copy carry them (ADR 0120, "OSC 52 writes
//! and links, as amended"): runs of cells with their target, the same target shared, a wide
//! character's cells in its run, and a target that may not be one left out.
//!
//! Must not depend on: the thread or the policy.

use std::ops::Range;
use std::sync::Arc;

use super::tests::{engine, snapshot};
use crate::engine::Engine;
use crate::snapshot::{Link, Row, Scroll};

fn link(columns: Range<u16>, target: &str) -> Link {
    Link {
        columns,
        target: Arc::from(target),
    }
}

/// `text` linked to `target`, as a program writes it.
fn osc8(target: &str, text: &str) -> String {
    format!("\x1b]8;;{target}\x1b\\{text}\x1b]8;;\x1b\\")
}

fn row(rows: &[Row], index: u16) -> &Row {
    rows.iter().find(|r| r.index == index).expect("the row")
}

#[test]
fn a_rows_links_are_runs_of_cells_with_their_targets() {
    let mut e = engine(40, 4);
    let line = format!(
        "see {} and {}{}\r\nplain",
        osc8("https://a.example/x", "here"),
        osc8("https://b.example/", "b"),
        osc8("https://a.example/x", "again")
    );
    e.feed(line.as_bytes());
    let (s, _) = snapshot(&mut e);
    let links = &row(&s.rows, 0).links;
    assert_eq!(
        *links,
        [
            link(4..8, "https://a.example/x"),
            link(13..14, "https://b.example/"),
            link(14..19, "https://a.example/x"),
        ],
        "two links side by side stay two"
    );
    assert!(
        Arc::ptr_eq(&links[0].target, &links[2].target),
        "one target, shared"
    );
    assert!(row(&s.rows, 1).links.is_empty());
}

#[test]
fn a_wide_characters_cells_are_in_its_links_run() {
    let mut e = engine(20, 2);
    e.feed(osc8("https://日本.example/", "日本語").as_bytes());
    let (s, _) = snapshot(&mut e);
    assert_eq!(row(&s.rows, 0).links, [link(0..6, "https://日本.example/")]);
}

#[test]
fn a_target_that_may_not_be_one_leaves_no_link() {
    let mut e = engine(40, 2);
    // A bidi override would show the target otherwise than it opens.
    let line = osc8("https://a.example/\u{202e}txt.exe", "spoof") + &osc8("https://ok/", "ok");
    e.feed(line.as_bytes());
    let (s, _) = snapshot(&mut e);
    assert_eq!(row(&s.rows, 0).links, [link(5..7, "https://ok/")]);
}

#[test]
fn a_row_rewritten_without_its_link_loses_it() {
    let mut e = engine(20, 2);
    e.feed(osc8("https://a/", "link").as_bytes());
    snapshot(&mut e);
    e.feed(b"\r\x1b[2Kplain");
    let (s, changed) = snapshot(&mut e);
    assert!(changed);
    assert!(row(&s.rows, 0).links.is_empty());
}

#[test]
fn links_scrolled_back_are_read_at_the_rows_shown() {
    let mut e = engine(20, 3);
    e.feed(format!("{}\r\n", osc8("https://old/", "old")).as_bytes());
    for n in 0..10 {
        e.feed(format!("line {n}\r\n").as_bytes());
    }
    snapshot(&mut e);
    e.scroll(Scroll::Lines(-100));
    let (s, _) = snapshot(&mut e);
    assert_eq!(row(&s.rows, 0).links, [link(0..3, "https://old/")]);
}

#[test]
fn copy_modes_copy_holds_the_links_joined_over_a_soft_wrap() {
    let mut e = engine(10, 4);
    let url = "https://wrapped.example/";
    e.feed(format!("> {}\r\nafter {}", osc8(url, url), osc8("https://b/", "b")).as_bytes());
    let copied = e.copy(1 << 20, None);
    let first = copied.text.find(url).expect("the URL");
    let after = copied.text.find("after b").expect("the second line") + "after ".len();
    let links: Vec<(Range<usize>, &str)> = (copied.links.iter())
        .map(|(range, target)| (range.clone(), &**target))
        .collect();
    assert_eq!(
        links,
        [
            (first..first + url.len(), url),
            (after..after + 1, "https://b/"),
        ],
        "{:?}",
        copied.text
    );
}

/// A whole snapshot of a screen of links, against the same screen plain, measured on this
/// machine: `cargo test --release -p oso-term --lib measure_link_snapshots -- --ignored
/// --nocapture`. A linked cell costs a grid reference and its target's copy; a screen of
/// links is what `ls --hyperlink` or a link-heavy page draws. Each case is read under a full
/// scrollback too, the view at the bottom and deep in it.
#[test]
#[ignore = "a measurement, not a check"]
fn measure_link_snapshots() {
    use std::io::Write;
    use std::time::Instant;

    use super::Ghostty;
    use super::tests::{XTVERSION, size};
    use crate::limits;
    use crate::snapshot::Snapshot;

    type Fill = Box<dyn Fn(u16, u16) -> String>;
    let fills: [(&str, Fill); 3] = [
        (
            "plain",
            Box::new(|columns, rows| {
                let line = "x".repeat(usize::from(columns));
                vec![line; usize::from(rows)].join("\r\n")
            }),
        ),
        (
            "one link a row",
            Box::new(|columns, rows| {
                (0..rows)
                    .map(|r| {
                        osc8(
                            &format!("https://e.example/{r}"),
                            &"x".repeat(usize::from(columns)),
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\r\n")
            }),
        ),
        (
            "a link a cell",
            Box::new(|columns, rows| {
                (0..rows)
                    .map(|r| {
                        (0..columns)
                            .map(|c| osc8(&format!("https://e.example/{r}/{c}"), "x"))
                            .collect::<String>()
                    })
                    .collect::<Vec<_>>()
                    .join("\r\n")
            }),
        ),
    ];
    let mut err = std::io::stderr();
    for (columns, rows) in [(200, 50), (400, 100)] {
        for (name, fill) in &fills {
            for (deep, scroll) in [("bottom", 0), ("deep", -9_000)] {
                let mut e = Ghostty::new(size(columns, rows), limits::SCROLLBACK_MAX, XTVERSION)
                    .expect("an engine");
                let screen = fill(columns, rows);
                for _ in 0..100 {
                    e.feed(screen.as_bytes());
                    e.feed(b"\r\n");
                }
                e.feed(screen.as_bytes());
                if scroll != 0 {
                    e.scroll(Scroll::Lines(scroll));
                }
                let mut out = Snapshot::new(size(1, 1));
                let mut spare = Vec::new();
                let mut times = Vec::new();
                for _ in 0..50 {
                    out.clear(&mut spare);
                    e.full = true;
                    let started = Instant::now();
                    e.snapshot(&mut out, &mut spare);
                    times.push(started.elapsed());
                }
                times.sort();
                let links: usize = out.rows.iter().map(|r| r.links.len()).sum();
                let _ = writeln!(
                    err,
                    "snapshot {columns}x{rows} {name} {deep}: p50 {:?} p99 {:?} ({links} links)",
                    times[25], times[49]
                );
            }
        }
    }
}
