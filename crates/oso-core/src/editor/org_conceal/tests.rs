//! Tests of Org's concealed markup in the editor (ADR 0244): a corpus as Emacs shows it, with
//! and without org-modern; the lines that hold a cursor as typed; edits, toggles and settings;
//! line motion; and, after any edits and moves, what a reading from scratch gives.
//!
//! Must not depend on: the host or a window system.

use proptest::prelude::*;

use super::*;
use crate::buffer::Replacement;
use crate::display_map::DisplayPoint;
use crate::frame::{CellRect, Way};
use crate::motion;
use crate::selection::SelectionSet;
use crate::window::ViewSize;

const CORPUS: &str = include_str!("corpus.org");
/// What Emacs 32.0.50's Org (9.8.10) shows of each line of the corpus, `org-hide-emphasis-markers` on.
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
    let step =
        |display: &DisplaySnapshot, s: &mut Selection| motion::move_lines(display, s, 1, [1, 1]);
    editor.begin_command();
    editor.show_landing_lines_as_typed(step);
    let (window, buffer) = editor.current_mut();
    let display = buffer.display();
    let _ = window
        .selections
        .update(|s| motion::move_lines(&display, s, 1, [1, 1]));
    editor.end_command();
    // Column 8 of the second line as typed, not as concealed.
    assert_eq!(editor.window().selections.primary().cursor, 19);
    assert_eq!(shown(&editor, id), ["d x", "[[t][d]] y", ""]);
}

#[test]
fn the_echo_names_the_link_under_point_hidden_or_not() {
    let text = "A [[https://example.com][d]] and https://plain.example b\n# c [[*H]]\n\
                #+begin_src\n[[t][d]]\n#+end_src\n";
    let (mut editor, id) = opened(text, true);
    let at = |editor: &mut Editor, offset: usize| {
        move_to(editor, offset);
        editor.org_link_at_point()
    };
    let link = Some("LINK: https://example.com".to_owned());
    assert_eq!(at(&mut editor, 0), None);
    assert_eq!(at(&mut editor, 2), link);
    assert_eq!(at(&mut editor, 27), link, "its last byte");
    assert_eq!(at(&mut editor, 28), None, "past it");
    let plain = text.find("https://plain").unwrap() + 3;
    let plain_link = Some("LINK: https://plain.example".to_owned());
    assert_eq!(at(&mut editor, plain), plain_link);
    let comment = text.find("[[*H]]").unwrap() + 2;
    assert_eq!(at(&mut editor, comment), Some("LINK: *H".to_owned()));
    let in_block = text.find("[[t][d]]").unwrap() + 2;
    assert_eq!(
        at(&mut editor, in_block),
        None,
        "a src block's text is no link"
    );
    // Shown literal, a link is still named.
    assert_eq!(editor.org_toggle_link_display(), Ok(false));
    assert_eq!(at(&mut editor, 2), link);
    // Another mode names none.
    assert!(editor.buffer_mut(id).unwrap().set_mode(Mode::Fundamental));
    assert_eq!(at(&mut editor, 2), None);
}

#[test]
fn a_buffer_past_the_limit_names_no_link() {
    let large = format!("[[t][d]]\n{}", "x\n".repeat(ORG_OUTLINE_LIMIT / 2));
    let (mut editor, _) = opened(&large, true);
    move_to(&mut editor, 2);
    assert_eq!(editor.org_link_at_point(), None);
}

#[test]
fn a_click_on_a_concealed_line_lands_on_the_character_under_the_pointer() {
    // Line 1 shows "A b d z" while the cursor is on line 0.
    let text = "x\nA *b* [[t][d]] z\n";
    let (mut editor, id) = opened(text, true);
    editor.set_frame_size(crate::frame::FrameSize {
        rows: 12,
        columns: 40,
    });
    let window = editor.window().id();
    for (column, landed) in [(0, "A"), (2, "b"), (3, " "), (4, "d"), (6, "z"), (9, "\n")] {
        move_to(&mut editor, 0);
        assert_eq!(shown(&editor, id)[1], "A b d z");
        editor.begin_command();
        assert!(editor.click_point(window, 1, column));
        editor.end_command();
        let at = editor.window().selections.primary().cursor;
        assert_eq!(&text[at..=at], landed, "column {column}");
        // Its line then shows as typed.
        assert_eq!(shown(&editor, id)[1], "A *b* [[t][d]] z");
    }
}

/// Runs isearch's worker in place, as the host's thread would, and takes in its reports.
fn drain(editor: &mut Editor) {
    while let Some(job) = editor.take_isearch_job() {
        let mut reports = Vec::new();
        job.run(|report| reports.push(report));
        for report in reports {
            editor.isearch_reported(report);
        }
    }
}

