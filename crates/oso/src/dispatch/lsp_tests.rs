//! Scenario tests of the `lsp` minor mode's layer through the [`Dispatcher`] (ADR 0138, Keys in
//! buffers a server follows): on while a server follows the buffer, kept while it waits to
//! start again, gone once it stopped or no server follows, and under a prefix argument.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

mod recipe;
mod runs;

use oso_core::buffer::{Buffer, ServerMark};
use oso_core::diagnostic::{Diagnostics, New, Severity, Tags};
use oso_core::editor::Editor;
use oso_core::key::KeySequence;

use super::Dispatcher;

/// A dispatcher and an editor whose buffer has errors at 4 and 10, and the mark `mark`.
pub(super) fn followed(mark: Option<ServerMark>) -> (Dispatcher, Editor) {
    let mut editor = Editor::with_buffer(Buffer::from_text("t.rs", &"x".repeat(20)));
    let id = editor.window().buffer();
    let buffer = editor.buffer_mut(id).unwrap();
    buffer.set_followed(true);
    buffer.set_server(mark);
    let new = |at: usize| New {
        range: at..at + 1,
        severity: Severity::Error,
        tags: Tags::default(),
        source: "",
        code: "",
        message: "m",
    };
    let revision = buffer.revision();
    assert!(buffer.take_diagnostics(revision, Diagnostics::new("fake", [new(4), new(10)], 20)));
    (Dispatcher::new(), editor)
}

pub(super) fn send(dispatcher: &mut Dispatcher, editor: &mut Editor, keys: &str) {
    let keys: KeySequence = keys.parse().unwrap();
    dispatcher.handle_keys(editor, keys.0);
}

