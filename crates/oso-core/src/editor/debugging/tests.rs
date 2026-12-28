//! The debugger's requests, its output's buffer and the breakpoints as built.
//!
//! Must not depend on: the host.

use super::*;
use crate::editor::KillRefused;

#[test]
fn requests_are_taken_once_in_order() {
    let mut editor = Editor::default();
    let buffer = editor.window().buffer();
    let asked = [
        DebugRequest::Go {
            buffer,
            by: DebugStep::Over,
        },
        DebugRequest::Quit { buffer },
    ];
    for request in asked.clone() {
        editor.request_debug(request);
    }
    assert_eq!(editor.take_debug_requests(), asked);
    assert!(editor.take_debug_requests().is_empty());
}

#[test]
fn an_output_is_withheld_from_agents_from_the_start() {
    let mut editor = Editor::default();
    let id = editor.add_debug_output(Path::new("/w/shop"));
    let other = editor.add_debug_output(Path::new("/v/shop"));
    let name = |id| editor.buffer(id).unwrap().name().to_owned();
    assert_eq!(name(id), "*debug output: shop*");
    assert_ne!(name(other), name(id));
    assert!(editor.buffer(id).unwrap().withheld_from_agents());
    editor.append_debug_output(id, "one\n");
    editor.append_debug_output(id, "two\n");
    assert_eq!(editor.buffer(id).unwrap().text().to_string(), "one\ntwo\n");
    let scratch = editor.window().buffer();
    let before = editor.buffer(scratch).unwrap().text().to_string();
    editor.append_debug_output(scratch, "no");
    assert_eq!(editor.buffer(scratch).unwrap().text().to_string(), before);
}

#[test]
fn the_output_of_a_program_that_is_debugged_asks_before_it_goes() {
    let mut editor = Editor::default();
    let id = editor.add_debug_output(Path::new("/w/shop"));
    editor.set_debugging(id, true);
    assert_eq!(editor.debug_sessions().collect::<Vec<_>>(), [id]);
    assert_eq!(editor.kill_by_person(id, false), Err(KillRefused::Running));
    editor.set_debugging(id, false);
    assert_eq!(editor.debug_sessions().count(), 0);
    editor.set_debugging(id, true);
    assert_eq!(editor.kill_by_person(id, true), Ok(()));
    assert_eq!(editor.debug_sessions().count(), 0);
}
