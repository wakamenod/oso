//! Tests of typing in pairs (ADR 0218): which openers bring their closer in which modes, the
//! closers typed over, `DEL` between a pair, wrapping a region, several cursors and undo.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::{BroughtClosers, MAX_BROUGHT_CLOSERS, follow_closers};
use crate::buffer::{Buffer, BufferId, Mode, Replacement};
use crate::editor::Editor;
use crate::motion::WalkBudget;
use crate::selection::{MarkActive, OffsetEdit, Selection, SelectionSet};
use crate::sexp::{self, Syntax, Table};

/// An editor showing `marked` in `mode`, with cursors at the `|` marks, which are taken out.
pub(super) fn editor_in(mode: Mode, marked: &str) -> (Editor, BufferId) {
    let text = marked.replace('|', "");
    let mut at = Vec::new();
    for (index, _) in marked.match_indices('|') {
        at.push(index - at.len());
    }
    let mut buffer = Buffer::from_text("t", &text);
    assert!(buffer.set_mode(mode));
    let mut editor = Editor::with_buffer(buffer);
    if at.is_empty() {
        at.push(0);
    }
    let parts = at.into_iter().map(Selection::at).collect();
    editor.windows[0].selections = SelectionSet::from_parts(parts, 0).unwrap();
    let id = editor.window().buffer();
    (editor, id)
}

/// The text with `|` where every cursor is.
pub(super) fn marked(editor: &Editor, id: BufferId) -> String {
    let mut text = editor.buffer(id).unwrap().text().to_string();
    let at: Vec<usize> = editor.windows[0]
        .selections
        .iter()
        .map(|s| s.cursor)
        .collect();
    for at in at.into_iter().rev() {
        text.insert(at, '|');
    }
    text
}

/// Types `typed` as the typing command does: in pairs where that changes anything, else in
/// place of each region shown, or at each cursor. Says whether pairing took it.
pub(super) fn typed(editor: &mut Editor, typed: char) -> bool {
    editor.begin_undo_group();
    editor.allow_undo_join();
    let paired = editor.type_paired(typed).unwrap();
    if !paired {
        let region = editor.window().selections.mark_active().is_active();
        let mut text = [0u8; 4];
        let text: &str = typed.encode_utf8(&mut text);
        let edits: Vec<_> = (editor.window().selections.iter())
            .map(|s| Replacement {
                range: if region {
                    s.range()
                } else {
                    s.cursor..s.cursor
                },
                text,
            })
            .collect();
        let id = editor.window().buffer();
        editor.apply_edits(id, &edits).unwrap();
    }
    editor.end_undo_group();
    paired
}

/// What typing each of `keys` in turn leaves of `marked` in `mode`.
pub(super) fn after(mode: Mode, marked_text: &str, keys: &str) -> String {
    let (mut editor, id) = editor_in(mode, marked_text);
    for key in keys.chars() {
        typed(&mut editor, key);
    }
    marked(&editor, id)
}

#[test]
fn brackets_bring_their_closers_but_not_before_a_word() {
    for (mode, before, keys, expected) in [
        (Mode::Rust, "|", "(", "(|)"),
        (Mode::Rust, "f|", "(", "f(|)"),
        (Mode::Rust, "|", "[{(", "[{(|)}]"),
        (Mode::Rust, "|x", "(", "(|x"),
        (Mode::Rust, "|_x", "[", "[|_x"),
        (Mode::Rust, "|日本", "{", "{|日本"),
        (Mode::Rust, "| x", "(", "(|) x"),
        (Mode::Rust, "|)", "(", "(|))"),
        // Escaped, it is a character of its own.
        (Mode::Fundamental, "\\|", "(", "\\(|"),
        (Mode::Markdown, "|", "[", "[|]"),
        (Mode::Composer, "|", "(", "(|)"),
        (Mode::GitCommit, "|", "{", "{|}"),
        (Mode::Latex, "|", "{", "{|}"),
    ] {
        assert_eq!(
            after(mode, before, keys),
            expected,
            "{mode:?} {before:?} {keys:?}"
        );
    }
}

