//! Tests of pdf-view-mode's commands (ADR 0231, steps 5b-2, 5c and 5d): what each asks of the
//! host for the selected window's PDF, image-mode's scrolling among them, the page a label
//! goes to, the outline's own commands, `C-c C-o` (ADR 0249), midnight and themed modes, and what
//! each refuses.
//!
//! Must not depend on: the host or the view helper; they read only what was asked.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, Mode};
use oso_core::command::{Args, Ctx, ExecuteError, Invocation, Prefix};
use oso_core::complete::Candidate;
use oso_core::editor::{Editor, ImageChange, ImageScroll, OutlineAct, PdfChange};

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
    typed_in(&mut pdf(), name, typed)
}

/// What running `name` in `editor` with the answer `typed` asked, or its error.
fn typed_in(editor: &mut Editor, name: &str, typed: &str) -> Result<Vec<ImageChange>, String> {
    let registry = crate::commands::registry();
    let id = registry.lookup(name).unwrap();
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
        })?;
    Ok(taken(editor))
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

#[test]
fn a_label_goes_to_the_page_the_host_listed_it_at() {
    let mut editor = pdf();
    assert_eq!(
        typed_in(&mut editor, "pdf-view-goto-label", "1"),
        Err("The PDF's page labels are not read yet: try again".to_owned())
    );
    let labels =
        [("i", "1"), ("ii", "2"), ("1", "3")].map(|(label, page)| Candidate::new(label, "", page));
    editor.set_listed(super::PDF_LABELS, labels.into());
    assert_eq!(
        typed_in(&mut editor, "pdf-view-goto-label", "ii"),
        Ok(pdf_change(PdfChange::Goto(2)).to_vec())
    );
    assert_eq!(
        typed_in(&mut editor, "pdf-view-goto-label", "iv"),
        Err("No such label: iv".to_owned())
    );
}

#[test]
fn o_shows_the_outline_selected_but_with_a_prefix_not() {
    assert_eq!(
        asked("pdf-outline", Args::NONE),
        pdf_change(PdfChange::Outline(OutlineAct::Show { select: true }))
    );
    assert_eq!(
        asked("pdf-outline", prefix(Prefix::Universal(4))),
        pdf_change(PdfChange::Outline(OutlineAct::Show { select: false }))
    );
}

#[test]
fn the_outline_s_commands_ask_from_the_outline_only() {
    let commands = [
        ("pdf-outline-follow-link", OutlineAct::Follow),
        (
            "pdf-outline-follow-link-and-quit",
            OutlineAct::FollowAndQuit,
        ),
        ("pdf-outline-display-link", OutlineAct::Display),
        ("pdf-outline-select-pdf-window", OutlineAct::SelectPdf),
        (
            "pdf-outline-move-to-current-page",
            OutlineAct::ToCurrentPage,
        ),
        ("pdf-outline-quit-and-kill", OutlineAct::QuitAndKill),
    ];
    let mut editor = pdf();
    let outline = editor.add_internal_buffer("*Outline a.pdf*", Mode::PdfOutline);
    editor.show(outline);
    for (name, act) in commands {
        let (result, _) = run(&mut editor, name, Args::NONE);
        assert_eq!(result, Ok(()), "{name}");
        assert_eq!(taken(&mut editor), pdf_change(PdfChange::Outline(act)));
    }
    let mut in_pdf = pdf();
    let (result, _) = run(&mut in_pdf, "pdf-outline-follow-link", Args::NONE);
    assert!(result.is_err());
    assert!(in_pdf.take_image_requests().is_empty());
}

#[test]
fn c_c_c_o_asks_the_host_to_open_the_pdf_in_the_system_s_viewer_for_a_person_alone() {
    assert_eq!(
        asked("pdf-view-open-externally", Args::NONE),
        pdf_change(PdfChange::OpenExternally)
    );
    let registry = crate::commands::registry();
    let id = registry.lookup("pdf-view-open-externally").unwrap();
    assert_eq!(
        registry.get(id).unwrap().reach,
        oso_core::command::Reach::Person
    );
}

#[test]
fn c_c_c_r_m_and_t_ask_for_midnight_and_themed_modes() {
    use oso_core::editor::Recolour;
    assert_eq!(
        asked("pdf-view-midnight-minor-mode", Args::NONE),
        pdf_change(PdfChange::Recolour(Recolour::Midnight))
    );
    assert_eq!(
        asked("pdf-view-themed-minor-mode", Args::NONE),
        pdf_change(PdfChange::Recolour(Recolour::Themed))
    );
}
