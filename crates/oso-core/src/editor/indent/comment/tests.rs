//! Tests of the comment commands (ADR 0224): each mode's markers, a region commented at its
//! least indentation and uncommented, `M-;` on a line with code, with a comment and blank,
//! `comment-line`'s moves, `comment-kill`, several cursors in one undo step, tabs, and the
//! buffers with no comment syntax.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::super::tests::{LIMIT, command};
use super::{CommentAct, CommentError, MAX_CHANGED_LINES};
use crate::buffer::{Buffer, BufferId, EditError, Mode, ReadOnly};
use crate::editor::Editor;
use crate::indent::{Settings, Style};
use crate::selection::{MarkActive, Selection, SelectionSet};

/// An editor showing `marked` in `mode`: a `|` is a cursor, with its mark at the `[` before it
/// if there is one; the marks are taken out, and the regions shown if `shown`.
fn shown_in(mode: Mode, marked: &str, shown: bool) -> (Editor, BufferId) {
    let mut text = String::new();
    let mut parts = Vec::new();
    let mut mark = None;
    for c in marked.chars() {
        match c {
            '[' => mark = Some(text.len()),
            '|' => parts.push(Selection {
                cursor: text.len(),
                mark: mark.take(),
                goal: None,
            }),
            _ => text.push(c),
        }
    }
    let mut buffer = Buffer::from_text("t", &text);
    assert!(buffer.set_mode(mode));
    let mut editor = Editor::with_buffer(buffer);
    let mut set = SelectionSet::from_parts(parts, 0).unwrap();
    if shown {
        set.set_mark_active(MarkActive::Active);
    }
    editor.windows[0].selections = set;
    let id = editor.window().buffer();
    (editor, id)
}

fn text(editor: &Editor, id: BufferId) -> String {
    editor.buffer(id).unwrap().text().to_string()
}

/// The text with `|` where every cursor is.
fn marked(editor: &Editor, id: BufferId) -> String {
    let mut text = text(editor, id);
    let mut cursors: Vec<usize> = (editor.windows[0].selections.iter())
        .map(|selection| selection.cursor)
        .collect();
    cursors.sort_unstable();
    for at in cursors.into_iter().rev() {
        text.insert(at, '|');
    }
    text
}

fn region(editor: &mut Editor, act: CommentAct) -> Result<(), CommentError> {
    command(editor, |editor| editor.comment_region(act, LIMIT))
}

fn dwim(editor: &mut Editor) -> Result<(), CommentError> {
    command(editor, |editor| editor.comment_dwim(LIMIT))
}

fn line(editor: &mut Editor, count: isize) -> Result<(), CommentError> {
    command(editor, |editor| editor.comment_line(count, LIMIT))
}

/// `comment-region` over `marked`'s region in `mode`, then `uncomment-region` back: the text
/// between, and that it came back.
fn round_trip(mode: Mode, marked: &str) -> String {
    let (mut editor, id) = shown_in(mode, marked, true);
    let before = text(&editor, id);
    region(&mut editor, CommentAct::Comment).unwrap();
    let commented = text(&editor, id);
    region(&mut editor, CommentAct::Uncomment).unwrap();
    assert_eq!(text(&editor, id), before, "{mode:?}");
    commented
}

#[test]
fn each_mode_comments_with_its_markers() {
    let cases = [
        (Mode::Rust, "// a\n"),
        (Mode::Go, "// a\n"),
        (Mode::JavaScript, "// a\n"),
        (Mode::TypeScript, "// a\n"),
        (Mode::Tsx, "// a\n"),
        (Mode::C, "// a\n"),
        (Mode::Cpp, "// a\n"),
        (Mode::Swift, "// a\n"),
        (Mode::Dart, "// a\n"),
        (Mode::Java, "// a\n"),
        (Mode::Kotlin, "// a\n"),
        (Mode::Groovy, "// a\n"),
        (Mode::ObjectiveC, "// a\n"),
        (Mode::Ruby, "# a\n"),
        (Mode::Python, "# a\n"),
        (Mode::Makefile, "# a\n"),
        (Mode::Dockerfile, "# a\n"),
        (Mode::Just, "# a\n"),
        (Mode::Sql, "-- a\n"),
        (Mode::Bash, "# a\n"),
        (Mode::Toml, "# a\n"),
        (Mode::Yaml, "# a\n"),
        (Mode::Latex, "% a\n"),
        (Mode::Css, "/* a */\n"),
        (Mode::Html, "<!-- a -->\n"),
        (Mode::Xml, "<!-- a -->\n"),
        (Mode::Markdown, "<!-- a -->\n"),
    ];
    for (mode, commented) in cases {
        assert_eq!(round_trip(mode, "[a\n|"), commented, "{mode:?}");
    }
}