#[test]
fn quotes_pair_as_each_mode_quotes() {
    for (mode, before, keys, expected) in [
        (Mode::Rust, "|", "\"", "\"|\""),
        // A lifetime or a character.
        (Mode::Rust, "&|", "'", "&'|"),
        (Mode::Rust, "|", "`", "`|"),
        // A raw or byte string's prefix.
        (Mode::Rust, "r|", "\"", "r\"|\""),
        (Mode::Ruby, "|", "'", "'|'"),
        (Mode::Ruby, "|", "`", "`|`"),
        (Mode::C, "|", "'", "'|'"),
        (Mode::C, "|", "`", "`|"),
        (Mode::Dart, "|", "'", "'|'"),
        (Mode::Dart, "|", "\"", "\"|\""),
        (Mode::Dart, "|", "`", "`|"),
        (Mode::Java, "|", "'", "'|'"),
        (Mode::Java, "|", "\"", "\"|\""),
        (Mode::Java, "|", "`", "`|"),
        (Mode::Kotlin, "|", "'", "'|'"),
        (Mode::Kotlin, "|", "\"", "\"|\""),
        (Mode::Kotlin, "|", "`", "`|"),
        (Mode::Cabal, "|", "\"", "\"|\""),
        (Mode::Cabal, "|", "'", "'|"),
        (Mode::Groovy, "|", "'", "'|'"),
        (Mode::Groovy, "|", "\"", "\"|\""),
        (Mode::Groovy, "|", "`", "`|"),
        (Mode::ObjectiveC, "|", "'", "'|'"),
        (Mode::ObjectiveC, "@|", "\"", "@\"|\""),
        (Mode::Xml, "<a |>", "'", "<a '|'>"),
        (Mode::Xml, "<a |>", "\"", "<a \"|\">"),
        (Mode::Xml, "|", "`", "`|"),
        (Mode::Vue, "<a |>", "\"", "<a \"|\">"),
        (Mode::Vue, "<template>\n|", "`", "<template>\n`|"),
        (Mode::Vue, "<style>\n|", "`", "<style>\n`|"),
        (Mode::Vue, "<script>\n|", "`", "<script>\n`|`"),
        (Mode::Php, "<?php $a = |", "'", "<?php $a = '|'"),
        (Mode::Php, "<?php $a = |", "`", "<?php $a = `|`"),
        (Mode::Php, "<?php a() ?> |", "`", "<?php a() ?> `|"),
        (
            Mode::Php,
            "<a href=|><?= $a ?></a>",
            "\"",
            "<a href=\"|\"><?= $a ?></a>",
        ),
        (Mode::Python, "|", "'", "'|'"),
        (Mode::Python, "|", "\"", "\"|\""),
        (Mode::Python, "|", "`", "`|"),
        (Mode::Makefile, "|", "'", "'|'"),
        (Mode::Dockerfile, "|", "\"", "\"|\""),
        (Mode::Just, "|", "`", "`|`"),
        (Mode::Sql, "|", "'", "'|'"),
        (Mode::Sql, "|", "`", "`|"),
        (Mode::Go, "|", "`", "`|`"),
        (Mode::Bash, "|", "`", "`|`"),
        (Mode::TypeScript, "|", "`", "`|`"),
        (Mode::Json, "|", "'", "'|"),
        // Prose: `'` is an apostrophe.
        (Mode::Markdown, "|", "'", "'|"),
        (Mode::Markdown, "|", "`", "`|`"),
        (Mode::Markdown, "|", "\"", "\"|\""),
        (Mode::Fundamental, "|", "\"", "\"|\""),
        (Mode::Fundamental, "|", "`", "`|"),
        // The messages read as Markdown pair it too, but a native session's answer does not.
        (Mode::GitCommit, "|", "`", "`|`"),
        (Mode::GitPrMessage, "|", "`", "`|`"),
        (Mode::ReviewMessage, "|", "`", "`|`"),
        (Mode::Composer, "|", "`", "`|`"),
        (Mode::Brief, "|", "`", "`|`"),
        (Mode::GitCommit, "see|", "`", "see`|"),
        (Mode::GitCommit, "|", "'", "'|"),
        (Mode::Answer, "|", "`", "`|"),
        (Mode::Composer, "|", "'", "'|"),
        (Mode::Latex, "|", "\"", "\"|"),
        // After a word's character, `'` and `` ` `` stay single.
        (Mode::Ruby, "don|", "'", "don'|"),
        (Mode::Markdown, "see|", "`", "see`|"),
        // Before one, no quote pairs.
        (Mode::Ruby, "|x", "\"", "\"|x"),
        // The third of `"""` and of a fence.
        (Mode::Rust, "|", "\"\"\"", "\"\"\"|"),
        (Mode::Markdown, "|", "```", "```|"),
    ] {
        assert_eq!(
            after(mode, before, keys),
            expected,
            "{mode:?} {before:?} {keys:?}"
        );
    }
}

