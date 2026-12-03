//! Reindenting on save (ADR 0216), through the editor: `"all"` over whole Rust files, at the
//! margin and already right, below and far past the budget; `true` after typing at 1000 lines
//! and at every other line of a large file, flat or one `impl` block, with the whitespace
//! cleanup off and on; and `true` with the last line of a file edited. What is timed is the
//! save command on the UI thread: the reindent, the cleanup if it runs there, the final newline
//! and the queued job.
//!
//! Must not depend on: crate internals; it uses only the public API, and the timing
//! helpers of `text_perf`.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, Replacement};
use oso_core::display_map::TabWidth;
use oso_core::editor::{Editor, IndentOnSave, TrimOnSave};
use oso_core::load::decode_all;
use oso_core::rope::Rope;

use super::super::MB;
use super::{command_costs, one_impl, rust_file};

/// An editor visiting `text` as a Rust file, edited at its start so that it is modified, with
/// `[save] indent` as `on_save`.
fn visiting(text: &str, on_save: IndentOnSave) -> Editor {
    let mut buffer = Buffer::visiting(PathBuf::from("/nowhere/big.rs"));
    buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_indent_on_save(on_save);
    let id = editor.window().buffer();
    let edit = Replacement {
        range: 0..0,
        text: "\n",
    };
    editor.apply_edits(id, &[edit]).expect("a file buffer");
    editor
}

/// The save command, as the dispatcher runs it, with what it changed thrown away: what the UI
/// thread does, not a cleanup's scan on its worker.
fn save(editor: &mut Editor) {
    if let Err(refused) = editor.start_save() {
        println!("  {refused}");
    }
    let _ = editor.take_save_jobs();
    let _ = editor.take_trim_jobs();
}

pub(super) fn save_costs() {
    for size in [MB, 3 * MB, 6 * MB, 100 * MB] {
        let text = rust_file(size);
        let margin = flat(&text);
        for (label, text) in [("right", &text), ("flat", &margin)] {
            let (p50, p99) = command_costs(5, || visiting(text, IndentOnSave::All), save);
            println!(
                "save, indent \"all\" {:>3} MiB {label:<5} p50 {p50:>9.2?}  p99 {p99:>9.2?}",
                size / MB
            );
        }
    }
    // Typing at the start of many lines spread over a 100 MiB file: 1000 lines, and every
    // other line, the most separate edited ranges; in a flat file, where every item's lines
    // start at the margin, and in one `impl` block as rustfmt writes it, with no anchor past
    // its first line.
    let items = flat(&rust_file(100 * MB));
    let block = one_impl(100 * MB);
    for (label, text) in [("flat", &items), ("one impl", &block)] {
        let rope = Rope::from(text.as_str());
        let rows = rope.line_count();
        for (lines, step) in [(1000, rows / 1000), (rows / 2, 2)] {
            let starts: Vec<usize> = (0..lines).map(|at| rope.line_start(at * step)).collect();
            for trim in [TrimOnSave::Off, TrimOnSave::Edited] {
                let (p50, p99) = command_costs(3, || typed_at(text, &starts, trim), save);
                println!(
                    "save, indent true, {lines:>8} lines edited, 100 MiB {label:<8} trim {trim:<6?} p50 {p50:>9.2?}  p99 {p99:>9.2?}"
                );
            }
        }
    }
    // One line edited at the end of a file within the budget: the pass reads all before it.
    for size in [MB, 5 * MB] {
        let text = flat(&rust_file(size));
        let rope = Rope::from(text.as_str());
        let last = rope.line_start(rope.line_count() - 2);
        let (p50, p99) = command_costs(3, || typed_at(&text, &[last], TrimOnSave::Off), save);
        println!(
            "save, indent true, the last line edited, {:>3} MiB flat  p50 {p50:>9.2?}  p99 {p99:>9.2?}",
            size / MB
        );
    }
}

/// `text` with every line at the margin.
fn flat(text: &str) -> String {
    text.lines()
        .map(|line| format!("{}\n", line.trim_start()))
        .collect()
}

/// An editor visiting `text` with `x` typed at each of `starts`, as one batch, with `[save]
/// indent = true` and `trim-whitespace` as `trim`.
fn typed_at(text: &str, starts: &[usize], trim: TrimOnSave) -> Editor {
    let mut editor = visiting(text, IndentOnSave::Edited);
    editor.set_trim_whitespace(trim);
    // After the line break `visiting` put at the start.
    let edits: Vec<_> = (starts.iter())
        .map(|&at| Replacement {
            range: at + 1..at + 1,
            text: "x",
        })
        .collect();
    let id = editor.window().buffer();
    editor.apply_edits(id, &edits).expect("an edit");
    editor
}