#[test]
fn dwim_finds_the_comment_it_added_in_every_mode() {
    let modes = [
        Mode::Rust,
        Mode::Go,
        Mode::JavaScript,
        Mode::TypeScript,
        Mode::Tsx,
        Mode::C,
        Mode::Cpp,
        Mode::Swift,
        Mode::Dart,
        Mode::Java,
        Mode::Kotlin,
        Mode::Python,
        Mode::Makefile,
        Mode::Dockerfile,
        Mode::Just,
        Mode::Sql,
        Mode::Ruby,
        Mode::Bash,
        Mode::Toml,
        Mode::Yaml,
        Mode::Latex,
        Mode::Css,
        Mode::Html,
        Mode::Xml,
        Mode::Markdown,
    ];
    for mode in modes {
        let (mut editor, id) = shown_in(mode, "x|\n", false);
        dwim(&mut editor).unwrap();
        let added = marked(&editor, id);
        editor.windows[0].selections = SelectionSet::from_parts(vec![Selection::at(0)], 0).unwrap();
        dwim(&mut editor).unwrap();
        assert_eq!(marked(&editor, id), added, "{mode:?}");
    }
}

#[test]
fn a_region_is_commented_at_its_least_indentation() {
    let commented = round_trip(Mode::Rust, "fn f() {\n[    a();\n\n      b();\n  \n|}\n");
    assert_eq!(
        commented, "fn f() {\n    // a();\n\n    //   b();\n  \n}\n",
        "blank lines stay as they are"
    );
    // A region from the middle of a line takes that line; one that ends at a line's start
    // does not take that line.
    let commented = round_trip(Mode::Ruby, "a[b\nc\n|d\n");
    assert_eq!(commented, "# ab\n# c\nd\n");
}

#[test]
fn block_comments_wrap_each_line() {
    let commented = round_trip(Mode::Css, "[a { }\n  b { }\n|");
    assert_eq!(commented, "/* a { } */\n/*   b { } */\n");
    let commented = round_trip(Mode::Html, "[<p>\n  x\n</p>|");
    assert_eq!(commented, "<!-- <p> -->\n<!--   x -->\n<!-- </p> -->");
}

#[test]
fn the_toggle_uncomments_only_when_every_line_is_commented() {
    let (mut editor, id) = shown_in(Mode::Rust, "[// a\n// b\n|", true);
    region(&mut editor, CommentAct::Toggle).unwrap();
    assert_eq!(text(&editor, id), "a\nb\n");
    let (mut editor, id) = shown_in(Mode::Rust, "[// a\nb\n|", true);
    region(&mut editor, CommentAct::Toggle).unwrap();
    assert_eq!(text(&editor, id), "// // a\n// b\n");
    // `comment-region` comments a commented line again.
    let (mut editor, id) = shown_in(Mode::Rust, "[// a\n|", true);
    region(&mut editor, CommentAct::Comment).unwrap();
    assert_eq!(text(&editor, id), "// // a\n");
}

#[test]
fn uncommenting_takes_the_marker_and_one_space() {
    let (mut editor, id) = shown_in(Mode::Rust, "[  //   a\n  //b\n  x\n|", true);
    region(&mut editor, CommentAct::Uncomment).unwrap();
    assert_eq!(text(&editor, id), "    a\n  b\n  x\n");
    let (mut editor, id) = shown_in(Mode::Css, "[/*a*/\n/**/\n/* b  */\n|", true);
    region(&mut editor, CommentAct::Uncomment).unwrap();
    assert_eq!(text(&editor, id), "a\n\nb \n");
}