/// A `'` is a letter of a word in dune's files (ADR 0378).
#[test]
fn quotes_pair_as_dune_quotes() {
    assert_eq!(after(Mode::Dune, "(a |)", "\""), "(a \"|\")");
    assert_eq!(after(Mode::Dune, "(a |)", "'"), "(a '|)");
}

/// A `'` may end a name or promote a constructor, and a function between backticks is an operator
/// (ADR 0375).
#[test]
fn quotes_pair_as_haskell_quotes() {
    for (before, keys, expected) in [
        ("|", "'", "'|"),
        ("f = |", "\"", "f = \"|\""),
        ("a |", "`", "a `|`"),
    ] {
        assert_eq!(after(Mode::Haskell, before, keys), expected, "{before:?}");
    }
}

/// In a Blade template (ADR 0372) its PHP pairs PHP's, whatever quotes are around it.
#[test]
fn quotes_pair_in_a_template_by_its_part() {
    for (mode, before, keys, expected) in [
        (Mode::Blade, "<a |>", "\"", "<a \"|\">"),
        (Mode::Blade, "{|}", "{", "{{|}}"),
        (Mode::Blade, "<p>\n|", "`", "<p>\n`|"),
        (Mode::Blade, "{{ | }}", "`", "{{ `|` }}"),
        (Mode::Blade, "<a b=\"{{ | }}\">", "'", "<a b=\"{{ '|' }}\">"),
    ] {
        assert_eq!(after(mode, before, keys), expected, "{before:?} {keys:?}");
    }
}

#[test]
fn quotes_stay_single_in_a_string_and_an_apostrophe_in_a_comment() {
    for (mode, before, keys, expected) in [
        // In a string, a quote ends it or is a character of it.
        (Mode::Rust, "let s = \"a |b\";", "\"", "let s = \"a \"|b\";"),
        (Mode::Ruby, "x = 'a | b'", "\"", "x = 'a \"| b'"),
        // Brackets pair in a string.
        (
            Mode::Rust,
            "let s = \"a | b\";",
            "(",
            "let s = \"a (|) b\";",
        ),
        // In a comment, `'` is prose but `"` quotes.
        (Mode::Ruby, "# say |", "'", "# say '|"),
        (Mode::Ruby, "# say |", "\"", "# say \"|\""),
        (Mode::Rust, "// see |", "\"", "// see \"|\""),
        (Mode::Rust, "// see |\n", "\"", "// see \"|\"\n"),
        // A string closed before the cursor does not hold it.
        (Mode::Ruby, "x = 'ab'|", "\"", "x = 'ab'\"|\""),
    ] {
        assert_eq!(
            after(mode, before, keys),
            expected,
            "{mode:?} {before:?} {keys:?}"
        );
    }
}

#[test]
fn a_closer_steps_over_the_one_its_opener_brought_only() {
    for (mode, before, keys, expected) in [
        (Mode::Rust, "|", "()", "()|"),
        (Mode::Rust, "|", "([])", "([])|"),
        (Mode::Rust, "|", "(a)", "(a)|"),
        (Mode::Rust, "|", "\"ab\"", "\"ab\"|"),
        (Mode::Ruby, "|", "''", "''|"),
        // One the person typed is not stepped over.
        (Mode::Rust, "|)", ")", ")|)"),
        (Mode::Rust, "a|\"", "\"", "a\"|\""),
        // Nor one past the next character.
        (Mode::Rust, "|", "(a", "(a|)"),
    ] {
        assert_eq!(
            after(mode, before, keys),
            expected,
            "{mode:?} {before:?} {keys:?}"
        );
    }
}