/// The cells of isearch's current match and of the others in view.
fn match_cells(editor: &Editor) -> (Vec<CellRect>, Vec<CellRect>) {
    let mut cells = crate::editor::MatchCells::default();
    editor.isearch_cells(editor.tiled().0.id(), &editor.screen_now(), &mut cells);
    (cells.current, cells.others)
}

#[test]
fn isearch_shows_its_match_s_line_as_typed_and_lights_only_what_shows_of_others() {
    let text = "x\nA [[https://ex.com][d]] *bo*\nB [[https://ex.com][d]] *bo*\n";
    let (mut editor, id) = opened(text, true);
    editor.set_view_size(ViewSize::new(10, 80));
    move_to(&mut editor, 0);
    let cell = |row, column, columns| CellRect {
        row,
        column,
        rows: 1,
        columns,
    };
    editor.begin_command();
    editor.isearch_begin(false, false);
    editor.end_command();
    editor.begin_command();
    editor.isearch_add("ex.com");
    drain(&mut editor);
    editor.end_command();
    // The match's line shows as typed; the other's match is all hidden, and lights nothing.
    assert_eq!(shown(&editor, id)[1], "A [[https://ex.com][d]] *bo*");
    assert_eq!(shown(&editor, id)[2], "B d bo");
    assert_eq!(match_cells(&editor), (vec![cell(1, 12, 6)], vec![]));
    editor.begin_command();
    editor.isearch_exit();
    editor.end_command();
    move_to(&mut editor, 0);
    editor.begin_command();
    editor.isearch_begin(false, false);
    editor.end_command();
    editor.begin_command();
    editor.isearch_add("bo*");
    drain(&mut editor);
    editor.end_command();
    // The other's match lights what shows of it: `bo`, not its hidden `*`.
    assert_eq!(
        match_cells(&editor),
        (vec![cell(1, 25, 3)], vec![cell(2, 4, 2)])
    );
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

/// A property test's number of cases: `default`, or `PROPTEST_CASES` if it is set, so that a
/// longer run can be asked for.
fn cases(default: u32) -> ProptestConfig {
    if std::env::var_os("PROPTEST_CASES").is_some() {
        ProptestConfig::default()
    } else {
        ProptestConfig::with_cases(default)
    }
}

proptest! {
    #![proptest_config(cases(128))]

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

/// An edit under a fold, in a buffer that does not wrap but whose level-1 headings are scaled,
/// reaches the window's rows that do not wrap, which then follow the fold's next change: their
/// rows once missed it, and the next splice read past their end (ADR 0246).
#[test]
fn an_edit_under_a_fold_reaches_scaled_rows_that_do_not_wrap() {
    let text = "\n* H \n#+end_src\n\n* H  \n#+end_src\n[[u]]\n* H [[u]]* \n#+title: \n| \n\
                #+begin_src\n\n#+end_src\n";
    let (mut editor, id) = opened(text, true);
    assert!(!editor.buffer(id).unwrap().wraps());
    move_to(&mut editor, 51);
    move_to(&mut editor, 16);
    edit(&mut editor, id, 6..7, "\n#+begin_src\n\n* H *\n- ");
    edit(&mut editor, id, 6..11, "[[t][d]]\n#+begin_src\n");
    let len = editor.buffer(id).unwrap().text().len();
    let rows = editor.current().0.wrap_map().expect("rows of scaled lines");
    assert_eq!(rows.snapshot().len(), len);
    let incremental = shown(&editor, id);
    editor.conceal_whole(id);
    assert_eq!(incremental, shown(&editor, id));
}

/// An edit at the start of a line whose span closed one from the line before, that leaves the
/// line no longer joining, reads that line before again: its marker, no longer closed, shows.
#[test]
fn an_edit_that_breaks_a_span_from_the_line_before_shows_its_marker_again() {
    let (mut editor, id) = opened("*\n#+end_src\n", true);
    edit(
        &mut editor,
        id,
        0..1,
        "**[[t][d]]****[[t][d]]\n| \n* H \n#+begin_src\n* *",
    );
    edit(
        &mut editor,
        id,
        50..53,
        "\n| *\n#+end_src\n[[t][d]] *\n#+end_src\n/[[t][d]]\n[[u]]/\n#+end_src\n*\n|  ",
    );
    // `/[[t][d]]` and `[[u]]/` are one span, its markers hidden.
    assert_eq!(&shown(&editor, id)[10..12], ["d", "u"]);
    // A blank line between them ends it: the first `/` shows again.
    edit(&mut editor, id, 96..96, "\n| ");
    let incremental = shown(&editor, id);
    assert_eq!(&incremental[10..13], ["/d", "", "| u/"]);
    editor.conceal_whole(id);
    assert_eq!(incremental, shown(&editor, id));
}
