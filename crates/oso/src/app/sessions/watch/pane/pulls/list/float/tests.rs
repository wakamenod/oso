//! The list of pull requests in its float: its keys, its bar from pull request to pull request,
//! what it stays on as the text changes, and its end.
//!
//! Must not depend on: the app, the record or `gh`; the text is laid out here.

use std::path::PathBuf;

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, PullAct, SessionRequest, SpaceRequest};
use oso_core::frame::FrameSize;
use oso_core::minibuffer::Kind;
use oso_core::selection::{MarkActive, Selection, SelectionSet};
use oso_core::syntax::Highlight;

use super::{PullsList, closes};
use crate::dispatch::Dispatcher;
use crate::sessions::spaces::pulls::view::{Laid, Target};

/// A text of `lines`, each with its pull request's number or 0 for none.
fn laid(lines: &[(&str, u64)]) -> Laid {
    let mut laid = Laid::default();
    for (at, (text, number)) in lines.iter().enumerate() {
        if *number > 0 {
            let start = laid.text.len();
            laid.faces
                .push((start..start + 2, Highlight::SessionRepository));
            let target = Target {
                repo: "github.com/o/r".to_owned(),
                number: *number,
                root: PathBuf::from("/src/r"),
            };
            laid.targets.push((at, target));
        }
        laid.text.push_str(text);
        laid.text.push('\n');
    }
    laid
}

/// Two open ones and a done one, under headings.
fn three() -> Laid {
    laid(&[
        ("s   2 open, 1 done", 0),
        ("", 0),
        ("Open", 0),
        ("  #7  One", 7),
        ("  #6  Two", 6),
        ("", 0),
        ("Landed or closed", 0),
        ("  #3  Three", 3),
    ])
}

/// `text` in the list's float, over a file.
fn open(text: Laid) -> (Editor, Dispatcher, PullsList) {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "abc"));
    editor.set_frame_size(FrameSize {
        rows: 42,
        columns: 200,
    });
    let mut list = PullsList::new(&mut editor, "s", None);
    list.write(&mut editor, text);
    list.open(&mut editor).unwrap();
    (editor, Dispatcher::new(), list)
}

/// The number the list is on, after `keys`, each settled as its event is.
fn press(
    (editor, dispatcher, list): (&mut Editor, &mut Dispatcher, &mut PullsList),
    keys: &str,
) -> Option<u64> {
    for key in keys.split(' ') {
        dispatcher.handle_key(editor, key.parse().unwrap());
        list.settle(editor);
    }
    list.chosen().map(|target| target.number)
}

/// The line the cursor, so the bar, is on.
fn line(editor: &Editor) -> usize {
    let (window, buffer) = editor.current();
    (buffer.text())
        .offset_to_point(window.selections.primary().cursor)
        .row
}

#[test]
fn its_keys_go_from_pull_request_to_pull_request_and_keep_it_open() {
    let (mut editor, mut dispatcher, mut list) = open(three());
    let at = &mut (&mut editor, &mut dispatcher, &mut list);
    let mut on = |keys| {
        let chosen = press((at.0, at.1, at.2), keys);
        (chosen, line(at.0))
    };
    assert_eq!(on("M-v"), (Some(7), 3), "it opens on the first");
    assert_eq!(on("n"), (Some(6), 4));
    assert_eq!(on("n"), (Some(3), 7), "past the heading");
    assert_eq!(on("n"), (Some(3), 7), "the last one");
    assert_eq!(on("p"), (Some(6), 4));
    assert_eq!(on("<up> C-p p"), (Some(7), 3), "the first one");
    assert_eq!(on("C-n <down>"), (Some(3), 7));
    assert!(list.is_open(&editor));
    assert!(list.shown().on_one);
}

#[test]
fn its_bar_stays_on_its_pull_request_or_goes_to_the_next_once_it_is_gone() {
    let (mut editor, mut dispatcher, mut list) = open(three());
    press((&mut editor, &mut dispatcher, &mut list), "n");
    // A line more above it: #6 is on another line.
    let mut lines = vec![("s", 0), ("x not added: why", 0), ("", 0), ("Open", 0)];
    lines.extend([("  #7  One", 7), ("  #6  Two", 6), ("  #5  New", 5)]);
    assert!(list.write(&mut editor, laid(&lines)));
    assert_eq!(list.chosen().unwrap().number, 6);
    assert_eq!(line(&editor), 5);
    assert!(!list.write(&mut editor, laid(&lines)), "the same text");
    // #6 is forgotten.
    lines.remove(5);
    list.write(&mut editor, laid(&lines));
    assert_eq!(list.chosen().unwrap().number, 5);
    assert_eq!(line(&editor), 5);
    // None is left, and then one is found.
    list.write(&mut editor, laid(&[("s", 0)]));
    assert_eq!(list.chosen(), None);
    assert!(!list.shown().on_one);
    list.write(&mut editor, three());
    assert_eq!(list.chosen().unwrap().number, 7);
    assert_eq!(line(&editor), 3);
}

