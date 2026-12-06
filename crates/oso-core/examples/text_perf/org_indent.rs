//! Timings of Org's virtual indentation (ADR 0237): turning `org-indent-mode` on in a window
//! on a large Org buffer, a command that changes a heading's stars over a million lines, and
//! building the rows a frame shows with every line after its prefix. Each is what the UI thread
//! does; what a window leaves stale goes to its job. And of its glyphs (ADR 0240): turning
//! `org-modern-mode` on, and reading a frame's rows as they are drawn, with glyphs and without,
//! tables' among them, and a crafted table row as long as a row's bars are read for, wrapped.
//!
//! Must not depend on: other workspace crates or crate internals; it uses only the public API.

use std::hint::black_box;

use std::ops::ControlFlow;

use oso_core::buffer::{Buffer, Mode, Replacement};
use oso_core::display_map::{DisplayPoint, row_clusters};
use oso_core::editor::Editor;
use oso_core::selection::SelectionSet;
use oso_core::window::{Screen, Scroll, ViewSize};

use super::{MB, percentiles, time};

/// A million headings, each with a short body line.
fn headings(count: usize) -> String {
    let mut text = String::with_capacity(count * 32);
    for index in 0..count {
        let stars = "*".repeat(1 + index % 4);
        text.push_str(&format!("{stars} heading {index}\n  - item of {index}\n"));
    }
    text
}

/// One heading over `count` lines of body, items among them.
fn one_section(count: usize) -> String {
    let mut text = String::with_capacity(count * 40);
    text.push_str("* the one heading\n");
    for index in 0..count {
        match index % 3 {
            0 => text.push_str("- an item whose text goes on for a while\n"),
            _ => text.push_str("body text of the section, a line of it\n"),
        }
    }
    text
}

/// About `bytes` of an Org document: sections of prose and lists, three levels deep.
fn document(bytes: usize) -> String {
    let prose = "The quick brown fox jumps over the lazy dog, and then it rests. ".repeat(4);
    let mut text = String::with_capacity(bytes + 1024);
    let mut index = 0;
    while text.len() < bytes {
        let stars = "*".repeat(1 + index % 3);
        text.push_str(&format!(
            "{stars} section {index}\n{prose}\n- {prose}\n  more\n\n"
        ));
        index += 1;
    }
    text
}

/// A table of `count` rows, a separator every tenth.
fn table(count: usize) -> String {
    let mut text = String::with_capacity(count * 48);
    for index in 0..count {
        match index % 10 {
            0 => text.push_str("|-------+----------------+--------------------|\n"),
            _ => text.push_str(&format!(
                "| {index:>5} | a cell of text | -+- another one    |\n"
            )),
        }
    }
    text
}

/// One table row of about 16 KiB, the most a row's bars are read for, among others.
fn long_row() -> String {
    let row = format!("| {} |", "a - b | ".repeat(2040));
    format!("| x |\n{row}\n| y |\n")
}

/// An editor 60 rows by 100 columns on Org text `text`, wrapped, its cursor at `cursor`.
fn org_window(text: &str, cursor: usize) -> Editor {
    let mut buffer = Buffer::from_text("perf.org", text);
    buffer.set_mode(Mode::Org);
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(60, 100));
    editor.restore_positions(
        SelectionSet::new(cursor),
        Scroll {
            start: cursor,
            left: 0,
        },
    );
    let id = editor.window().buffer();
    editor.set_wraps(id, true);
    settle(&mut editor);
    editor
}

/// Runs the wrap jobs a window left, as the worker would.
fn settle(editor: &mut Editor) {
    for job in editor.take_wrap_jobs() {
        if let Some(report) = job.run() {
            editor.take_wrap_report(report);
        }
    }
}