#[test]
fn tabs_are_kept() {
    let (mut editor, id) = shown_in(Mode::Go, "[\tf()\n\t\tg()\n|", true);
    let settings = Settings::new(8, Style::Tabs, 8).unwrap();
    editor.buffer_mut(id).unwrap().set_indent_settings(settings);
    region(&mut editor, CommentAct::Comment).unwrap();
    assert_eq!(text(&editor, id), "\t// f()\n\t// \tg()\n");
    // A tab that passes the least column keeps the marker before it.
    let (mut editor, id) = shown_in(Mode::Go, "[    f()\n\tg()\n|", true);
    region(&mut editor, CommentAct::Comment).unwrap();
    assert_eq!(text(&editor, id), "    // f()\n// \tg()\n");
}

#[test]
fn dwim_adds_a_comment_after_the_code_or_goes_to_the_one_there() {
    let cases = [
        ("let x = 1;|\n", "let x = 1; // |\n"),
        ("|let x = 1;   \n", "let x = 1; // |   \n"),
        ("let x = 1; // |a\n", "let x = 1; // |a\n"),
        ("|let x = 1; //a\n", "let x = 1; //|a\n"),
        ("  |// a\n", "  // |a\n"),
        // A marker in a string is not a comment's.
        ("|let s = \"//\";\n", "let s = \"//\"; // |\n"),
        ("|let s = \"//\"; // c\n", "let s = \"//\"; // |c\n"),
    ];
    for (before, after) in cases {
        let (mut editor, id) = shown_in(Mode::Rust, before, false);
        dwim(&mut editor).unwrap();
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    let (mut editor, id) = shown_in(Mode::Css, "a { }|\n", false);
    dwim(&mut editor).unwrap();
    assert_eq!(marked(&editor, id), "a { } /* | */\n");
    let (mut editor, id) = shown_in(Mode::Bash, "|echo $# 'a#b' # c\n", false);
    dwim(&mut editor).unwrap();
    assert_eq!(marked(&editor, id), "echo $# 'a#b' # |c\n");
    let (mut editor, id) = shown_in(Mode::Markdown, "|a `<!--` <!-- b -->\n", false);
    dwim(&mut editor).unwrap();
    assert_eq!(marked(&editor, id), "a `<!--` <!-- |b -->\n");
}

#[test]
fn dwim_on_a_blank_line_indents_and_starts_a_comment() {
    let (mut editor, id) = shown_in(Mode::Rust, "fn f() {\n|\n}\n", false);
    dwim(&mut editor).unwrap();
    assert_eq!(marked(&editor, id), "fn f() {\n    // |\n}\n");
    // With no rules, the line keeps its blanks.
    let (mut editor, id) = shown_in(Mode::Yaml, "a:\n  |\n", false);
    dwim(&mut editor).unwrap();
    assert_eq!(marked(&editor, id), "a:\n  # |\n");
    let (mut editor, id) = shown_in(Mode::Html, "|", false);
    dwim(&mut editor).unwrap();
    assert_eq!(marked(&editor, id), "<!-- | -->");
}

#[test]
fn dwim_with_a_region_toggles_it_and_without_one_goes_by_the_line() {
    let (mut editor, id) = shown_in(Mode::Rust, "[a\nb|\n", true);
    dwim(&mut editor).unwrap();
    assert_eq!(text(&editor, id), "// a\n// b\n");
    // The edit hides the region, as Emacs deactivates the mark; shown again, it uncomments.
    let set = &mut editor.windows[0].selections;
    assert!(!set.mark_active().is_active());
    set.set_mark_active(MarkActive::Active);
    dwim(&mut editor).unwrap();
    assert_eq!(text(&editor, id), "a\nb\n");
    // A region not shown is none.
    let (mut editor, id) = shown_in(Mode::Rust, "[a\nb|\n", false);
    dwim(&mut editor).unwrap();
    assert_eq!(marked(&editor, id), "a\nb // |\n");
}

#[test]
fn several_cursors_change_in_one_undo_step() {
    let (mut editor, id) = shown_in(Mode::Rust, "a|\nb|\n|\nc|\n", false);
    dwim(&mut editor).unwrap();
    assert_eq!(marked(&editor, id), "a // |\nb // |\n// |\nc // |\n");
    command(&mut editor, Editor::undo).unwrap();
    assert_eq!(text(&editor, id), "a\nb\n\nc\n");
    // Two cursors on one line comment it once.
    let (mut editor, id) = shown_in(Mode::Rust, "|a|\n", false);
    dwim(&mut editor).unwrap();
    assert_eq!(text(&editor, id), "a // \n");
}

#[test]
fn comment_line_toggles_lines_and_moves_past_them() {
    let (mut editor, id) = shown_in(Mode::Rust, "a|\n  b\nc\n", false);
    line(&mut editor, 1).unwrap();
    assert_eq!(marked(&editor, id), "// a\n  |b\nc\n");
    line(&mut editor, 2).unwrap();
    assert_eq!(marked(&editor, id), "// a\n//   b\n// c\n|");
    let (mut editor, id) = shown_in(Mode::Rust, "// a\n// b\n|// c\n", false);
    line(&mut editor, -2).unwrap();
    assert_eq!(marked(&editor, id), "|// a\nb\nc\n");
    // The last line with no line break: the cursor goes to the end.
    let (mut editor, id) = shown_in(Mode::Rust, "|a", false);
    line(&mut editor, 1).unwrap();
    assert_eq!(marked(&editor, id), "// a|");
    // With a region, its lines, and the cursor stays.
    let (mut editor, id) = shown_in(Mode::Rust, "[a\nb|\nc\n", true);
    line(&mut editor, 1).unwrap();
    assert_eq!(marked(&editor, id), "// a\n// b|\nc\n");
    let (mut editor, id) = shown_in(Mode::Rust, "a|\n", false);
    line(&mut editor, 0).unwrap();
    assert_eq!(marked(&editor, id), "a|\n");
}

#[test]
fn comment_kill_kills_the_comment_and_the_blanks_before_it() {
    let (mut editor, id) = shown_in(Mode::Rust, "|a(); // c\nb();\n  // d\n", false);
    command(&mut editor, |editor| editor.comment_kill(3)).unwrap();
    assert_eq!(text(&editor, id), "a();\nb();\n\n");
    let killed = editor.kill_ring().get(0).map(|entry| entry.joined());
    assert_eq!(killed.as_deref(), Some(" // c\n  // d"));
    let (mut editor, id) = shown_in(Mode::Css, "a { } /* c */ b|\n", false);
    command(&mut editor, |editor| editor.comment_kill(1)).unwrap();
    assert_eq!(text(&editor, id), "a { } b\n");
    let (mut editor, id) = shown_in(Mode::Rust, "|let s = \"//\";\n", false);
    command(&mut editor, |editor| editor.comment_kill(1)).unwrap();
    assert_eq!(text(&editor, id), "let s = \"//\";\n");
    assert!(editor.kill_ring().is_empty());
    // A line of markers in a string reads past the budget: nothing is added.
    let crafted = format!("|let s = \"{}\";\n", "/".repeat(1 << 20));
    let (mut editor, id) = shown_in(Mode::Rust, &crafted, false);
    assert_eq!(dwim(&mut editor), Err(CommentError::TooLarge));
    assert_eq!(text(&editor, id).len(), crafted.len() - 1);
}

#[test]
fn modes_with_no_comment_syntax_change_nothing() {
    for mode in [Mode::Json, Mode::Fundamental] {
        let (mut editor, id) = shown_in(mode, "[a|\n", true);
        assert_eq!(dwim(&mut editor), Err(CommentError::NoSyntax));
        assert_eq!(line(&mut editor, 1), Err(CommentError::NoSyntax));
        assert_eq!(
            region(&mut editor, CommentAct::Comment),
            Err(CommentError::NoSyntax)
        );
        assert_eq!(text(&editor, id), "a\n");
    }
}

#[test]
fn a_region_needs_a_mark_and_a_writable_buffer() {
    let (mut editor, _) = shown_in(Mode::Rust, "a|\n", false);
    assert_eq!(
        region(&mut editor, CommentAct::Comment),
        Err(CommentError::NoMark)
    );
    let mut buffer = Buffer::from_bytes("bad", b"a\xff");
    assert!(buffer.set_mode(Mode::Rust));
    let mut editor = Editor::with_buffer(buffer);
    assert_eq!(
        dwim(&mut editor),
        Err(CommentError::Edit(EditError::ReadOnly(
            ReadOnly::InvalidUtf8
        )))
    );
}

#[test]
fn too_many_lines_are_refused_whole() {
    // A splice a line, two for a block comment's.
    for (mode, lines) in [
        (Mode::Rust, MAX_CHANGED_LINES + 1),
        (Mode::Css, MAX_CHANGED_LINES / 2 + 1),
    ] {
        let (mut editor, id) = shown_in(mode, &format!("[{}|", "a\n".repeat(lines)), true);
        assert_eq!(
            region(&mut editor, CommentAct::Comment),
            Err(CommentError::TooLarge)
        );
        assert_eq!(text(&editor, id).len(), lines * 2);
    }
    let (mut editor, id) = shown_in(
        Mode::Rust,
        &format!("[{}|", "a\n".repeat(MAX_CHANGED_LINES)),
        true,
    );
    region(&mut editor, CommentAct::Comment).unwrap();
    assert!(text(&editor, id).starts_with("// a\n"));
    let lines = MAX_CHANGED_LINES + 1;
    let (mut editor, id) = shown_in(Mode::Rust, &format!("|{}", "a // b\n".repeat(lines)), false);
    let count = isize::try_from(lines).unwrap();
    assert_eq!(
        command(&mut editor, |editor| editor.comment_kill(count)),
        Err(CommentError::TooLarge)
    );
    assert_eq!(text(&editor, id).len(), lines * 7);
    assert!(editor.kill_ring().is_empty());
    let (mut editor, _) = shown_in(Mode::Rust, "[a\nb\n|", true);
    assert_eq!(
        command(&mut editor, |editor| editor
            .comment_region(CommentAct::Comment, 4)),
        Err(CommentError::TooMuchText)
    );
}

proptest::proptest! {
    /// Commenting a region and uncommenting it gives back its text, whatever its line breaks,
    /// blanks, markers, multibyte characters and combining marks.
    #[test]
    fn commenting_then_uncommenting_gives_the_text_back(
        pieces in proptest::collection::vec(
            proptest::sample::select(vec![
                "a", " ", "\t", "\n", "\r\n", "//", "/*", "*/", "#", "é", "\u{301}", "日",
            ]),
            0..40,
        ),
        block in proptest::bool::ANY,
    ) {
        let text: String = pieces.concat();
        let mode = if block { Mode::Css } else { Mode::Rust };
        let mut buffer = Buffer::from_text("t", &text);
        assert!(buffer.set_mode(mode));
        let mut editor = Editor::with_buffer(buffer);
        let id = editor.window().buffer();
        let all = Selection { cursor: text.len(), mark: Some(0), goal: None };
        editor.windows[0].selections = SelectionSet::from_parts(vec![all], 0).unwrap();
        region(&mut editor, CommentAct::Comment).unwrap();
        region(&mut editor, CommentAct::Uncomment).unwrap();
        proptest::prop_assert_eq!(self::text(&editor, id), text);
    }
}

/// Org's `#+` lines are keywords and blocks, not comments, so Org has no markers yet: a toggle
/// must not turn `#+begin_src` into `+begin_src` (ADR 0228).
#[test]
fn org_changes_nothing() {
    let (mut editor, id) = shown_in(Mode::Org, "[#+begin_src sh\n#+end_src|\n", true);
    assert_eq!(dwim(&mut editor), Err(CommentError::NoSyntax));
    assert_eq!(
        region(&mut editor, CommentAct::Comment),
        Err(CommentError::NoSyntax)
    );
    assert_eq!(text(&editor, id), "#+begin_src sh\n#+end_src\n");
}

/// ADR 0367: a component's lines take the markers of the part that holds them, at many cursors at
/// once too.
#[test]
fn a_vue_components_parts_comment_with_their_own_markers() {
    let all = "<script setup>\nl|et a\n</script>\n<template>\n  <p|/>\n</template>\n<style>\np| {}\n</style>\n";
    let (mut editor, id) = shown_in(Mode::Vue, all, false);
    editor.comment_line(1, LIMIT).unwrap();
    assert_eq!(
        text(&editor, id),
        "<script setup>\n// let a\n</script>\n<template>\n  <!-- <p/> -->\n</template>\n<style>\n/* p {} */\n</style>\n"
    );
    // A tag of the parts is the template's, and the comment that is there is found.
    let (mut editor, id) = shown_in(Mode::Vue, "<script>|\nlet a // b\n</script>\n", false);
    editor.comment_dwim(LIMIT).unwrap();
    assert_eq!(
        marked(&editor, id),
        "<script> <!-- | -->\nlet a // b\n</script>\n"
    );
    let (mut editor, id) = shown_in(Mode::Vue, "<script>\nlet| a // b\n</script>\n", false);
    editor.comment_dwim(LIMIT).unwrap();
    assert_eq!(marked(&editor, id), "<script>\nlet a // |b\n</script>\n");
    editor.comment_kill(1).unwrap();
    assert_eq!(text(&editor, id), "<script>\nlet a\n</script>\n");
}

/// ADR 0366: a line of HTML around PHP takes HTML's markers, and one that starts in PHP takes PHP's.
#[test]
fn a_php_files_html_comments_with_its_own_markers() {
    let all = "<p|></p>\n<?php\nf|();\n?>\n<b|/>\n";
    let (mut editor, id) = shown_in(Mode::Php, all, false);
    editor.comment_line(1, LIMIT).unwrap();
    assert_eq!(
        text(&editor, id),
        "<!-- <p></p> -->\n<?php\n// f();\n?>\n<!-- <b/> -->\n"
    );
    let commented = "<!-- <p|></p> -->\n<?php\n// f|();\n?>\n<!-- <b|/> -->\n";
    let (mut editor, id) = shown_in(Mode::Php, commented, false);
    editor.comment_line(1, LIMIT).unwrap();
    assert_eq!(text(&editor, id), all.replace('|', ""));
}

/// One after the code is in what the line ends in, so that it is a comment there.
#[test]
fn a_comment_after_php_is_php_s_and_one_after_its_end_is_html_s() {
    for (before, after) in [
        ("<?php|", "<?php // |"),
        ("<?php f();| ?>", "<?php f(); ?> <!-- | -->"),
        ("<?php\nf|();", "<?php\nf(); // |"),
        ("<?php\nf|(); ?>", "<?php\nf(); ?> <!-- | -->"),
        // The one that is there is gone to.
        ("<?php f|(); // a", "<?php f(); // |a"),
        ("<a href=\"//b\">|<?php", "<a href=\"//b\"><?php // |"),
    ] {
        let (mut editor, id) = shown_in(Mode::Php, before, false);
        editor.comment_dwim(LIMIT).unwrap();
        assert_eq!(marked(&editor, id), after, "{before}");
    }
    let (mut editor, id) = shown_in(Mode::Php, "<?php f|(); // a", false);
    editor.comment_kill(1).unwrap();
    assert_eq!(text(&editor, id), "<?php f();");
    // The `?>` is the page's, and stays.
    let (mut editor, id) = shown_in(Mode::Php, "<?php\nf|(); // a ?>", false);
    editor.comment_kill(1).unwrap();
    assert_eq!(text(&editor, id), "<?php\nf(); // a ?>");
}
