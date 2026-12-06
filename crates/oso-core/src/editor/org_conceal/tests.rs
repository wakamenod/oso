//! Tests of Org's concealed markup in the editor (ADR 0244): a corpus as Emacs shows it, with
//! and without org-modern; the lines that hold a cursor as typed; edits, toggles and settings;
//! line motion; and, after any edits and moves, what a reading from scratch gives.
//!
//! Must not depend on: the host or a window system.

use proptest::prelude::*;

use super::*;
use crate::buffer::Replacement;
use crate::display_map::DisplayPoint;
use crate::frame::Way;
use crate::motion;
use crate::selection::SelectionSet;
use crate::window::ViewSize;

const CORPUS: &str = include_str!("corpus.org");
/// What Emacs 30's Org shows of each line of the corpus, `org-hide-emphasis-markers` on.
const SHOWN: &str = include_str!("shown.txt");
/// The same with the author's org-modern, its icons left out: they are not drawn in oso.
const SHOWN_MODERN: &str = include_str!("shown-modern.txt");

/// Lines of the corpus oso shows otherwise than Emacs, with why.
const DIVERGENCES: &[(&str, &str)] = &[(
    "Odd [[a][b]c]] and [[x][]] and [[][y]] and [[a]b]].",
    "a link with an empty description or target is no link to oso; Emacs hides part of it",
)];

/// An editor on Org text `text`, opened as Org opens it with `hide-emphasis-markers` as
/// `emphasis` says and the other settings as unset, its cursor at the end.
fn opened(text: &str, emphasis: bool) -> (Editor, BufferId) {
    let mut buffer = Buffer::from_text("notes.org", text);
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_org_hide_emphasis_markers(emphasis);
    editor.settle_org_startup();
    let id = editor.current().0.buffer();
    editor.org_opened(id);
    move_to(&mut editor, text.len());
    (editor, id)
}

/// Puts the cursor at `at`, as a command that ends there.
fn move_to(editor: &mut Editor, at: usize) {
    editor.begin_command();
    editor.current_mut().0.selections = SelectionSet::new(at);
    editor.end_command();
}

/// Puts the cursor at the buffer's end, as a command.
fn to_end(editor: &mut Editor, id: BufferId) {
    let end = editor.buffer(id).unwrap().text().len();
    move_to(editor, end);
}

/// Replaces `range` with `text`, as a command.
fn edit(editor: &mut Editor, id: BufferId, range: Range<usize>, text: &str) {
    editor.begin_command();
    editor
        .apply_edits(id, &[Replacement { range, text }])
        .unwrap();
    editor.end_command();
}

/// What each buffer line shows, with no fold.
fn shown(editor: &Editor, id: BufferId) -> Vec<String> {
    let buffer = editor.buffer(id).unwrap();
    let display = buffer.display();
    (0..buffer.text().line_count())
        .map(|row| {
            display
                .clusters(DisplayPoint::new(row, 0))
                .map(|cluster| cluster.text)
                .filter(|text| !matches!(*text, "\n" | "\r\n"))
                .collect()
        })
        .collect()
}

