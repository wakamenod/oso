//! Reindenting on save (ADR 0216), through the editor: `"all"` over whole Rust files, at the
//! margin and already right, below and far past the budget, and `true` after typing at 1000
//! cursors in a large file. What is timed is the save command on the UI thread, the reindent,
//! the final newline and the queued job, with no whitespace cleanup.
//!
//! Must not depend on: crate internals; it uses only the public API, and the timing
//! helpers of `text_perf`.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, Replacement};
use oso_core::display_map::TabWidth;
use oso_core::editor::{Editor, IndentOnSave};
use oso_core::load::decode_all;
use oso_core::rope::Rope;

use super::super::MB;
use super::{command_costs, line_ends, rust_file};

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

/// The save command, as the dispatcher runs it, with what it changed thrown away.
fn save(editor: &mut Editor) {
    if let Err(refused) = editor.start_save() {
        println!("  {refused}");
    }
    let _ = editor.take_save_jobs();
}

pub(super) fn save_costs() {
    for size in [MB, 3 * MB, 6 * MB, 100 * MB] {
        let text = rust_file(size);
        let flat: String = text
            .lines()
            .map(|line| format!("{}\n", line.trim_start()))
            .collect();
        for (label, text) in [("right", &text), ("flat", &flat)] {
            let (p50, p99) = command_costs(5, || visiting(text, IndentOnSave::All), save);
            println!(
                "save, indent \"all\" {:>3} MiB {label:<5} p50 {p50:>9.2?}  p99 {p99:>9.2?}",
                size / MB
            );
        }
    }
    // Typing a character at the start of 1000 lines spread over a flat 100 MiB file, then a
    // save that reindents those lines.
    let flat: String = rust_file(100 * MB)
        .lines()
        .map(|line| format!("{}\n", line.trim_start()))
        .collect();
    let rope = Rope::from(flat.as_str());
    let starts: Vec<usize> = line_ends(&rope, 1000)
        .into_iter()
        .map(|end| rope.line_start(rope.offset_to_point(end).row))
        .collect();
    let (p50, p99) = command_costs(
        5,
        || {
            let mut editor = visiting(&flat, IndentOnSave::Edited);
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
        },
        save,
    );
    println!("save, indent true, 1000 lines edited in 100 MiB  p50 {p50:>9.2?}  p99 {p99:>9.2?}");
}