#[test]
fn a_closer_goes_with_its_edits_and_is_forgotten_when_taken_or_undone() {
    // It follows text typed before it.
    let (mut editor, id) = editor_in(Mode::Rust, "x|");
    typed(&mut editor, '(');
    editor.begin_undo_group();
    editor
        .apply_edits(
            id,
            &[Replacement {
                range: 0..0,
                text: "yy",
            }],
        )
        .unwrap();
    editor.end_undo_group();
    editor.windows[0].selections = SelectionSet::new(4);
    assert!(typed(&mut editor, ')'));
    assert_eq!(marked(&editor, id), "yyx()|");
    // Deleted and typed again by hand, it is the person's.
    let (mut editor, id) = editor_in(Mode::Rust, "|");
    typed(&mut editor, '(');
    editor.begin_undo_group();
    editor
        .apply_edits(
            id,
            &[Replacement {
                range: 1..2,
                text: ")",
            }],
        )
        .unwrap();
    editor.end_undo_group();
    editor.windows[0].selections = SelectionSet::new(1);
    typed(&mut editor, ')');
    assert_eq!(marked(&editor, id), "()|)");
    // An undo forgets it.
    let (mut editor, id) = editor_in(Mode::Rust, "|");
    typed(&mut editor, '(');
    typed(&mut editor, 'a');
    editor.undo().unwrap();
    editor.redo().unwrap();
    editor.windows[0].selections = SelectionSet::new(2);
    typed(&mut editor, ')');
    assert_eq!(marked(&editor, id), "(a)|)");
}

#[test]
fn closers_follow_edits_and_go_with_what_takes_them() {
    let edit = |start, old_len, new_len| OffsetEdit {
        start,
        old_len,
        new_len,
    };
    // Inserted at a closer, text goes before it; a closer deleted or replaced goes.
    let follow = |offsets: &[usize], edits: &[OffsetEdit]| {
        let mut offsets = offsets.to_vec();
        follow_closers(&mut offsets, edits);
        offsets
    };
    assert_eq!(follow(&[1, 5, 9], &[edit(1, 0, 2)]), [3, 7, 11]);
    assert_eq!(follow(&[1, 5, 9], &[edit(5, 1, 0)]), [1, 8]);
    assert_eq!(follow(&[1, 5, 9], &[edit(0, 1, 0), edit(4, 3, 1)]), [0, 6]);
    assert_eq!(follow(&[2], &[edit(3, 0, 4)]), [2]);
}

#[test]
fn closers_are_added_and_taken_in_one_merge_up_to_the_most_kept() {
    let mut closers = BroughtClosers::default();
    let (a, b) = (BufferId(1), BufferId(2));
    closers.add(a, &[3, 9]);
    closers.add(a, &[1, 5, 9, 12]);
    assert_eq!(closers.offsets, [1, 3, 5, 9, 12]);
    closers.take(a, &[0, 3, 9, 20]);
    assert_eq!(closers.offsets, [1, 5, 12]);
    closers.take(b, &[1]);
    assert_eq!(
        closers.offsets,
        [1, 5, 12],
        "another buffer's are not these"
    );
    closers.add(b, &[7]);
    assert_eq!(
        closers.offsets,
        [7],
        "another buffer's bringing forgets these"
    );
    let many: Vec<usize> = (0..MAX_BROUGHT_CLOSERS * 2).map(|n| n * 2).collect();
    closers.add(b, &many);
    assert_eq!(closers.offsets.len(), MAX_BROUGHT_CLOSERS);
    assert_eq!(closers.offsets[..4], [0, 2, 4, 6]);
}

#[test]
fn a_cursor_never_ends_inside_a_cluster() {
    // A mark after the closer joins it: stepping over it goes past the mark too.
    let (mut editor, id) = editor_in(Mode::Rust, "x |\u{301}");
    typed(&mut editor, '(');
    assert_eq!(marked(&editor, id), "x (|)\u{301}");
    typed(&mut editor, ')');
    assert_eq!(marked(&editor, id), "x ()\u{301}|");
    // A wrapped region before a mark.
    let (mut editor, id) = with_regions(Mode::Rust, "ab\u{301}", &[(0, 2)]);
    typed(&mut editor, '[');
    assert_eq!(marked(&editor, id), "[ab]\u{301}|");
}

#[test]
fn stepping_over_a_closer_hides_an_empty_region_as_typing_does() {
    let (mut editor, id) = editor_in(Mode::Rust, "|");
    typed(&mut editor, '(');
    let set = &mut editor.windows[0].selections;
    *set = SelectionSet::from_parts(
        vec![Selection {
            cursor: 1,
            mark: Some(1),
            goal: None,
        }],
        0,
    )
    .unwrap();
    set.set_mark_active(MarkActive::Active);
    assert!(typed(&mut editor, ')'));
    assert_eq!(marked(&editor, id), "()|");
    assert!(!editor.window().selections.mark_active().is_active());
}

