//! Tests of pdf-view-mode's commands (ADR 0231, steps 5b-2 and 5c): what each asks of the host
//! for the selected window's PDF, image-mode's scrolling among them, and what each refuses.
//!
//! Must not depend on: the host or the view helper; they read only what was asked.

use std::path::PathBuf;

use oso_core::buffer::Buffer;
use oso_core::command::{Args, Ctx, ExecuteError, Invocation, Prefix};
use oso_core::editor::{Editor, ImageChange, ImageScroll, PdfChange};

use crate::commands::tests::{editor, run};

/// An editor whose selected window shows a PDF's buffer.
fn pdf() -> Editor {
    let mut editor = editor("text");
    let id = editor.add_buffer(Buffer::visiting(PathBuf::from("/p/a.pdf")));
    editor.show(id);
    editor
}

/// What `editor` was asked, each for its selected window and buffer.
fn taken(editor: &mut Editor) -> Vec<ImageChange> {
    let (window, buffer) = (editor.window().id(), editor.window().buffer());
    editor
        .take_image_requests()
        .into_iter()
        .map(|request| {
            assert_eq!((request.window, request.buffer), (window, buffer));
            request.change
        })
        .collect()
}

/// What running `name` with `args` asked of the host.
fn asked(name: &str, args: Args) -> Vec<ImageChange> {
    let mut editor = pdf();
    let (result, _) = run(&mut editor, name, args);
    assert_eq!(result, Ok(()), "{name}");
    taken(&mut editor)
}

