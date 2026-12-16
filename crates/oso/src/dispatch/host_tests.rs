//! The tests of the prompts the host opens and labels itself: each answer runs the command
//! named, as a command's own prompt does, and none opens over another (ADR 0191, E4).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::sync::Arc;

use oso_core::buffer::Buffer;
use oso_core::complete::Candidate;
use oso_core::editor::{CompletionStyle, Editor, EnghiRequest};
use oso_core::minibuffer::Kind;
use oso_core::window::ViewSize;

use crate::dispatch::Dispatcher;
use crate::dispatch::motion_tests::send;

fn on() -> (Dispatcher, Editor) {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", "text\n"));
    editor.set_view_size(ViewSize::new(10, 60));
    (Dispatcher::new(), editor)
}

#[test]
fn a_hosts_prompt_runs_its_command_with_the_answer() {
    let (mut d, mut editor) = on();
    let opened = d.read_for_host(&mut editor, "enghi-list-answer", |editor| {
        editor.open_prompt("Waiting for: ", Kind::Text { history: None })
    });
    assert!(opened.is_some());
    assert_eq!(editor.prompt().unwrap().label(), "Waiting for: ");
    // Not over another prompt.
    let again = d.read_for_host(&mut editor, "enghi-list-answer", |editor| {
        editor.open_prompt("Title: ", Kind::Text { history: None })
    });
    assert!(again.is_none());
    assert_eq!(editor.prompts().len(), 1);
    send(&mut d, &mut editor, "A n n RET");
    assert!(editor.prompt().is_none());
    assert_eq!(
        editor.take_enghi_requests(),
        [EnghiRequest::ListAnswer("Ann".into())]
    );
}

#[test]
fn a_hosts_list_gives_its_first_candidate_in_the_order_given() {
    let (mut d, mut editor) = on();
    let items: Arc<[Candidate]> = ["project 9", "(none)", "project 1"]
        .into_iter()
        .map(|item| Candidate::new(item, "", ""))
        .collect();
    let style = CompletionStyle {
        given_order: true,
        takes_input: true,
        ..CompletionStyle::default()
    };
    let opened = d.read_for_host(&mut editor, "enghi-list-answer", |editor| {
        editor.open_completion_as("Project: ", "enghi-project", items, style)
    });
    assert!(opened.is_some());
    send(&mut d, &mut editor, "RET");
    assert_eq!(
        editor.take_enghi_requests(),
        [EnghiRequest::ListAnswer("project 9".into())]
    );
}

#[test]
fn a_hosts_prompt_closed_with_c_g_runs_nothing() {
    let (mut d, mut editor) = on();
    let opened = d.read_for_host(&mut editor, "enghi-list-answer", |editor| {
        editor.open_prompt("Title: ", Kind::Text { history: None })
    });
    assert!(opened.is_some());
    send(&mut d, &mut editor, "a C-g");
    assert!(editor.prompt().is_none());
    assert!(editor.take_enghi_requests().is_empty());
    // A command that does not exist opens nothing.
    let none = d.read_for_host(&mut editor, "no-such-command", |editor| {
        editor.open_prompt("Title: ", Kind::Text { history: None })
    });
    assert!(none.is_none());
    assert!(editor.prompt().is_none());
}

#[test]
fn a_hosts_prompt_opens_nothing_while_keys_are_in_progress() {
    let (mut d, mut editor) = on();
    for keys in ["C-x", "C-u", "M-4"] {
        send(&mut d, &mut editor, keys);
        let opened = d.read_for_host(&mut editor, "enghi-list-answer", |editor| {
            editor.open_prompt("Title: ", Kind::Text { history: None })
        });
        assert!(opened.is_none(), "{keys}");
        let _ = d.run_from_host(&mut editor, "find-file");
        assert!(editor.prompt().is_none(), "{keys}");
        send(&mut d, &mut editor, "C-g");
        assert!(!d.keys_in_progress(), "{keys}");
    }
    let opened = d.read_for_host(&mut editor, "enghi-list-answer", |editor| {
        editor.open_prompt("Title: ", Kind::Text { history: None })
    });
    assert!(opened.is_some());
}