#[test]
fn a_quote_at_many_cursors_on_long_lines_reads_within_the_keys_budget() {
    // No highlights: each cursor's line is lexed, a line past the lexer's longest is given up
    // on, and what either reads is charged, so the key stops at its share.
    let line = "x ".repeat(48 << 10);
    let text = format!("{line}\n").repeat(8);
    let (mut editor, _) = editor_in(Mode::Swift, &text);
    let width = line.len() + 1;
    let cursors: Vec<Selection> = (0..8)
        .flat_map(|row| (0..100).map(move |n| row * width + 1 + n * 2 * 400))
        .map(Selection::at)
        .collect();
    editor.windows[0].selections = SelectionSet::from_parts(cursors, 0).unwrap();
    let started = std::time::Instant::now();
    assert!(typed(&mut editor, '"'));
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    let long = "x".repeat(3 << 20);
    let (mut editor, _) = editor_in(Mode::Swift, &long);
    let cursors: Vec<Selection> = (0..100).map(|n| Selection::at(n * 30_000 + 1)).collect();
    editor.windows[0].selections = SelectionSet::from_parts(cursors, 0).unwrap();
    // A hundred cursors' seeks alone come to far less than the budget; their lines do not.
    let mut budget = WalkBudget::for_cursors(100);
    let display = editor.current().1.display();
    let syntax = Syntax::new(&display, None, Table::of(Mode::Swift));
    for n in 0..100 {
        sexp::literal_at(&syntax, n * 30_000 + 1, &mut budget);
    }
    assert!(
        budget.is_spent(),
        "a line past the lexer's longest is charged"
    );
}

#[test]
fn del_between_an_empty_pair_is_one_the_mode_pairs() {
    for (mode, text, at, pair) in [
        (Mode::Rust, "()", 1, true),
        (Mode::Rust, "[]", 1, true),
        (Mode::Rust, "{}", 1, true),
        (Mode::Rust, "\"\"", 1, true),
        (Mode::Rust, "''", 1, false),
        (Mode::Ruby, "''", 1, true),
        (Mode::Markdown, "``", 1, true),
        (Mode::Rust, "(]", 1, false),
        (Mode::Rust, "(a)", 1, false),
        (Mode::Rust, "()", 0, false),
        (Mode::Rust, "()", 2, false),
        (Mode::Directory, "()", 1, false),
    ] {
        let (editor, _) = editor_in(mode, text);
        let whole = pair.then(|| at - 1..at + 1);
        assert_eq!(editor.empty_pair_at(at), whole, "{mode:?} {text:?} {at}");
    }
    let (mut editor, _) = editor_in(Mode::Rust, "()");
    editor.set_electric_pair(false);
    assert_eq!(editor.empty_pair_at(1), None);
}

/// An editor showing `text` in `mode`, each of `regions` (mark, cursor) a selection, shown.
fn with_regions(mode: Mode, text: &str, regions: &[(usize, usize)]) -> (Editor, BufferId) {
    let (mut editor, id) = editor_in(mode, text);
    let parts = (regions.iter())
        .map(|&(mark, cursor)| Selection {
            cursor,
            mark: Some(mark),
            goal: None,
        })
        .collect();
    let set = &mut editor.windows[0].selections;
    *set = SelectionSet::from_parts(parts, 0).unwrap();
    set.set_mark_active(MarkActive::Active);
    (editor, id)
}

#[test]
fn an_opener_wraps_each_region_and_its_cursor_keeps_its_end() {
    // The cursor at the end goes after the closer; at the start, after the opener.
    let (mut editor, id) = with_regions(Mode::Rust, "ab cd", &[(0, 2)]);
    assert!(typed(&mut editor, '('));
    assert_eq!(marked(&editor, id), "(ab)| cd");
    assert!(!editor.window().selections.mark_active().is_active());
    let (mut editor, id) = with_regions(Mode::Rust, "ab cd", &[(2, 0)]);
    typed(&mut editor, '"');
    assert_eq!(marked(&editor, id), "\"|ab\" cd");
    // Each cursor's region, as `C-x SPC`'s and `C->`'s are.
    let (mut editor, id) = with_regions(Mode::Markdown, "ab\ncd\n", &[(0, 2), (3, 5)]);
    typed(&mut editor, '`');
    assert_eq!(marked(&editor, id), "`ab`|\n`cd`|\n");
    // A quote the mode does not pair, and a closer, replace the region as typing does.
    let (mut editor, id) = with_regions(Mode::Rust, "ab", &[(0, 2)]);
    assert!(!typed(&mut editor, '\''));
    assert_eq!(marked(&editor, id), "'|");
    let (mut editor, id) = with_regions(Mode::Rust, "ab", &[(0, 2)]);
    assert!(!typed(&mut editor, ')'));
    assert_eq!(marked(&editor, id), ")|");
    // An empty region is none.
    let (mut editor, id) = with_regions(Mode::Rust, "a b", &[(1, 1)]);
    typed(&mut editor, '[');
    assert_eq!(marked(&editor, id), "a[|] b");
}

