//! Measures of the task list's project prompt on crafted lists (ADR 0191, E4), ignored by
//! default: what opening it costs on the UI thread with 1000 active projects of 500-character
//! titles, and what a key typed in it costs. Run in a release build on an idle machine:
//! `cargo test -p oso --release --bin oso asking_costs -- --ignored --nocapture --test-threads 1`.
//!
//! Must not depend on: processes or the thread; the lists are written by hand.

#![expect(clippy::disallowed_macros, reason = "the measures print their timings")]

use std::sync::Arc;
use std::time::Instant;

use oso_core::buffer::{Buffer, Replacement};
use oso_core::complete::Candidate;
use oso_core::editor::{CompletionStyle, Editor, TaskListAct};

use super::super::list::Chosen;
use super::super::list::tests::{project, task};
use super::Asking;
use super::{Ask, Next};

fn ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

fn spread(times: &mut [f64]) -> (f64, f64, f64) {
    times.sort_by(f64::total_cmp);
    let at = |share: f64| times[((times.len() - 1) as f64 * share) as usize];
    (at(0.5), at(0.99), at(1.0))
}

/// Opens `l`'s project prompt over projects titled `title`, as the host does: the time it took.
fn open(editor: &mut Editor, title: &str) -> f64 {
    let projects: Vec<_> = (1..=1000)
        .map(|n| oso_core_project(n, &format!("{title}{n}")))
        .collect();
    let task = task(5000);
    let started = Instant::now();
    let (_, next) = Asking::start(TaskListAct::Later, Chosen::Task(&task), &projects, "");
    let Next::Ask(Ask::Pick {
        label,
        items,
        takes_input,
        history,
        ..
    }) = next
    else {
        panic!("the project's prompt");
    };
    let items: Arc<[Candidate]> = (items.into_iter())
        .map(|item| Candidate::new(item, "", ""))
        .collect();
    let style = CompletionStyle {
        given_order: true,
        takes_input,
        ..CompletionStyle::default()
    };
    editor
        .open_completion_as(label, history, items, style)
        .unwrap();
    ms(started)
}

fn oso_core_project(n: u64, title: &str) -> super::super::api::Project {
    super::super::api::Project {
        title: title.to_owned(),
        ..project(n)
    }
}

/// Types `text` at the end of the prompt's answer: how long matching it took.
fn key(editor: &mut Editor, text: &str) -> f64 {
    let id = editor.prompt().unwrap().buffer();
    let end = editor.buffer(id).unwrap().text().len();
    let edit = Replacement {
        range: end..end,
        text,
    };
    editor.apply_edits(id, &[edit]).unwrap();
    let started = Instant::now();
    editor.match_completion();
    ms(started)
}

#[test]
#[ignore = "a measure; run in a release build"]
fn the_project_prompt_on_a_thousand_long_titles() {
    for (name, title) in [
        ("kanji", "長".repeat(500)),
        ("cyrillic", "Ж".repeat(500)),
        ("dotted I", "İ".repeat(500)),
        ("ascii", "A".repeat(500)),
    ] {
        let mut opens = Vec::new();
        let mut keys = Vec::new();
        for _ in 0..20 {
            let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
            opens.push(open(&mut editor, &title));
            for typed in ["a", " .", " ~xy", " ж", " !q"] {
                keys.push(key(&mut editor, typed));
            }
        }
        let (o50, o99, omax) = spread(&mut opens);
        let (k50, k99, kmax) = spread(&mut keys);
        println!(
            "{name}: open p50 {o50:.2} p99 {o99:.2} max {omax:.2} ms; key p50 {k50:.2} p99 {k99:.2} max {kmax:.2} ms"
        );
    }
}