fn cursor(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

#[test]
fn m_g_n_and_m_g_p_move_while_a_server_follows_the_buffer() {
    for mark in [
        ServerMark::Ready,
        ServerMark::Starting,
        ServerMark::Working(Some(40)),
    ] {
        for (next, previous) in [("M-g n", "M-g p"), ("M-g M-n", "M-g M-p")] {
            let (mut d, mut editor) = followed(Some(mark));
            send(&mut d, &mut editor, next);
            assert_eq!(cursor(&editor), 4, "{mark:?} {next}");
            send(&mut d, &mut editor, next);
            assert_eq!(cursor(&editor), 10);
            send(&mut d, &mut editor, previous);
            assert_eq!(cursor(&editor), 4, "{previous}");
        }
    }
}

#[test]
fn c_m_n_is_forward_list_where_a_server_follows_too() {
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    send(&mut d, &mut editor, "C-M-n");
    assert_eq!(
        cursor(&editor),
        20,
        "no list: the buffer's end, not a diagnostic"
    );
}

#[test]
fn the_layer_goes_once_the_server_stopped_or_none_follows() {
    for mark in [Some(ServerMark::Stopped), None] {
        let (mut d, mut editor) = followed(mark);
        send(&mut d, &mut editor, "C-e");
        let reading = d.keymaps.reading(&editor);
        let layers = d.keymaps.active(&reading, None, &editor);
        let on = (layers.minor.iter()).any(|layer| std::ptr::eq(*layer, &d.keymaps.lsp));
        assert!(!on, "{mark:?}");
    }
}

#[test]
fn a_prefix_argument_keeps_the_layer() {
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    send(&mut d, &mut editor, "C-u M-g n");
    assert_eq!(cursor(&editor), 4);
}

#[test]
fn the_layer_of_c_x_tab_comes_before_the_lsp_layer_while_it_is_open() {
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    send(&mut d, &mut editor, "C-SPC C-e C-x TAB");
    assert!(editor.indent_rigidly_layer());
    let reading = d.keymaps.reading(&editor);
    let layers = d.keymaps.active(&reading, None, &editor);
    assert_eq!(layers.minor.len(), 2);
    assert!(
        std::ptr::eq(layers.minor[0], &d.keymaps.rigid),
        "C-x TAB's first"
    );
    assert!(std::ptr::eq(layers.minor[1], &d.keymaps.lsp));
}

#[test]
fn m_comma_goes_back_through_the_jumps_while_a_server_follows_and_walks_buffers_elsewhere() {
    use oso_core::editor::ServerRequest;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    let followed_id = editor.window().buffer();
    // `M-.` asks the host, at the primary cursor.
    send(&mut d, &mut editor, "C-f C-f M-.");
    match editor.take_server_requests().as_slice() {
        [ServerRequest::Definition(at)] => {
            assert_eq!((at.buffer, at.offset, at.agent), (followed_id, 2, false));
        }
        other => panic!("{other:?}"),
    }
    // With a prefix argument, for the definition alone (ADR 0365).
    send(&mut d, &mut editor, "C-u M-.");
    match editor.take_server_requests().as_slice() {
        [ServerRequest::DefinitionAlone(at)] => assert_eq!((at.offset, at.agent), (2, false)),
        other => panic!("{other:?}"),
    }
    // The host jumps; `M-,` and `C-M-,` walk the window's history.
    editor.xref_to_place(followed_id, 15);
    assert_eq!(cursor(&editor), 15);
    send(&mut d, &mut editor, "M-,");
    assert_eq!(cursor(&editor), 2);
    send(&mut d, &mut editor, "C-M-,");
    assert_eq!(cursor(&editor), 15);
    send(&mut d, &mut editor, "C-M-,");
    assert!(
        echo(&editor).contains("No later place"),
        "{}",
        echo(&editor)
    );
    // In a buffer no server follows, `M-,` is `previous-buffer`.
    let (mut d, mut editor) = followed(None);
    let first = editor.window().buffer();
    let second = editor.add_buffer(Buffer::from_text("u.rs", "y"));
    editor.show(second);
    send(&mut d, &mut editor, "M-,");
    assert_eq!(editor.window().buffer(), first);
}

fn echo(editor: &Editor) -> String {
    let mut status = oso_core::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

#[test]
fn m_g_d_lists_the_project_s_diagnostics_and_ret_goes_to_the_one_picked() {
    use oso_core::buffer::Baseline;
    use oso_core::editor::{DiagnosticRow, DiagnosticRows, ListedAt};
    let path = std::path::PathBuf::from("/w/oso/t.rs");
    let mut buffer = Buffer::visiting(path.clone());
    buffer.apply_load(oso_core::load::decode_all(
        b"let x = 1;\nlet y = 2;\n",
        oso_core::display_map::TabWidth::default(),
    ));
    buffer.set_baseline(Baseline {
        location: path,
        file: None,
    });
    buffer.set_server(Some(ServerMark::Ready));
    let mut editor = Editor::with_buffer(buffer);
    let id = editor.window().buffer();
    let revision = editor.buffer(id).unwrap().revision();
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "M-g d");
    assert_eq!(editor.prompt().unwrap().label(), "Diagnostics in oso:");
    let request = editor.take_diagnostics_request().unwrap();
    let row = DiagnosticRow {
        path: "t.rs".into(),
        line: 2,
        at: ListedAt::Open {
            buffer: id,
            offset: 15,
            revision,
        },
        severity: Severity::Error,
        message: "m".into(),
        source: "".into(),
        code: "".into(),
    };
    editor.diagnostics_listed(DiagnosticRows::new(
        request.generation,
        vec![row],
        Some(0),
        false,
    ));
    send(&mut d, &mut editor, "RET");
    assert!(editor.prompt().is_none());
    assert_eq!(cursor(&editor), 15);
    // With no server, `M-g d` is not bound.
    let (mut d, mut editor) = followed(None);
    send(&mut d, &mut editor, "M-g d");
    assert!(editor.prompt().is_none());
}

#[test]
fn m_question_asks_for_references_and_ret_in_the_list_of_places_goes_to_the_row() {
    use oso_core::editor::{ListedAt, ListedHit, ServerRequest, XrefKind, XrefRow};
    use oso_core::editor::{VisitColumn, XrefRows};
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    let id = editor.window().buffer();
    send(&mut d, &mut editor, "C-f M-?");
    match editor.take_server_requests().as_slice() {
        [ServerRequest::References(at)] => {
            assert_eq!((at.buffer, at.offset, at.agent), (id, 1, false));
        }
        other => panic!("{other:?}"),
    }
    // The host opens the list once an answer has several places.
    let root = std::path::PathBuf::from("/w");
    let opened = d.list_xrefs(&mut editor, XrefKind::References, 3, root.clone());
    assert_eq!(opened, editor.prompt().map(|prompt| prompt.id()));
    assert!(
        d.list_xrefs(&mut editor, XrefKind::References, 4, root)
            .is_none(),
        "not over a prompt"
    );
    let row = |line| XrefRow {
        shown: "b.rs".into(),
        path: "/w/b.rs".into(),
        line,
        at: ListedAt::File {
            column: VisitColumn::Utf16(2),
        },
        text: "x".into(),
        said: None,
    };
    editor.xref_listed(XrefRows::new(3, vec![row(4), row(9)], false));
    send(&mut d, &mut editor, "C-n RET");
    assert!(editor.prompt().is_none());
    assert_eq!(
        editor.take_server_requests(),
        [ServerRequest::GoToXref],
        "lsp-go-to-xref asks the host"
    );
    assert_eq!(
        editor.take_xref_hit(),
        Some(ListedHit::File {
            path: "/w/b.rs".into(),
            line: 9,
            column: VisitColumn::Utf16(2)
        })
    );
}

#[test]
fn m_x_lsp_go_to_xref_opens_nothing() {
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    let name: Vec<String> = "lsp-go-to-xref".chars().map(String::from).collect();
    send(&mut d, &mut editor, &format!("M-x {} RET", name.join(" ")));
    assert!(editor.prompt().is_none());
    assert!(editor.take_server_requests().is_empty());
    assert!(echo(&editor).contains("M-. and M-?"), "{}", echo(&editor));
}

#[test]
fn the_agent_s_m_question_is_refused_and_asks_nothing_and_its_m_dot_asks() {
    use super::args::Given;
    use oso_core::command::Reach;
    use oso_core::editor::ServerRequest;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    let ran = d.run_for_agent(
        &mut editor,
        "lsp-find-references",
        Given::Nothing,
        Reach::Look,
    );
    let why = ran.unwrap().1.unwrap_err();
    assert!(why.contains("only the person opens"), "{why}");
    assert!(editor.take_server_requests().is_empty(), "nothing asked");
    let ran = d.run_for_agent(
        &mut editor,
        "lsp-find-definition",
        Given::Nothing,
        Reach::Look,
    );
    assert_eq!(ran.unwrap().1, Ok(()));
    match editor.take_server_requests().as_slice() {
        [ServerRequest::Definition(at)] => assert!(at.agent),
        other => panic!("{other:?}"),
    }
}

#[test]
fn c_c_c_d_and_c_h_dot_ask_and_the_description_s_keys_scroll_close_or_pass_on() {
    use oso_core::editor::ServerRequest;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    editor.set_frame_size(oso_core::frame::FrameSize {
        rows: 40,
        columns: 120,
    });
    for keys in ["C-c C-d", "C-h ."] {
        send(&mut d, &mut editor, keys);
        let asked = editor.take_server_requests();
        assert!(
            matches!(asked[..], [ServerRequest::Describe(_)]),
            "{keys}: {asked:?}"
        );
    }
    let long: String = (0..60).map(|n| format!("line {n}\n")).collect();
    let show = |editor: &mut Editor| {
        let at = editor.ask_at();
        assert!(editor.show_hover(at, "fake", &long));
    };
    show(&mut editor);
    send(&mut d, &mut editor, "C-v");
    assert_eq!(editor.hover().unwrap().top(), 18, "C-v scrolls it");
    send(&mut d, &mut editor, "M-v");
    assert_eq!(editor.hover().unwrap().top(), 0, "M-v scrolls it back");
    assert_eq!(cursor(&editor), 0, "the buffer's cursor stays");
    // Any other key closes it and does what it always does.
    send(&mut d, &mut editor, "C-f");
    assert!(editor.hover().is_none());
    assert_eq!(cursor(&editor), 1);
    // `C-g` closes it, and nothing more.
    show(&mut editor);
    send(&mut d, &mut editor, "C-g");
    assert!(editor.hover().is_none());
    // With none shown, `C-v` scrolls the window, as ever.
    assert!(editor.take_server_requests().is_empty());
}

/// Opens the popup in `editor` over `labels`, at the primary cursor.
fn pop(editor: &mut Editor, labels: &[&str]) {
    use oso_core::editor::{CompletionPopupAnswer, CompletionPopupItem};
    let items = labels
        .iter()
        .map(|label| CompletionPopupItem {
            label: (*label).into(),
            annotation: "".into(),
            filter: None,
            text: (*label).into(),
            stops: Box::default(),
            range: None,
            extra: Vec::new(),
        })
        .collect();
    let at = editor.ask_at();
    let answer = CompletionPopupAnswer {
        serial: 1,
        incomplete: false,
        invoked: false,
        at,
        revision: at.revision,
        items,
    };
    editor.open_completion_popup(answer).unwrap();
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

#[test]
fn c_m_i_asks_for_completions_and_the_popup_s_keys_move_insert_and_close() {
    use oso_core::editor::ServerRequest;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    let id = editor.window().buffer();
    let replace = oso_core::buffer::Replacement {
        range: 0..20,
        text: "fo",
    };
    editor.apply_edits(id, &[replace]).unwrap();
    send(&mut d, &mut editor, "C-e C-M-i");
    match editor.take_server_requests().as_slice() {
        [ServerRequest::Complete(at)] => assert_eq!((at.buffer, at.offset), (id, 2)),
        other => panic!("{other:?}"),
    }
    // Typing narrows, and `RET` inserts the first row at once, as `corfu-preselect` `valid`
    // (ADR 0236); with the popup closed, `RET` breaks the line.
    pop(&mut editor, &["foo", "format"]);
    send(&mut d, &mut editor, "r RET");
    assert!(editor.completion_popup().is_none());
    assert_eq!(text(&editor), "format");
    send(&mut d, &mut editor, "RET");
    assert_eq!(text(&editor), "format\n");
    // After a move, `RET` inserts the row moved to.
    pop(&mut editor, &["alpha", "beta"]);
    send(&mut d, &mut editor, "C-n RET");
    assert_eq!(text(&editor), "format\nbeta");
    // `C-g` closes, and so does any other command, which then runs.
    pop(&mut editor, &["betamax"]);
    send(&mut d, &mut editor, "C-g");
    assert!(editor.completion_popup().is_none());
    pop(&mut editor, &["betamax"]);
    send(&mut d, &mut editor, "C-a");
    assert!(editor.completion_popup().is_none());
    assert_eq!(cursor(&editor), 7, "C-a ran");
}

#[test]
fn the_agent_cannot_complete_at_point() {
    use super::args::Given;
    use oso_core::command::Reach;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    let ran = d.run_for_agent(
        &mut editor,
        "completion-at-point",
        Given::Nothing,
        Reach::Look,
    );
    assert!(ran.is_err(), "a Person command");
    assert!(editor.take_server_requests().is_empty());
}

#[test]
fn c_m_i_in_a_buffer_that_may_hold_secrets_asks_nothing() {
    let path = std::path::PathBuf::from("/tmp/.env");
    let mut buffer = Buffer::visiting(path.clone());
    buffer.judge_secret(Some(&[path]));
    buffer.set_followed(true);
    buffer.set_server(Some(ServerMark::Ready));
    let mut editor = Editor::with_buffer(buffer);
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-M-i");
    assert!(editor.take_server_requests().is_empty());
}

#[test]
fn an_agent_s_command_or_a_key_nothing_binds_closes_the_popup() {
    use super::args::Given;
    use oso_core::command::Reach;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    pop(&mut editor, &["xfoo"]);
    let ran = d.run_for_agent(&mut editor, "forward-char", Given::Nothing, Reach::Look);
    assert!(ran.is_ok());
    assert!(
        editor.completion_popup().is_none(),
        "the agent's command closes it"
    );
    pop(&mut editor, &["xfoo"]);
    send(&mut d, &mut editor, "C-x C-M-z");
    assert!(
        editor.completion_popup().is_none(),
        "an undefined key closes it"
    );
}

#[test]
fn only_the_person_s_typing_is_noted_for_completion() {
    use super::args::Given;
    use oso_core::command::Reach;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    send(&mut d, &mut editor, "a b c");
    let at = editor.take_completion_typed().expect("the person typed");
    let typed = editor.completion_typed(at).unwrap();
    assert_eq!((typed.last, typed.word_clusters), ('c', 3));
    // Moving is no typing.
    send(&mut d, &mut editor, "C-f");
    assert!(editor.take_completion_typed().is_none());
    // The agent types through the channel's `change`, never this command.
    let ran = d.run_for_agent(
        &mut editor,
        "self-insert-command",
        Given::Text("d"),
        Reach::Change,
    );
    assert!(ran.is_err(), "{ran:?}");
    assert!(editor.take_completion_typed().is_none());
}

#[test]
fn c_c_c_r_asks_for_the_code_actions_of_the_region_or_of_point() {
    use oso_core::editor::ServerRequest;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    send(&mut d, &mut editor, "C-f C-f C-c C-r");
    match editor.take_server_requests().as_slice() {
        [ServerRequest::CodeActions { at, start, end }] => {
            assert_eq!(
                (at.offset, *start, *end, at.agent),
                (2, 2, 2, false),
                "point"
            );
        }
        other => panic!("{other:?}"),
    }
    send(&mut d, &mut editor, "C-SPC C-f C-f C-f C-c C-r");
    match editor.take_server_requests().as_slice() {
        // The ask is from the cursor, at the region's end, as the answer is judged by it.
        [ServerRequest::CodeActions { at, start, end }] => {
            assert_eq!((at.offset, *start, *end), (5, 2, 5));
        }
        other => panic!("{other:?}"),
    }
    // An inactive mark is no region.
    send(&mut d, &mut editor, "C-g C-c C-r");
    match editor.take_server_requests().as_slice() {
        [ServerRequest::CodeActions { start, end, .. }] => assert_eq!((*start, *end), (5, 5)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn ret_in_the_list_of_code_actions_asks_the_host_to_apply_the_one_picked() {
    use oso_core::editor::{CodeActionItem, ServerRequest};
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    let item = |title: &str, preferred| CodeActionItem {
        title: title.into(),
        kind: Some("quickfix".into()),
        preferred,
        disabled: None,
    };
    let items = [item("Remove it", false), item("Import it", true)];
    assert!(d.list_code_actions(&mut editor, &items).is_some());
    assert!(
        d.list_code_actions(&mut editor, &items).is_none(),
        "not over a prompt"
    );
    send(&mut d, &mut editor, "RET");
    assert!(editor.prompt().is_none());
    assert_eq!(
        editor.take_server_requests(),
        [ServerRequest::ApplyCodeAction]
    );
    assert_eq!(editor.take_code_action_hit(), Some(1), "the preferred one");
    // By name, it opens nothing.
    let name: Vec<String> = "lsp-code-action-apply".chars().map(String::from).collect();
    send(&mut d, &mut editor, &format!("M-x {} RET", name.join(" ")));
    assert!(editor.take_server_requests().is_empty());
}

#[test]
fn the_agent_s_c_c_c_r_is_refused_and_asks_nothing() {
    use super::args::Given;
    use oso_core::command::Reach;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    for name in ["lsp-code-actions", "lsp-code-action-apply"] {
        for reach in [Reach::Look, Reach::Change] {
            let ran = d.run_for_agent(&mut editor, name, Given::Nothing, reach);
            assert!(
                ran.is_err() || ran.is_ok_and(|(_, done)| done.is_err()),
                "{name}"
            );
        }
    }
    assert!(editor.take_server_requests().is_empty());
}

#[test]
fn the_question_s_yes_asks_the_host_to_apply_the_waiting_action() {
    use oso_core::editor::ServerRequest;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    editor.ask("apply?", "lsp-code-action-confirm").unwrap();
    send(&mut d, &mut editor, "y");
    assert_eq!(
        editor.take_server_requests(),
        [ServerRequest::ConfirmCodeAction]
    );
}

#[test]
fn lsp_find_implementation_asks_for_the_person_and_the_agent_but_never_of_a_secret() {
    use super::args::Given;
    use oso_core::command::Reach;
    use oso_core::editor::ServerRequest;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    let id = editor.window().buffer();
    send(&mut d, &mut editor, "C-f C-f C-f");
    let (_, ran) = d.run_command(&mut editor, "lsp-find-implementation", None);
    assert_eq!(ran, Ok(()));
    match editor.take_server_requests().as_slice() {
        [ServerRequest::Implementation(at)] => {
            assert_eq!((at.buffer, at.offset, at.agent), (id, 3, false));
        }
        other => panic!("{other:?}"),
    }
    // `Look`, as `M-.`: the agent's asks too, and goes to the first of several.
    let ran = d.run_for_agent(
        &mut editor,
        "lsp-find-implementation",
        Given::Nothing,
        Reach::Look,
    );
    assert_eq!(ran.unwrap().1, Ok(()));
    match editor.take_server_requests().as_slice() {
        [ServerRequest::Implementation(at)] => assert!(at.agent),
        other => panic!("{other:?}"),
    }
    let path = std::path::PathBuf::from("/tmp/.env");
    let mut buffer = Buffer::visiting(path.clone());
    buffer.judge_secret(Some(&[path]));
    buffer.set_followed(true);
    buffer.set_server(Some(ServerMark::Ready));
    let mut editor = Editor::with_buffer(buffer);
    let (_, ran) = d.run_command(&mut editor, "lsp-find-implementation", None);
    assert!(ran.unwrap_err().contains("may hold secrets"));
    assert!(editor.take_server_requests().is_empty());
}
