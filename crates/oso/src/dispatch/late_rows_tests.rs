//! A prompt that opens before the host has its rows (ADR 0191): what is typed meanwhile goes in
//! it, `RET` waits for the rows, and runs once they come, over them, or over what is typed when
//! the host found none.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; the test gives the rows as the
//! host would.

use std::sync::Arc;

use oso_core::buffer::Buffer;
use oso_core::complete::Candidate;
use oso_core::editor::{Editor, JejejeRequest};
use oso_core::minibuffer::PromptId;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::send;
use crate::commands::jejeje::{CONTEST_COMMAND, CONTESTS_LIST};

/// A dispatcher and an editor with the contest prompt open, its rows on their way.
fn waiting() -> (Dispatcher, Editor, PromptId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.cpp", "int main() {}\n"));
    editor.set_view_size(ViewSize::new(24, 80));
    let mut d = Dispatcher::new();
    editor.set_listed(CONTESTS_LIST, Arc::from([]));
    let _ = d.run_from_host(&mut editor, CONTEST_COMMAND);
    let prompt = editor.prompt().expect("the contest prompt opens").id();
    editor.await_rows(prompt);
    (d, editor, prompt)
}

fn typed(editor: &Editor) -> String {
    let prompt = editor.prompt().expect("a prompt is open").buffer();
    editor.buffer(prompt).unwrap().text().to_string()
}

fn contests() -> Arc<[Candidate]> {
    [
        "ABC 431  [abc431]",
        "ABC 430  [abc430]",
        "ARC 210  [arc210]",
    ]
    .into_iter()
    .map(|row| Candidate::new(row, "", ""))
    .collect()
}

fn prepared(editor: &mut Editor) -> Vec<String> {
    (editor.take_jejeje_requests().into_iter())
        .filter_map(|request| match request {
            JejejeRequest::Prepare { query, .. } => Some(query),
            _ => None,
        })
        .collect()
}

#[test]
fn what_is_typed_before_the_rows_goes_in_the_prompt_and_ret_waits_for_them() {
    let (mut d, mut editor, prompt) = waiting();
    assert!(editor.rows_awaited() && editor.files_pending());
    send(&mut d, &mut editor, "4 3 0 RET");
    assert_eq!(typed(&editor), "430", "digits are text, not a prefix");
    assert!(editor.prompt().is_some(), "RET waits for the rows");
    assert!(prepared(&mut editor).is_empty());
    editor.give_rows(prompt, contests(), false);
    assert!(!editor.rows_awaited() && !editor.files_pending());
    let _ = d.run_held_completion(&mut editor);
    assert!(editor.prompt().is_none());
    assert_eq!(prepared(&mut editor), ["ABC 430  [abc430]"]);
}

#[test]
fn with_no_rows_what_is_typed_is_the_answer() {
    let (mut d, mut editor, prompt) = waiting();
    send(&mut d, &mut editor, "a b c 4 3 0 RET");
    editor.give_rows(prompt, Arc::from([]), true);
    let _ = d.run_held_completion(&mut editor);
    assert!(editor.prompt().is_none());
    assert_eq!(prepared(&mut editor), ["abc430"]);
}

#[test]
fn rows_given_before_ret_are_matched_against_what_is_typed() {
    let (mut d, mut editor, prompt) = waiting();
    send(&mut d, &mut editor, "a r c");
    editor.give_rows(prompt, contests(), false);
    let shown = editor.prompt().and_then(|p| p.candidates()).unwrap();
    assert_eq!(shown.len(), 1, "only the row that matches");
    send(&mut d, &mut editor, "RET");
    assert_eq!(prepared(&mut editor), ["ARC 210  [arc210]"]);
}

#[test]
fn c_g_closes_it_and_rows_given_late_open_nothing() {
    let (mut d, mut editor, prompt) = waiting();
    send(&mut d, &mut editor, "4 RET C-g");
    assert!(
        editor.prompt().is_some(),
        "C-g drops the RET held, as for a match"
    );
    send(&mut d, &mut editor, "C-g");
    assert!(editor.prompt().is_none() && !editor.rows_awaited());
    editor.give_rows(prompt, contests(), false);
    let _ = d.run_held_completion(&mut editor);
    assert!(editor.prompt().is_none());
    assert!(prepared(&mut editor).is_empty());
}

#[test]
fn rows_past_the_worker_s_threshold_are_matched_there_before_ret_runs() {
    let (mut d, mut editor, prompt) = waiting();
    send(&mut d, &mut editor, "c 4 3 0 0 RET");
    let many: Arc<[Candidate]> = (1..=6800)
        .rev()
        .map(|n| Candidate::new(format!("Contest {n}  [c{n}]"), "", ""))
        .collect();
    editor.give_rows(prompt, many, false);
    assert!(editor.completion_pending(), "the match is the worker's");
    let _ = d.run_held_completion(&mut editor);
    assert!(editor.prompt().is_some(), "RET still waits");
    while let Some(job) = editor.take_completion_job() {
        if let Some(report) = job.run() {
            editor.completion_reported(report);
        }
        let _ = d.run_held_completion(&mut editor);
    }
    assert!(editor.prompt().is_none());
    assert_eq!(prepared(&mut editor), ["Contest 4300  [c4300]"]);
}

#[test]
fn newer_rows_keep_what_is_typed_and_moved_to_and_take_away_what_the_prompt_said() {
    let (mut d, mut editor, prompt) = waiting();
    let selected = |editor: &Editor| {
        let rows = editor.prompt().and_then(|p| p.candidates()).unwrap();
        rows.selected_candidate()
            .map(|row| row.text().to_owned())
            .unwrap()
    };
    let newer: Arc<[Candidate]> = std::iter::once(Candidate::new("ABC 432  [abc432]", "", ""))
        .chain(
            contests()
                .iter()
                .map(|row| Candidate::new(row.text(), "", "")),
        )
        .collect();
    editor.give_rows(prompt, contests(), false);
    send(&mut d, &mut editor, "a b c C-n");
    let moved_to = selected(&editor);
    editor.prompt_says("Reading");
    editor.give_rows(prompt, newer, false);
    assert_eq!(typed(&editor), "abc");
    assert_eq!(selected(&editor), moved_to);
    assert_eq!(editor.prompt().unwrap().message(), None);
}
