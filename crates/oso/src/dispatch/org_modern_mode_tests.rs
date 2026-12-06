//! `org-modern-mode` through the [`Dispatcher`] (ADR 0240): an Org buffer opens with it as
//! `[org] modern` set; the command toggles it; a heading's stars, a list's bullets, a table's
//! bars and a rule are drawn as glyphs in their cells, the leading stars blank unless `org-indent-mode` is on, and no text
//! changes. Which line takes which glyph is oso-core's, against Emacs (org-modern).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::ops::ControlFlow;

use oso_core::buffer::{Buffer, Mode};
use oso_core::display_map::{CellKind, DisplayPoint, row_clusters};
use oso_core::editor::{Editor, Status};
use oso_core::window::{Screen, ViewSize};

use super::Dispatcher;
use super::motion_tests::text;

/// Shown all, as `content`, Org's view at open, would hide the bodies.
const TEXT: &str = "#+STARTUP: showall\n* A\n- item\n** B\n  * star\n| a | b |\n|---+---|\n\
                    | c | d |\n-----\n#+begin_src sh\n- code\n#+end_src\n";

/// An editor on `text` in Org mode, opened as a file is, with `[org] modern` as `modern` says.
fn opened(text: &str, modern: bool) -> (Dispatcher, Editor) {
    let mut buffer = Buffer::from_text("notes.org", text);
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(16, 60));
    editor.set_org_startup_modern(modern);
    let id = editor.window().buffer();
    editor.org_opened(id);
    (Dispatcher::new(), editor)
}

/// Each row of the window as a frame draws its text, past its lead.
fn drawn(editor: &Editor) -> Vec<String> {
    let mut screen = Screen::default();
    editor.screen(&mut screen);
    let display = editor.current().1.display();
    (screen.rows().iter())
        .map(|row| {
            let mut out = String::new();
            let from = DisplayPoint::new(row.line, screen.origin(row));
            row_clusters(&display, from, None, false, |cluster, _| {
                if cluster.kind == CellKind::LineBreak {
                    return ControlFlow::Break(());
                }
                out.push_str(cluster.text);
                ControlFlow::Continue(())
            });
            out
        })
        .collect()
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

/// The rows, the empty last line's too.
const TYPED: [&str; 13] = [
    "#+STARTUP: showall",
    "* A",
    "- item",
    "** B",
    "  * star",
    "| a | b |",
    "|---+---|",
    "| c | d |",
    "-----",
    "#+begin_src sh",
    "- code",
    "#+end_src",
    "",
];

const MODERN: [&str; 13] = [
    "#+STARTUP: showall",
    "◉ A",
    "◦ item",
    " ○ B",
    "  • star",
    "│ a │ b │",
    "├───┼───┤",
    "│ c │ d │",
    "─────",
    "#+begin_src sh",
    "- code",
    "#+end_src",
    "",
];

#[test]
fn the_setting_draws_glyphs_and_the_command_toggles_them() {
    let (mut d, mut editor) = opened(TEXT, true);
    assert_eq!(drawn(&editor), MODERN);
    let (_, result) = d.run_command(&mut editor, "org-modern-mode", None);
    assert_eq!(result, Ok(()));
    assert_eq!(echo(&editor), "Org-Modern mode disabled in current buffer");
    assert_eq!(drawn(&editor), TYPED);
    let (_, result) = d.run_command(&mut editor, "org-modern-mode", Some(1));
    assert_eq!(result, Ok(()));
    assert_eq!(echo(&editor), "Org-Modern mode enabled in current buffer");
    assert_eq!(drawn(&editor), MODERN);
    assert_eq!(text(&editor), TEXT);
    assert_eq!(drawn(&opened(TEXT, false).1), TYPED);
}

#[test]
fn leading_stars_show_as_typed_while_org_indent_mode_is_on() {
    let (mut d, mut editor) = opened(TEXT, true);
    let (_, result) = d.run_command(&mut editor, "org-indent-mode", Some(1));
    assert_eq!(result, Ok(()));
    assert_eq!(drawn(&editor)[3], "*○ B");
    let (_, result) = d.run_command(&mut editor, "org-indent-mode", Some(0));
    assert_eq!(result, Ok(()));
    assert_eq!(drawn(&editor)[3], " ○ B");
}

#[test]
fn another_mode_has_no_glyphs_and_refuses_the_command() {
    let (mut d, mut editor) = opened(TEXT, true);
    let id = editor.window().buffer();
    assert!(editor.set_buffer_mode(id, Mode::Fundamental));
    assert_eq!(drawn(&editor), TYPED);
    let (_, result) = d.run_command(&mut editor, "org-modern-mode", None);
    assert!(result.is_err(), "{result:?}");
    // Org mode again opens it as Org does.
    assert!(editor.set_buffer_mode(id, Mode::Org));
    assert_eq!(drawn(&editor), MODERN);
}