/// Times turning `org-indent-mode` on in a window on `text`, at its middle, and building the
/// rows of a frame before and after its jobs ran.
fn turning_on(label: &str, text: &str) {
    let mut editor = org_window(text, text.len() / 2);
    let id = editor.window().buffer();
    let (_, on) = time(|| editor.set_org_indented(id, true));
    let jobs = editor.take_wrap_jobs();
    let count = jobs.len();
    let (_, ran) = time(|| {
        for job in jobs {
            if let Some(report) = job.run() {
                editor.take_wrap_report(report);
            }
        }
    });
    editor.follow_cursor();
    let mut screen = Screen::default();
    let mut samples: Vec<_> = (0..200)
        .map(|_| time(|| editor.screen(black_box(&mut screen))).1)
        .collect();
    let (p50, p99) = percentiles(&mut samples);
    println!(
        "org-indent {label:<26} on {on:>9.2?}  {count} job {ran:>9.2?}  screen p50 {p50:>9.2?} p99 {p99:>9.2?}"
    );
}

/// Times commands that add a star to the one heading of `text`, then take it away, each the
/// edit, the index's update and the window's rewrap within its budget, with `org-indent-mode`
/// on or, to compare, off.
fn stars(label: &str, text: &str, indented: bool) {
    let mut editor = org_window(text, 1);
    let id = editor.window().buffer();
    let _ = editor.set_org_indented(id, indented);
    settle(&mut editor);
    let mut samples = Vec::with_capacity(20);
    for key in 0..20 {
        let replacement = if key % 2 == 0 {
            Replacement {
                range: 0..0,
                text: "*",
            }
        } else {
            Replacement {
                range: 0..1,
                text: "",
            }
        };
        let (_, took) = time(|| {
            editor.begin_undo_group();
            let _ = editor.apply_edits(id, &[replacement]);
            editor.end_undo_group();
            editor.follow_cursor();
        });
        samples.push(took);
    }
    let jobs = editor.take_wrap_jobs().len();
    let (p50, p99) = percentiles(&mut samples);
    let how = if indented { "on" } else { "off" };
    println!("org-indent {label:<26} stars {how:>3} p50 {p50:>9.2?} p99 {p99:>9.2?}  {jobs} job");
}

/// Reads the clusters of each row `editor`'s window shows, as a frame's renderer reads them.
fn read_rows(editor: &Editor, screen: &Screen) -> usize {
    let display = editor.current().1.display();
    let mut clusters = 0;
    for row in screen.rows() {
        let from = DisplayPoint::new(row.line, row.column);
        row_clusters(&display, from, None, false, |cluster, _| {
            if cluster.column >= row.end_column {
                return ControlFlow::Break(());
            }
            clusters += 1;
            ControlFlow::Continue(())
        });
    }
    clusters
}

/// Times turning `org-modern-mode` on in a window on `text`, at its middle, and reading the
/// rows of a frame as they are drawn, with the glyphs and without.
fn modern(label: &str, text: &str) {
    let mut editor = org_window(text, text.len() / 2);
    let id = editor.window().buffer();
    let mut screen = Screen::default();
    editor.screen(&mut screen);
    let reads = |editor: &Editor| {
        let mut samples: Vec<_> = (0..200)
            .map(|_| time(|| black_box(read_rows(editor, &screen))).1)
            .collect();
        percentiles(&mut samples)
    };
    let (off50, off99) = reads(&editor);
    let (_, on) = time(|| editor.set_org_modern(id, true));
    let (p50, p99) = reads(&editor);
    println!(
        "org-modern {label:<26} on {on:>9.2?}  rows p50 {p50:>9.2?} p99 {p99:>9.2?}  (off p50 {off50:>9.2?} p99 {off99:>9.2?})"
    );
}

/// Every timing of Org's virtual indentation and glyphs (`text_perf -- org-indent`).
pub(super) fn org_indent_costs() {
    println!("== Org virtual indentation");
    let many = headings(1_000_000);
    turning_on("a million headings", &many);
    modern("a million headings", &many);
    drop(many);
    let big = document(100 * MB);
    turning_on("100 MB document", &big);
    modern("100 MB document", &big);
    drop(big);
    let one = one_section(1_000_000);
    turning_on("one heading, 1M lines", &one);
    modern("one heading, 1M lines", &one);
    drop(one);
    modern("a table of 1M rows", &table(1_000_000));
    modern("a 16 KiB table row", &long_row());
    let one = one_section(1_000_000);
    stars("one heading, 1M lines", &one, false);
    stars("one heading, 1M lines", &one, true);
}