fn check_corpus(editor: &Editor, id: BufferId, expected: &str) {
    let shown = shown(editor, id);
    let mut wrong = Vec::new();
    for ((line, want), got) in CORPUS.lines().zip(expected.lines()).zip(&shown) {
        let diverges = DIVERGENCES.iter().any(|(typed, _)| *typed == line);
        if (got != want) != diverges {
            wrong.push(format!("{line:?}\n   oso: {got:?}\n emacs: {want:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_corpus_shows_as_emacs_shows_it() {
    let (editor, id) = opened(CORPUS, true);
    check_corpus(&editor, id, SHOWN);
}

#[test]
fn the_corpus_shows_as_emacs_shows_it_with_org_modern() {
    let (mut editor, id) = opened(CORPUS, true);
    editor.set_org_modern(id, true).unwrap();
    check_corpus(&editor, id, SHOWN_MODERN);
    editor.set_org_modern(id, false).unwrap();
    check_corpus(&editor, id, SHOWN);
}

#[test]
fn by_default_links_hide_and_emphasis_shows_as_in_emacs() {
    let (editor, id) = opened("A *b* [[t][d]]\n", false);
    assert_eq!(shown(&editor, id), ["A *b* d", ""]);
}

#[test]
fn a_line_with_a_cursor_shows_as_typed_until_the_cursor_leaves() {
    let text = "A *b* [[t][d]]\nC /e/\n";
    let (mut editor, id) = opened(text, true);
    assert_eq!(shown(&editor, id), ["A b d", "C e", ""]);
    let revision = editor.buffer(id).unwrap().revision();
    move_to(&mut editor, 3);
    // The link's target shows on the cursor's line.
    assert_eq!(shown(&editor, id), ["A *b* [[t][d]]", "C e", ""]);
    move_to(&mut editor, 16);
    assert_eq!(shown(&editor, id), ["A b d", "C /e/", ""]);
    // Nothing of the text changed: copy, search and the agent read it as typed.
    assert_eq!(editor.buffer(id).unwrap().revision(), revision);
    assert_eq!(editor.buffer(id).unwrap().text().to_string(), text);
}

#[test]
fn every_window_on_the_buffer_shows_its_cursor_lines_as_typed() {
    let (mut editor, id) = opened("*a*\n*b*\n*c*\n", true);
    editor.set_view_size(ViewSize::new(20, 40));
    move_to(&mut editor, 0);
    editor.split_window(Way::Down, true).unwrap();
    editor.begin_command();
    editor.current_mut().0.selections = SelectionSet::new(8);
    editor.end_command();
    assert_eq!(shown(&editor, id), ["*a*", "b", "*c*", ""]);
}

#[test]
fn an_edit_hides_what_it_typed_once_the_cursor_leaves_and_a_span_reaches_the_next_line() {
    let (mut editor, id) = opened("x\ntwo* y\n", true);
    assert_eq!(shown(&editor, id), ["x", "two* y", ""]);
    // `*` typed on the line before opens a span that ends on the next; the cursor stays at
    // the end.
    edit(&mut editor, id, 1..1, " *one");
    assert_eq!(shown(&editor, id), ["x one", "two y", ""]);
    move_to(&mut editor, 0);
    assert_eq!(shown(&editor, id), ["x *one", "two y", ""]);
    move_to(&mut editor, 14);
    assert_eq!(shown(&editor, id), ["x one", "two y", ""]);
}

#[test]
fn a_block_that_opens_or_closes_shows_its_lines_as_typed_or_hides_them() {
    let text = "#+begin_src\n*a*\n#+end_src\n*b*\n* H *c*\n";
    let (mut editor, id) = opened(text, true);
    assert_eq!(
        shown(&editor, id),
        ["#+begin_src", "*a*", "#+end_src", "b", "* H c", ""]
    );
    // Its end goes: the block runs to the next heading.
    edit(&mut editor, id, 16..26, "");
    to_end(&mut editor, id);
    assert_eq!(
        shown(&editor, id),
        ["#+begin_src", "*a*", "*b*", "* H c", ""]
    );
    // Its start goes too.
    edit(&mut editor, id, 0..12, "");
    to_end(&mut editor, id);
    assert_eq!(shown(&editor, id), ["a", "b", "* H c", ""]);
}

#[test]
fn the_toggles_change_what_the_selected_buffer_hides() {
    let (mut editor, id) = opened("A *b* [[t][d]]\n", false);
    assert_eq!(editor.org_toggle_emphasis_markers(), Ok(true));
    assert_eq!(shown(&editor, id), ["A b d", ""]);
    assert_eq!(editor.org_toggle_link_display(), Ok(false));
    assert_eq!(shown(&editor, id), ["A b [[t][d]]", ""]);
    assert_eq!(editor.org_toggle_emphasis_markers(), Ok(false));
    assert_eq!(shown(&editor, id), ["A *b* [[t][d]]", ""]);
    // An edit after hides nothing new.
    edit(&mut editor, id, 0..0, "*x* ");
    move_to(&mut editor, 0);
    to_end(&mut editor, id);
    assert_eq!(shown(&editor, id), ["*x* A *b* [[t][d]]", ""]);
}

#[test]
fn another_mode_or_a_buffer_past_the_limit_hides_nothing() {
    let (mut editor, id) = opened("A *b*\n", true);
    assert!(editor.buffer_mut(id).unwrap().set_mode(Mode::Fundamental));
    editor.org_opened(id);
    assert_eq!(shown(&editor, id), ["A *b*", ""]);
    let large = format!("A *b*\n{}", "x\n".repeat(ORG_OUTLINE_LIMIT / 2));
    let (editor, id) = opened(&large, true);
    assert_eq!(shown(&editor, id)[0], "A *b*");
}

#[test]
fn a_line_motion_lands_by_the_line_it_reaches_as_typed() {
    // The cursor after `[[t][d]]` on the first line, column 8 as typed.
    let (mut editor, id) = opened("[[t][d]] x\n[[t][d]] y\n", true);
    move_to(&mut editor, 8);
    let step = |display: &DisplaySnapshot, s: &mut Selection| motion::move_lines(display, s, 1);
    editor.begin_command();
    editor.show_landing_lines_as_typed(step);
    let (window, buffer) = editor.current_mut();
    let display = buffer.display();
    let _ = window
        .selections
        .update(|s| motion::move_lines(&display, s, 1));
    editor.end_command();
    // Column 8 of the second line as typed, not as concealed.
    assert_eq!(editor.window().selections.primary().cursor, 19);
    assert_eq!(shown(&editor, id), ["d x", "[[t][d]] y", ""]);
}

/// A text of Org's markup in a few lines, and blocks and headings.
fn org_text() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(vec![
            "*",
            "/",
            "=",
            "[[t][d]]",
            "[[u]]",
            " ",
            "a",
            "\n",
            "\n#+begin_src\n",
            "\n#+end_src\n",
            "\n* H ",
            "\n| ",
            "\n#+title: ",
            "\n- ",
        ]),
        0..24,
    )
    .prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn after_edits_and_moves_it_shows_what_a_reading_from_scratch_shows(
        text in org_text(),
        steps in prop::collection::vec(
            (any::<bool>(), any::<usize>(), 0..6usize, org_text()),
            1..10,
        ),
    ) {
        let (mut editor, id) = opened(&text, true);
        for (edits, at, len, insert) in steps {
            let rope = editor.buffer(id).unwrap().text().clone();
            let at = rope.to_string().floor_char_boundary(at % (rope.len() + 1));
            if edits {
                let end = rope.to_string().floor_char_boundary(at + len);
                edit(&mut editor, id, at..end, &insert);
            } else {
                move_to(&mut editor, at);
            }
            let incremental = shown(&editor, id);
            editor.conceal_whole(id);
            prop_assert_eq!(incremental, shown(&editor, id));
        }
    }
}