/// What running `name` with the answer `typed` asked, or its error.
fn typed(name: &str, typed: &str) -> Result<Vec<ImageChange>, String> {
    let mut editor = pdf();
    let registry = crate::commands::registry();
    let id = registry.lookup(name).unwrap();
    let invocation = Invocation {
        answer: Some(typed),
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(&mut editor, invocation);
    registry
        .execute(id, &mut ctx, Args::NONE)
        .map_err(|e| match e {
            ExecuteError::Failed { error, .. } => error.message().to_owned(),
            other => panic!("{other}"),
        })?;
    Ok(taken(&mut editor))
}

fn prefix(prefix: Prefix) -> Args {
    Args::with_prefix(Some(prefix))
}

fn pdf_change(change: PdfChange) -> [ImageChange; 1] {
    [ImageChange::Pdf(change)]
}

#[test]
fn outside_a_pdf_they_say_so_and_ask_nothing() {
    let mut editor = editor("text");
    for command in super::COMMANDS {
        let (result, _) = run(&mut editor, command.name, Args::NONE);
        assert!(result.is_err(), "{}", command.name);
    }
    assert!(editor.take_image_requests().is_empty());
}

#[test]
fn pages_go_by_one_or_by_a_numeric_argument_either_way() {
    let next = "pdf-view-next-page-command";
    let previous = "pdf-view-previous-page-command";
    assert_eq!(asked(next, Args::NONE), pdf_change(PdfChange::Next(1)));
    assert_eq!(
        asked(next, prefix(Prefix::Number(3))),
        pdf_change(PdfChange::Next(3))
    );
    assert_eq!(
        asked(next, prefix(Prefix::Negative)),
        pdf_change(PdfChange::Next(-1))
    );
    assert_eq!(asked(previous, Args::NONE), pdf_change(PdfChange::Next(-1)));
    assert_eq!(
        asked(previous, prefix(Prefix::Number(2))),
        pdf_change(PdfChange::Next(-2))
    );
    assert_eq!(
        asked("pdf-view-first-page", Args::NONE),
        pdf_change(PdfChange::First)
    );
    assert_eq!(
        asked("pdf-view-last-page", Args::NONE),
        pdf_change(PdfChange::Last)
    );
}

#[test]
fn goto_page_takes_the_number_typed() {
    assert_eq!(
        typed("pdf-view-goto-page", "3"),
        Ok(pdf_change(PdfChange::Goto(3)).to_vec())
    );
    assert_eq!(
        typed("pdf-view-goto-page", "three"),
        Err("No page number given".to_owned())
    );
}

#[test]
fn zoom_goes_by_pdf_tools_resize_factor_and_fits_ask_their_fit() {
    assert_eq!(
        asked("pdf-view-enlarge", Args::NONE),
        pdf_change(PdfChange::Zoom(1.1))
    );
    assert_eq!(
        asked("pdf-view-shrink", Args::NONE),
        pdf_change(PdfChange::Zoom(1.0 / 1.1))
    );
    for (name, change) in [
        ("pdf-view-scale-reset", PdfChange::Reset),
        ("pdf-view-fit-page-to-window", PdfChange::FitPage),
        ("pdf-view-fit-width-to-window", PdfChange::FitWidth),
        ("pdf-view-fit-height-to-window", PdfChange::FitHeight),
    ] {
        assert_eq!(asked(name, Args::NONE), pdf_change(change), "{name}");
    }
}

#[test]
fn a_scroll_goes_by_a_window_or_by_lines_and_on_to_another_page() {
    let up = "pdf-view-scroll-up-or-next-page";
    let down = "pdf-view-scroll-down-or-previous-page";
    let screens = |n| pdf_change(PdfChange::ScrollOrPage(ImageScroll::Screens(n)));
    let lines = |n| pdf_change(PdfChange::ScrollOrPage(ImageScroll::Lines(n)));
    assert_eq!(asked(up, Args::NONE), screens(1));
    assert_eq!(asked(up, prefix(Prefix::Number(3))), lines(3));
    assert_eq!(asked(up, prefix(Prefix::Negative)), screens(-1));
    assert_eq!(asked(down, Args::NONE), screens(-1));
    assert_eq!(asked(down, prefix(Prefix::Number(2))), lines(-2));
    assert_eq!(
        asked("pdf-view-next-line-or-next-page", prefix(Prefix::Number(4))),
        pdf_change(PdfChange::LineOrPage(4))
    );
    assert_eq!(
        asked("pdf-view-previous-line-or-previous-page", Args::NONE),
        pdf_change(PdfChange::LineOrPage(-1))
    );
}

#[test]
fn image_mode_s_scrolling_scrolls_a_pdf_s_page_within_it() {
    assert_eq!(
        asked("image-forward-hscroll", prefix(Prefix::Number(2))),
        pdf_change(PdfChange::Scroll(ImageScroll::Columns(2)))
    );
    assert_eq!(
        asked("image-next-line", Args::NONE),
        pdf_change(PdfChange::Scroll(ImageScroll::Lines(1)))
    );
    assert_eq!(
        asked("image-eol", Args::NONE),
        pdf_change(PdfChange::Scroll(ImageScroll::Right))
    );
}

#[test]
fn rotate_turns_clockwise_or_with_a_prefix_anticlockwise() {
    assert_eq!(
        asked("pdf-view-rotate", Args::NONE),
        pdf_change(PdfChange::Rotate(1))
    );
    assert_eq!(
        asked("pdf-view-rotate", prefix(Prefix::Universal(4))),
        pdf_change(PdfChange::Rotate(-1))
    );
}

#[test]
fn the_history_goes_back_and_forward_by_a_numeric_argument() {
    assert_eq!(
        asked("pdf-history-backward", Args::NONE),
        pdf_change(PdfChange::Back(1))
    );
    assert_eq!(
        asked("pdf-history-forward", prefix(Prefix::Number(2))),
        pdf_change(PdfChange::Back(-2))
    );
}

#[test]
fn a_register_s_name_is_the_character_typed() {
    assert_eq!(
        typed("pdf-view-position-to-register", "a"),
        Ok(pdf_change(PdfChange::ToRegister('a')).to_vec())
    );
    assert_eq!(
        typed("pdf-view-jump-to-register", "a"),
        Ok(pdf_change(PdfChange::JumpToRegister('a')).to_vec())
    );
    assert_eq!(
        typed("pdf-view-jump-to-register", ""),
        Err("No register given".to_owned())
    );
}
