//! Tests that the Org buffers that opened before the host's first settings, the file named at
//! launch or those a restart carried, take the look `[org]` gives, unless toggled since, and
//! that later settings are for the buffers that open after them (ADR 0237, ADR 0240).
//!
//! Must not depend on: the host or a window system.

use super::*;

/// An editor on Org text `text`, opened as Org opens it, before any settings came.
fn opened_early(text: &str) -> (Editor, BufferId) {
    let mut buffer = Buffer::from_text("notes.org", text);
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    let id = editor.current().0.buffer();
    editor.org_opened(id);
    (editor, id)
}

/// The first settings come: `[org] startup-indented` and `[org] modern` both on.
fn settle(editor: &mut Editor) {
    editor.set_org_startup_indented(true);
    editor.set_org_startup_modern(true);
    editor.settle_org_startup();
}

fn look(editor: &Editor, id: BufferId) -> (bool, bool) {
    (editor.org_indented(id), editor.org_modern(id))
}

#[test]
fn a_buffer_opened_before_the_settings_takes_their_look_when_they_come() {
    let (mut editor, id) = opened_early("* A\n- item\n");
    assert_eq!(
        look(&editor, id),
        (false, false),
        "the defaults, until they come"
    );
    settle(&mut editor);
    assert_eq!(look(&editor, id), (true, true));
    assert!(editor.org_visibilities.looks.early.is_empty());
}

#[test]
fn its_startup_keyword_still_wins() {
    let (mut editor, id) = opened_early("#+STARTUP: noindent\n* A\n");
    settle(&mut editor);
    assert_eq!(look(&editor, id), (false, true));
}

#[test]
fn a_toggle_before_the_settings_keeps_its_look() {
    let (mut editor, id) = opened_early("* A\n");
    editor.set_org_indented(id, false).unwrap();
    editor.set_org_modern(id, false).unwrap();
    settle(&mut editor);
    assert_eq!(look(&editor, id), (false, false));
}

#[test]
fn a_buffer_that_left_org_or_went_is_not_touched() {
    let (mut editor, id) = opened_early("* A\n");
    assert!(editor.set_buffer_mode(id, Mode::Fundamental));
    assert!(editor.org_visibilities.looks.early.is_empty());
    let (mut editor, id) = opened_early("* A\n");
    editor.forget_org_state(id);
    assert!(editor.org_visibilities.looks.early.is_empty());
    settle(&mut editor);
}

#[test]
fn later_settings_are_for_the_buffers_that_open_after_them() {
    let (mut editor, id) = opened_early("* A\n");
    settle(&mut editor);
    editor.set_org_startup_indented(false);
    editor.set_org_startup_modern(false);
    editor.settle_org_startup();
    assert_eq!(
        look(&editor, id),
        (true, true),
        "as Emacs's startup options"
    );
    editor.org_opened(id);
    assert_eq!(look(&editor, id), (false, false), "a reopening takes them");
    assert!(
        editor.org_visibilities.looks.early.is_empty(),
        "none waits now"
    );
}

#[test]
fn an_org_buffers_level_one_headings_are_drawn_at_the_scale_until_it_leaves_org() {
    let (mut editor, id) = opened_early("* One\n** Two\nbody\n");
    let scaled = |editor: &Editor| {
        let display = editor.buffer(id).unwrap().display();
        (0..display.row_count())
            .map(|line| display.line_scaled(line))
            .collect::<Vec<_>>()
    };
    // The body folds away as Org opens it: `content`.
    assert_eq!(scaled(&editor), [true, false, false], "before any settings");
    assert!(editor.set_buffer_mode(id, Mode::Fundamental));
    assert!(!scaled(&editor).contains(&true));
}
