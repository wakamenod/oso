//! The `end` that `RET` adds in Ruby after a line that opens a block (ADR 0217), through the
//! editor: at lines that open a block with an `end` of their own, in a 2 MiB file as ruby-mode
//! writes it, at one cursor and at 1000; and crafted files where reading on for the `end`
//! goes as far as it may.
//!
//! Must not depend on: crate internals; it uses only the public API, and the timing helpers
//! of `text_perf`.

use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::indent::{Settings, Style};
use oso_core::selection::{Selection, SelectionSet};

use super::super::{MB, percentiles};
use super::code::RUBY;

/// An editor showing `text` as Ruby at two spaces, with a cursor at each of `at`.
fn ruby_editor(text: &str, at: &[usize]) -> Editor {
    let mut buffer = Buffer::from_text("big.rb", text);
    buffer.set_mode(Mode::Ruby);
    buffer.set_indent_settings(Settings::new(2, Style::Spaces, 8).unwrap_or_default());
    let mut editor = Editor::with_buffer(buffer);
    let parts = at.iter().map(|&at| Selection::at(at)).collect();
    editor.current_mut().0.selections = SelectionSet::from_parts(parts, 0).expect("a cursor");
    editor
}

/// The ends of the lines of `text` that `opens` holds of, `count` of them spread over it.
fn ends_of(text: &str, count: usize, opens: impl Fn(&str) -> bool) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches('\n');
        if opens(body) {
            ends.push(start + body.len());
        }
        start += line.len();
    }
    let step = (ends.len() / count).max(1);
    ends.into_iter().step_by(step).take(count).collect()
}

/// p50, p99 and the most of `RET` at `at` in `text`, over `runs` fresh editors, and how many
/// `end`s the last added.
fn ret(text: &str, at: &[usize], runs: usize) -> (Duration, Duration, Duration, usize) {
    let ends = |editor: &Editor| editor.current().1.text().to_string().matches("end").count();
    let mut added = 0;
    let mut samples: Vec<Duration> = (0..runs)
        .map(|_| {
            let mut editor = ruby_editor(text, at);
            let before = ends(&editor);
            editor.begin_undo_group();
            let started = Instant::now();
            editor.newline("\n", 1, true, 16 << 20).expect("editable");
            let elapsed = started.elapsed();
            editor.end_undo_group();
            added = ends(&editor) - before;
            elapsed
        })
        .collect();
    let most = samples.iter().copied().max().unwrap_or_default();
    let (p50, p99) = percentiles(&mut samples);
    (p50, p99, most, added)
}

/// `RET` at `at` in `text`, and in the same text with each opener `word` made a name no block
/// opens with, which the check passes over: before and after it.
fn crafted(label: &str, text: &str, at: &[usize], word: &str) {
    let plain = text.replace(word, &word.to_uppercase());
    let (before, _, _, _) = ret(&plain, at, 20);
    let (p50, p99, most, added) = ret(text, at, 20);
    println!(
        "{label:<34} p50 {p50:>9.2?}  p99 {p99:>9.2?}  max {most:>9.2?}  (no check {before:>9.2?})  ends {added}"
    );
}

pub(super) fn endwise_costs() {
    println!("== Ruby's `end` after a line that opens a block (ADR 0217)");
    let text = RUBY.repeat(2 * MB / RUBY.len());
    let opens = |line: &str| {
        let code = line.trim_start();
        code.starts_with("def ")
            || code.starts_with("class ")
            || code.starts_with("case ")
            || code.ends_with(" do |i|")
    };
    for cursors in [1, 1000] {
        let ends = ends_of(&text, 1000, opens);
        let runs: Vec<Vec<usize>> = if cursors == 1 {
            ends.iter().map(|&at| vec![at]).collect()
        } else {
            vec![ends.clone(); 20]
        };
        let mut samples: Vec<Duration> = Vec::new();
        for at in &runs {
            samples.push(ret(&text, at, 1).0);
        }
        let most = samples.iter().copied().max().unwrap_or_default();
        let (p50, p99) = percentiles(&mut samples);
        println!(
            "Ruby RET after an opener, {cursors:>4} cursors  p50 {p50:>9.2?}  p99 {p99:>9.2?}  max {most:>9.2?}"
        );
    }
    // After a line of no opener, the check reads nothing.
    let plain = ends_of(&text, 1000, |line| line.trim_start().starts_with("@items"));
    let (p50, p99, most, _) = ret(&text, &plain[..1], 50);
    println!(
        "Ruby RET after a line of no opener     p50 {p50:>9.2?}  p99 {p99:>9.2?}  max {most:>9.2?}"
    );
    // One cursor between two 60 KB lines, its anchor before the first: the rules read back,
    // the check reads the same again and on past the second.
    let long = "a ".repeat(30_000);
    let between = format!("class A\n{long}\n  if x\n{long}\n");
    let at = between.find("  if x").map_or(0, |at| at + "  if x".len());
    crafted("crafted if x between 60 KB lines", &between, &[at], "if x");
    // 200 cursors on the first lines of 2 MiB of blocks never closed: each reads on as far as
    // it may, till the command's 256 KiB.
    let blocks = "x.each do |y|\n".repeat(2 * MB / 14);
    let first: Vec<usize> = (1..=200).map(|line| line * 14 - 1).collect();
    crafted("crafted 200 do |y| reading on", &blocks, &first, "do |y|");
    // A class whose body goes on with no `end` for 2 MiB.
    let class = format!("class A\n{}", "  x = y\n".repeat(2 * MB / 8));
    crafted("crafted class of 2 MiB", &class, &[7], "class A");
}