#[test]
fn what_is_written_while_a_prompt_hides_it_has_its_bar_once_it_is_back() {
    let (mut editor, mut dispatcher, mut list) = open(three());
    press((&mut editor, &mut dispatcher, &mut list), "n");
    editor
        .open_prompt("Add pull request: ", Kind::Text { history: None })
        .unwrap();
    list.settle(&mut editor);
    assert!(list.is_open(&editor));
    let lines = [
        ("s", 0),
        ("  #8  New", 8),
        ("  #7  One", 7),
        ("  #6  Two", 6),
    ];
    list.write(&mut editor, laid(&lines));
    assert_eq!(
        press((&mut editor, &mut dispatcher, &mut list), "C-g"),
        Some(6)
    );
    assert_eq!(line(&editor), 3);
}

#[test]
fn a_region_a_drag_selected_stays() {
    let (mut editor, _, mut list) = open(three());
    let region = Selection {
        mark: Some(3),
        ..Selection::at(10)
    };
    let mut selections = SelectionSet::from_parts(vec![region], 0).unwrap();
    selections.set_mark_active(MarkActive::Active);
    editor.current_mut().0.selections = selections.clone();
    list.settle(&mut editor);
    assert_eq!(editor.window().selections, selections);
}

#[test]
fn a_key_it_lacks_closes_it_and_its_buffer_goes() {
    for key in ["q", "C-g", "C-f"] {
        let (mut editor, mut dispatcher, mut list) = open(three());
        let buffer = list.buffer;
        press((&mut editor, &mut dispatcher, &mut list), key);
        assert!(!list.is_open(&editor), "{key}");
        list.close(&mut editor);
        assert!(editor.buffer(buffer).is_none());
        assert_eq!(editor.current().1.text().to_string(), "abc");
    }
}

#[test]
fn its_own_keys_ask_for_what_its_edge_says() {
    let (mut editor, mut dispatcher, mut list) = open(three());
    for (key, wanted) in [
        ("RET", SpaceRequest::Pull(PullAct::Open)),
        ("o", SpaceRequest::Pull(PullAct::Open)),
        ("v", SpaceRequest::Pull(PullAct::View)),
        ("w", SpaceRequest::Pull(PullAct::CopyLink)),
        ("y", SpaceRequest::Pull(PullAct::CopyLink)),
        ("D", SpaceRequest::Pull(PullAct::Forget)),
        ("g", SpaceRequest::PullsRefresh),
        ("a", SpaceRequest::Pulls { all: true }),
    ] {
        press((&mut editor, &mut dispatcher, &mut list), key);
        let asked: Vec<SpaceRequest> = (editor.take_session_requests().into_iter())
            .filter_map(|request| match request {
                SessionRequest::Spaces(request) => Some(request),
                _ => None,
            })
            .collect();
        assert_eq!(asked, [wanted], "{key}");
        assert!(list.is_open(&editor), "{key}");
    }
}

/// `?` lists its keys in `*Help*`, which the float would cover: it closes (ADR 0284).
#[test]
fn question_mark_lists_its_keys_and_closes_it() {
    let (mut editor, mut dispatcher, mut list) = open(three());
    press((&mut editor, &mut dispatcher, &mut list), "?");
    assert!(!list.is_open(&editor));
    let help = (editor.windows())
        .filter_map(|window| editor.buffer(window.buffer()))
        .find(|buffer| buffer.name() == "*Help*")
        .expect("*Help* shows");
    let text = help.text().to_string();
    assert!(text.contains("space-pulls-all"), "{text}");
}

#[test]
fn what_shows_one_elsewhere_closes_it() {
    assert!(closes(PullAct::Open, false) && closes(PullAct::View, true));
    assert!(!closes(PullAct::View, false), "it says why it cannot");
    assert!(!closes(PullAct::CopyLink, true) && !closes(PullAct::Forget, true));
}

/// Its text is in its faces, and withheld from agents, as any float's is (ADR 0193).
#[test]
fn its_text_is_shown_in_its_faces_and_withheld_from_agents() {
    let (editor, _, list) = open(three());
    let buffer = editor.buffer(list.buffer).unwrap();
    assert_eq!(buffer.name(), "*pulls: s*");
    assert_eq!(buffer.text().to_string(), three().text);
    let faces = buffer.highlights().expect("the mode takes a host's faces");
    let (range, face) = &three().faces[0];
    assert_eq!(faces.at(range.start), Some(*face));
    assert!(buffer.withheld_from_agents());
}