#[test]
fn each_cursor_decides_for_itself_in_one_edit_and_one_undo_step() {
    let (mut editor, id) = editor_in(Mode::Rust, "|\n|\n|x\n");
    typed(&mut editor, '(');
    assert_eq!(marked(&editor, id), "(|)\n(|)\n(|x\n");
    // One steps over its closer, one has none to step over, and one has another's.
    let (mut editor, id) = editor_in(Mode::Rust, "|\n|\n");
    typed(&mut editor, '(');
    editor.windows[0].selections = SelectionSet::from_parts(
        vec![Selection::at(1), Selection::at(4), Selection::at(6)],
        0,
    )
    .unwrap();
    let revision = editor.buffer(id).unwrap().revision();
    // Apart from the typing before, so that one undo shows what this key did.
    editor.begin_undo_group();
    editor.keep_undo_step_apart();
    assert!(editor.type_paired(')').unwrap());
    editor.end_undo_group();
    assert_eq!(marked(&editor, id), "()|\n()|\n)|");
    assert_eq!(editor.buffer(id).unwrap().revision(), revision + 1);
    editor.undo().unwrap();
    assert_eq!(editor.buffer(id).unwrap().text().to_string(), "()\n()\n");
}

#[test]
fn a_typed_pair_undoes_with_the_typing_around_it() {
    let (mut editor, id) = editor_in(Mode::Rust, "|");
    for key in "f(a".chars() {
        typed(&mut editor, key);
    }
    assert_eq!(marked(&editor, id), "f(a|)");
    editor.undo().unwrap();
    assert_eq!(marked(&editor, id), "|");
}

#[test]
fn nothing_pairs_where_typing_is_not_the_persons_or_the_mode_is_off() {
    for mode in [
        Mode::Terminal,
        Mode::Sessions,
        Mode::GitStatus,
        Mode::NativeSession,
        Mode::PageText,
    ] {
        assert_eq!(super::quotes(mode), None, "{mode:?}");
    }
    let (mut editor, _) = editor_in(Mode::Directory, "|");
    assert!(!editor.type_paired('(').unwrap());
    let (mut editor, _) = editor_in(Mode::Rust, "|");
    editor.set_electric_pair(false);
    assert!(!editor.type_paired('(').unwrap());
    // Letters are typing as ever.
    let (mut editor, _) = editor_in(Mode::Rust, "|");
    assert!(!editor.type_paired('a').unwrap());
}

#[test]
fn ret_between_the_brackets_typed_opens_a_line() {
    let (mut editor, id) = editor_in(Mode::Rust, "fn f() |");
    typed(&mut editor, '{');
    editor.begin_undo_group();
    assert_eq!(editor.newline("\n", 1, true, 16 << 20), Ok(true));
    editor.end_undo_group();
    assert_eq!(marked(&editor, id), "fn f() {\n    |\n}");
}

/// ADR 0367: finding the part of each of many cursors in one long script takes next to nothing from
/// the key's budget: as many pair as in a file of JavaScript.
#[test]
fn a_quote_at_many_cursors_in_a_long_vue_script_pairs_as_in_javascript() {
    let line = format!("{}(|)\n", "f".repeat(200));
    let paired = |mode, before: &str, lines: usize| {
        let (mut editor, id) = editor_in(mode, &format!("{before}{}", line.repeat(lines)));
        assert!(typed(&mut editor, '`'));
        let text = editor.buffer(id).unwrap().text().to_string();
        text.matches("(``)").count()
    };
    assert_eq!(paired(Mode::JavaScript, "", 900), 900);
    assert_eq!(paired(Mode::Vue, "<script>\n", 900), 900);
}

/// In the code of a literate file as in Haskell, and not in its prose (ADR 0375).
#[test]
fn a_backtick_pairs_in_the_code_of_a_literate_file() {
    let literate = |before| after(Mode::LiterateHaskell, before, "`");
    assert_eq!(literate("> a = b |"), "> a = b `|`");
    assert_eq!(literate("a |"), "a `|");
}
