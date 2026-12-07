//! Tests of a PDF's occur list's commands (ADR 0231, step 6c): what each asks of the host, for
//! which window and buffer, their reach, and what each refuses.
//!
//! Must not depend on: the host or the view helper; they read only what was asked.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, Mode};
use oso_core::command::{Args, Ctx, ExecuteError, Invocation, Prefix, Reach};
use oso_core::editor::{Editor, ImageChange, OccurAct, PdfChange};
use oso_core::minibuffer::Kind;

use super::{COMMANDS, PDF_OCCUR_ANSWER, PDF_OCCUR_HISTORY};
use crate::commands::tests::{editor, run};

/// What `editor` was asked: each act, with its window and buffer.
fn acts(
    editor: &mut Editor,
) -> Vec<(
    oso_core::window::WindowId,
    oso_core::buffer::BufferId,
    OccurAct,
)> {
    editor
        .take_image_requests()
        .into_iter()
        .filter_map(|request| match request.change {
            ImageChange::Pdf(PdfChange::Occur(act)) => Some((request.window, request.buffer, act)),
            _ => None,
        })
        .collect()
}

/// Runs the prompt's answer command with `typed` read.
fn answer(editor: &mut Editor, typed: &str) -> Result<(), String> {
    let registry = crate::commands::registry();
    let id = registry.lookup(PDF_OCCUR_ANSWER).unwrap();
    let invocation = Invocation {
        answer: Some(typed),
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(editor, invocation);
    registry
        .execute(id, &mut ctx, Args::NONE)
        .map_err(|e| match e {
            ExecuteError::Failed { error, .. } => error.message().to_owned(),
            other => panic!("{other}"),
        })
}

#[test]
fn reading_and_searching_are_a_person_s_and_acting_on_the_list_a_look() {
    for command in COMMANDS {
        let person = !command.name.starts_with("pdf-occur-") || command.name == PDF_OCCUR_ANSWER;
        let reach = if person { Reach::Person } else { Reach::Look };
        assert_eq!(command.reach, reach, "{}", command.name);
    }
}

#[test]
fn m_s_o_reads_a_regexp_or_a_string_and_its_prompt_and_the_search_s_list_in_the_pdf_s_window() {
    let mut editor = editor("text");
    let (result, _) = run(&mut editor, "pdf-occur", Args::NONE);
    assert!(result.is_err(), "outside a PDF");
    assert!(answer(&mut editor, "x").is_err(), "outside a PDF");
    assert!(acts(&mut editor).is_empty());
    let pdf = editor.add_buffer(Buffer::visiting(PathBuf::from("/p/a.pdf")));
    editor.show(pdf);
    let window = editor.window().id();
    let (result, _) = run(&mut editor, "pdf-occur", Args::NONE);
    assert_eq!(result, Ok(()));
    let universal = Args::with_prefix(Some(Prefix::Universal(4)));
    let (result, _) = run(&mut editor, "pdf-occur", universal);
    assert_eq!(result, Ok(()));
    assert_eq!(
        acts(&mut editor),
        [
            (window, pdf, OccurAct::Read { literal: false }),
            (window, pdf, OccurAct::Read { literal: true }),
        ]
    );
    // The prompt's answer, and M-s o in a search's prompt, go to the PDF's window beneath it.
    let kind = Kind::Text {
        history: Some(PDF_OCCUR_HISTORY),
    };
    editor
        .open_prompt("List lines matching regexp: ", kind)
        .unwrap();
    assert_eq!(answer(&mut editor, "wo.d"), Ok(()));
    assert_eq!(answer(&mut editor, ""), Ok(()));
    let (result, _) = run(&mut editor, "pdf-isearch-occur", Args::NONE);
    assert_eq!(result, Ok(()));
    let start = |pattern: &str| OccurAct::Start {
        pattern: pattern.to_owned(),
    };
    assert_eq!(
        acts(&mut editor),
        [
            (window, pdf, start("wo.d")),
            (window, pdf, start("")),
            (window, pdf, OccurAct::FromSearch),
        ]
    );
}

#[test]
fn the_list_s_keys_act_on_the_list_the_selected_window_shows() {
    let mut editor = editor("text");
    for name in [
        "pdf-occur-goto-occurrence",
        "pdf-occur-view-occurrence",
        "pdf-occur-revert-buffer",
    ] {
        let (result, _) = run(&mut editor, name, Args::NONE);
        assert!(result.is_err(), "{name} outside a list");
    }
    let list = editor.add_internal_buffer("*PDF-Occur*", Mode::PdfOccur);
    editor.show(list);
    let window = editor.window().id();
    for (name, act) in [
        ("pdf-occur-goto-occurrence", OccurAct::Goto),
        ("pdf-occur-view-occurrence", OccurAct::View),
        ("pdf-occur-revert-buffer", OccurAct::Again),
    ] {
        let (result, _) = run(&mut editor, name, Args::NONE);
        assert_eq!(result, Ok(()), "{name}");
        assert_eq!(acts(&mut editor), [(window, list, act)], "{name}");
    }
}
