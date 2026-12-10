//! Tests of what the editor keeps of shell commands (ADR 0261).
//!
//! Must not depend on: the host's threads, files or processes.

use super::{MAX_ASYNC_OUTPUT, PlacesLost, ShellCommandRequest};
use crate::buffer::{Buffer, EditError, Mode, ReadOnly, Replacement};
use crate::editor::Editor;
use crate::editor::KillRefused;
use crate::selection::{Selection, SelectionSet};

fn editor(text: &str, cursors: &[usize]) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", text));
    let selections = cursors.iter().map(|&at| Selection::at(at)).collect();
    editor.current_mut().0.selections = SelectionSet::from_parts(selections, 0).unwrap();
    editor
}

#[test]
fn requests_are_taken_once_in_order() {
    let mut editor = editor("", &[0]);
    let buffer = editor.current().0.buffer();
    editor.request_shell_command(ShellCommandRequest::Async {
        buffer,
        command: "ls".into(),
    });
    editor.request_shell_command(ShellCommandRequest::Stop);
    let taken = editor.take_shell_command_requests();
    assert_eq!(taken.len(), 2);
    assert_eq!(taken[1], ShellCommandRequest::Stop);
    assert!(editor.take_shell_command_requests().is_empty());
}

#[test]
fn output_goes_in_at_each_cursor_where_the_edits_since_moved_it() {
    let mut editor = editor("ab\ncd\n", &[1, 4]);
    let places = editor.hold_shell_places().unwrap();
    let id = places.buffer();
    // The person types at the start while the command runs.
    let typed = [Replacement {
        range: 0..0,
        text: "XY",
    }];
    editor.apply_edits(id, &typed).unwrap();
    editor.insert_shell_output(&places, "out").unwrap();
    assert_eq!(
        editor.buffer(id).unwrap().text().to_string(),
        "XYaoutb\ncoutd\n"
    );
    // Each cursor before its copy, and the primary's mark after it, as Emacs leaves them.
    let selections = &editor.window().selections;
    let cursors: Vec<usize> = selections.iter().map(|s| s.cursor).collect();
    assert_eq!(cursors, [3, 9]);
    assert_eq!(selections.primary().mark, Some(6));
    // One undo step takes the whole output back.
    editor.undo().unwrap();
    assert_eq!(editor.buffer(id).unwrap().text().to_string(), "XYab\ncd\n");
}

#[test]
fn a_read_only_buffer_is_refused_before_anything_runs() {
    let mut editor = editor("", &[0]);
    let id = editor.add_shell_output_buffer("*Shell Command Output*");
    editor.show(id);
    assert_eq!(
        editor.hold_shell_places(),
        Err(EditError::ReadOnly(ReadOnly::Internal))
    );
}

#[test]
fn a_buffer_gone_while_the_command_ran_takes_nothing() {
    let mut editor = editor("ab", &[1]);
    let places = editor.hold_shell_places().unwrap();
    let other = editor.add_shell_output_buffer("*Shell Command Output*");
    editor.show(other);
    editor.kill_buffer(places.buffer());
    assert_eq!(
        editor.insert_shell_output(&places, "x"),
        Err(PlacesLost::Gone)
    );
}

#[test]
fn an_output_buffer_is_withheld_from_agents_and_keeps_its_last_bytes_in_whole_lines() {
    let mut editor = editor("", &[0]);
    let id = editor.add_shell_output_buffer("*Async Shell Command*");
    let buffer = editor.buffer(id).unwrap();
    assert!(buffer.withheld_from_agents());
    assert_eq!(buffer.mode(), Mode::ShellOutput);
    let line = format!("{}\n", "x".repeat(1023));
    let mut text = String::new();
    while text.len() <= MAX_ASYNC_OUTPUT {
        text.push_str(&line);
    }
    editor.append_shell_output(id, &text);
    editor.append_shell_output(id, "last\n");
    let kept = editor.buffer(id).unwrap().text().to_string();
    assert!(kept.len() <= MAX_ASYNC_OUTPUT, "{}", kept.len());
    assert!(kept.starts_with('x') && kept.ends_with("last\n"));
}

#[test]
fn a_running_command_s_buffer_asks_before_it_goes_and_is_named() {
    let mut editor = editor("", &[0]);
    let id = editor.add_shell_output_buffer("*Async Shell Command*");
    editor.set_shell_running(id, true);
    assert_eq!(editor.shell_runs().collect::<Vec<_>>(), vec![id]);
    assert_eq!(editor.kill_by_person(id, false), Err(KillRefused::Running));
    assert_eq!(editor.kill_by_person(id, true), Ok(()));
    assert_eq!(editor.shell_runs().count(), 0);
}

#[test]
fn a_finished_command_s_buffer_goes_without_a_question() {
    let mut editor = editor("", &[0]);
    let id = editor.add_shell_output_buffer("*Async Shell Command*");
    editor.set_shell_running(id, true);
    editor.set_shell_running(id, false);
    assert_eq!(editor.shell_runs().count(), 0);
    assert_eq!(editor.kill_by_person(id, false), Ok(()));
}

#[test]
fn only_an_output_buffer_takes_shell_output_or_runs() {
    let mut editor = editor("ab", &[0]);
    let id = editor.current().0.buffer();
    editor.append_shell_output(id, "x");
    editor.set_shell_running(id, true);
    assert_eq!(editor.buffer(id).unwrap().text().to_string(), "ab");
    assert_eq!(editor.shell_runs().count(), 0);
}
