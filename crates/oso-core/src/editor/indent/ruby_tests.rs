//! Tests of the keys in Ruby (ADR 0215): `TAB` and `indent-region` by its rules, `RET`
//! reindenting a line it leaves that starts with `end` or a middle word, `RET` between
//! brackets, typed closers, and the mode's default indentation; and the `end` `RET` adds
//! after a line that opens a block (ADR 0217).
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret, two};
use super::tests::{LIMIT, command, marked};
use crate::buffer::{BufferId, Mode};
use crate::editor::Editor;
use crate::selection::{Selection, SelectionSet};

/// An editor showing `text` in Ruby at two spaces, with all of it as the region.
fn whole(text: &str) -> (Editor, BufferId) {
    let (mut editor, id) = editor_with(Mode::Ruby, two(), &format!("|{text}"));
    let all = Selection {
        cursor: text.len(),
        mark: Some(0),
        goal: None,
    };
    editor.windows[0].selections = SelectionSet::from_parts(vec![all], 0).unwrap();
    (editor, id)
}

fn text(editor: &Editor, id: BufferId) -> String {
    editor.buffer(id).unwrap().text().to_string()
}

#[test]
fn tab_and_indent_region_reindent_ruby() {
    let (mut editor, id) = editor_with(Mode::Ruby, two(), "def f\n|x\nend\n");
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), "def f\n  |x\nend\n");
    let flat = "class A\ndef f(a,\nb)\nif a\nb\nelse\nc\nend\nend\nend\n";
    let (mut editor, id) = whole(flat);
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        text(&editor, id),
        "class A\n  def f(a,\n        b)\n    if a\n      b\n    else\n      c\n    end\n  end\nend\n"
    );
}

#[test]
fn ret_reindents_a_line_it_leaves_that_starts_with_a_closing_word() {
    let cases = [
        ("def f\n  x\n  end|", "def f\n  x\nend\n|"),
        ("if a\n  b\n  else|", "if a\n  b\nelse\n  |"),
        (
            "case a\n  when 1\n    b\n    when 2|",
            "case a\n  when 1\n    b\nwhen 2\n  |",
        ),
        // A chain's call after the cursor goes on from the statement the `end` closes.
        (
            "x.each do\n  y\n  end|.size",
            "x.each do\n  y\nend\n  |.size",
        ),
        // A line already in place, and one whose closing word the cursor splits, stay.
        ("def f\n  x\nend|", "def f\n  x\nend\n|"),
        ("def f\n  x\n  en|d", "def f\n  x\n  en\n  |d"),
        ("def f\n  x\n  ending|", "def f\n  x\n  ending\n  |"),
    ];
    for (before, after) in cases {
        let (mut editor, id) = editor_with(Mode::Ruby, two(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    // At two cursors, in one undo step.
    let before = "def f\n  if a\n    b\n    end|\n  end|";
    let (mut editor, id) = editor_with(Mode::Ruby, two(), before);
    ret(&mut editor);
    assert_eq!(
        marked(&editor, id),
        "def f\n  if a\n    b\n  end\n  |\nend\n|"
    );
    command(&mut editor, Editor::undo).unwrap();
    assert_eq!(text(&editor, id), before.replace('|', ""));
}

#[test]
fn ret_leaves_a_closing_word_alone_where_the_rules_keep_the_line() {
    // In a heredoc's body, and with `electric-indent-mode` off.
    let before = "x = <<~EOS\n    end|\nEOS\n";
    let (mut editor, id) = editor_with(Mode::Ruby, two(), before);
    ret(&mut editor);
    assert_eq!(marked(&editor, id), "x = <<~EOS\n    end\n|\nEOS\n");
    let (mut editor, id) = editor_with(Mode::Ruby, two(), "def f\n  x\n  end|");
    let done = command(&mut editor, |editor| editor.newline("\n", 1, false, LIMIT));
    assert_eq!(done, Ok(true));
    assert_eq!(marked(&editor, id), "def f\n  x\n  end\n|");
    // Nor in another mode.
    let (mut editor, id) = editor_with(Mode::Swift, two(), "  end|");
    ret(&mut editor);
    assert_eq!(marked(&editor, id), "  end\n  |");
}

#[test]
fn ret_between_brackets_and_typed_closers_in_ruby() {
    for (before, after) in [
        ("x = {|}", "x = {\n  |\n}"),
        ("foo(|)", "foo(\n  |\n)"),
        ("a = [|]", "a = [\n  |\n]"),
        ("a.each {|}", "a.each {\n  |\n}"),
    ] {
        let (mut editor, id) = editor_with(Mode::Ruby, two(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    let (mut editor, id) = editor_with(Mode::Ruby, two(), "x = [\n  1,\n    ]|");
    command(&mut editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(marked(&editor, id), "x = [\n  1,\n]|");
}

#[test]
fn ruby_indents_by_two_spaces_by_default() {
    let (editor, _) = editor_with(Mode::Ruby, two(), "|");
    assert_eq!(editor.mode_indent(Mode::Ruby), two());
}

/// What `RET` could insert counts the line it leaves, which its reindenting may indent as
/// deep as a new line, and the `end` it may add (ADR 0217): a limit that covers only the new
/// lines refuses it, changing nothing.
#[test]
fn ret_s_limit_counts_the_line_it_leaves() {
    use crate::indent::MAX_COLUMN;
    let new_lines = 2 * (1 + MAX_COLUMN) + 1 + "end".len();
    let (mut editor, id) = editor_with(Mode::Ruby, two(), "if a\n  b\n  end|");
    let done = command(&mut editor, |editor| {
        editor.newline("\n", 1, true, new_lines)
    });
    assert_eq!(done, Ok(false));
    assert_eq!(marked(&editor, id), "if a\n  b\n  end|");
    let done = command(&mut editor, |editor| {
        editor.newline("\n", 1, true, new_lines + MAX_COLUMN)
    });
    assert_eq!(done, Ok(true));
    assert_eq!(marked(&editor, id), "if a\n  b\nend\n|");
}

/// `RET` in Ruby at two spaces at each `^` of `before`, which may hold Ruby's `|`: the text
/// after, with `^` where each cursor is.
fn ret_at(before: &str) -> String {
    use crate::editor::edit_tests::{cursors, set_at};
    let mut at = Vec::new();
    for (index, _) in before.match_indices('^') {
        at.push(index - at.len());
    }
    let mut buffer = crate::buffer::Buffer::from_text("t", &before.replace('^', ""));
    assert!(buffer.set_mode(Mode::Ruby));
    buffer.set_indent_settings(two());
    let mut editor = Editor::with_buffer(buffer);
    editor.windows[0].selections = set_at(&at);
    let id = editor.window().buffer();
    ret(&mut editor);
    let mut after = text(&editor, id);
    for at in cursors(&editor.windows[0]).into_iter().rev() {
        after.insert(at, '^');
    }
    after
}

#[test]
fn ret_adds_end_after_a_line_that_opens_a_block() {
    let cases = [
        ("def f^", "def f\n  ^\nend"),
        ("class A^\n", "class A\n  ^\nend\n"),
        ("module M^", "module M\n  ^\nend"),
        ("if a^", "if a\n  ^\nend"),
        ("unless a^", "unless a\n  ^\nend"),
        ("while a^", "while a\n  ^\nend"),
        ("until a^", "until a\n  ^\nend"),
        ("for x in xs^", "for x in xs\n  ^\nend"),
        // The body until a `when` is typed, which `RET` then reindents.
        ("case a^", "case a\n  ^\nend"),
        ("begin^", "begin\n  ^\nend"),
        ("xs.each do |x|^", "xs.each do |x|\n  ^\nend"),
        ("f = lambda do^", "f = lambda do\n  ^\nend"),
        ("f = ->(x) do^", "f = ->(x) do\n  ^\nend"),
        ("if a then^", "if a then\n  ^\nend"),
        ("while a do^", "while a do\n  ^\nend"),
        ("private def f(x)^", "private def f(x)\n  ^\nend"),
        ("class << self^", "class << self\n  ^\nend"),
        // A block written as a value closes at its keyword, as the rules indent its `end`.
        ("x = if a^", "x = if a\n      ^\n    end"),
        // A comment after the opener, and spaces after the cursor.
        ("if a # b^", "if a # b\n  ^\nend"),
        ("def f^   ", "def f\n  ^\nend"),
        // Inside a method, at the method's body.
        (
            "def f\n  if a^\n  b\nend",
            "def f\n  if a\n    ^\n  end\n  b\nend",
        ),
        // An `end` further left belongs to the block around it.
        (
            "def f\n  xs.each do |x|^\nend",
            "def f\n  xs.each do |x|\n    ^\n  end\nend",
        ),
        (
            "class A\n  def f^\n  def g\n    1\n  end\nend",
            "class A\n  def f\n    ^\n  end\n  def g\n    1\n  end\nend",
        ),
    ];
    for (before, after) in cases {
        assert_eq!(ret_at(before), after, "{before:?}");
    }
}

#[test]
fn ret_adds_no_end_where_the_block_has_one_or_none_opens() {
    let cases = [
        // The block's own `end`, at its line's indentation or deeper, or at its value's.
        ("if a^\n  b\nend", "if a\n  ^\n  b\nend"),
        ("if a^\nend", "if a\n  ^\nend"),
        ("if a^\nb\nend", "if a\n  ^\nb\nend"),
        (
            "def f\n  if a^\n    end\nend",
            "def f\n  if a\n    ^\n    end\nend",
        ),
        ("x = if a^\n  b\nend", "x = if a\n      ^\n  b\nend"),
        (
            "if a^\n  b\nelse\n  c\nend",
            "if a\n  ^\n  b\nelse\n  c\nend",
        ),
        ("if a^\n  b; end", "if a\n  ^\n  b; end"),
        (
            "xs.each do |x|^\n  y\nend.size",
            "xs.each do |x|\n  ^\n  y\nend.size",
        ),
        // Modifiers, one-liners and endless methods open nothing.
        ("x if a^", "x if a\n^"),
        ("return unless a^", "return unless a\n^"),
        ("x while a^", "x while a\n^"),
        ("if a then b end^", "if a then b end\n^"),
        ("def f = 1^", "def f = 1\n^"),
        ("def f(x) = x^", "def f(x) = x\n^"),
        ("xs.each { |x|^", "xs.each { |x|\n  ^"),
        // Strings, comments, symbols, method names, regular expressions and heredocs.
        ("x = \"if a^", "x = \"if a\n^"),
        ("# if a^", "# if a\n^"),
        ("x = :if^", "x = :if\n^"),
        ("x.class^", "x.class\n^"),
        ("x = /if a^", "x = /if a\n^"),
        ("x = <<~A\n  if a^\nA", "x = <<~A\n  if a\n^\nA"),
        ("foo(<<~A) do^\nA", "foo(<<~A) do\n^\nA"),
        ("=begin\nif a^\n=end", "=begin\nif a\n^\n=end"),
        // A bracket opened after the block, and a cursor before the line's end.
        ("if f(^", "if f(\n     ^"),
        ("if a^ b", "if a\n  ^b"),
        ("if a^b", "if a\n  ^b"),
    ];
    for (before, after) in cases {
        assert_eq!(ret_at(before), after, "{before:?}");
    }
    // An opener more than 4 KiB before the cursor is not looked for; within them it is.
    let far = format!("if {}", "a".repeat(5000));
    assert_eq!(ret_at(&format!("{far}^")), format!("{far}\n  ^"));
    let near = format!("if {}", "a".repeat(4000));
    assert_eq!(ret_at(&format!("{near}^")), format!("{near}\n  ^\nend"));
    // Nor with `electric-indent-mode` off, nor in another mode.
    let (mut editor, id) = editor_with(Mode::Ruby, two(), "def f|");
    let done = command(&mut editor, |editor| editor.newline("\n", 1, false, LIMIT));
    assert_eq!(done, Ok(true));
    assert_eq!(marked(&editor, id), "def f\n|");
    let (mut editor, id) = editor_with(Mode::Bash, two(), "if a|");
    ret(&mut editor);
    assert_eq!(marked(&editor, id), "if a\n  |");
}

#[test]
fn ret_adds_end_at_each_cursor_on_its_own_in_one_undo_step() {
    let before = "def f^\n\ndef g\n  if a^\n    b\n  end\nend\nwhile c^";
    assert_eq!(
        ret_at(before),
        "def f\n  ^\nend\n\ndef g\n  if a\n    ^\n    b\n  end\nend\nwhile c\n  ^\nend"
    );
    let before = before.replace('^', "|");
    let (mut editor, id) = editor_with(Mode::Ruby, two(), &before);
    ret(&mut editor);
    command(&mut editor, Editor::undo).unwrap();
    assert_eq!(text(&editor, id), before.replace('|', ""));
    // `C-u 2 RET` puts the `end` after the last new line, and a tab-indented buffer gets tabs.
    let (mut editor, id) = editor_with(Mode::Ruby, two(), "def f|");
    let done = command(&mut editor, |editor| editor.newline("\n", 2, true, LIMIT));
    assert_eq!(done, Ok(true));
    assert_eq!(marked(&editor, id), "def f\n\n  |\nend");
    let tabs = crate::indent::Settings::new(8, crate::indent::Style::Tabs, 8).unwrap();
    let (mut editor, id) = editor_with(Mode::Ruby, tabs, "class A\n\tdef f|\nend");
    ret(&mut editor);
    assert_eq!(marked(&editor, id), "class A\n\tdef f\n\t\t|\n\tend\nend");
}

/// An `end` past what one cursor reads on for counts as there: `RET` adds none. Short of it,
/// a body with no `end` gets one before it, as endwise does.
#[test]
fn ret_adds_no_end_past_what_it_reads_on_for() {
    use crate::indent::ruby_ends_scan_read as SCAN_READ;
    let body = "  x\n".repeat(SCAN_READ / 4 + 1);
    assert_eq!(
        ret_at(&format!("class A^\n{body}")),
        format!("class A\n  ^\n{body}")
    );
    let short = "  x\n".repeat(16);
    assert_eq!(
        ret_at(&format!("class A^\n{short}")),
        format!("class A\n  ^\nend\n{short}")
    );
}

proptest::proptest! {
    /// `RET` over random Ruby never panics, keeps its cursors in the text, and one undo puts
    /// the text back, its `end`s and all.
    #[test]
    fn ret_over_random_ruby_keeps_cursors_in_the_text_and_undoes_in_one_step(
        pieces in proptest::collection::vec(
            proptest::sample::select(&[
                "def f", "if a", "while a", "x if a", "end", " do", " |x|", "{", "}", "(", ")",
                "\"", "#", "<<~A", "A", "=begin", "=end", " ", "  ", "\t", "\n", "x", ";", "/",
                " then", "=",
            ][..]),
            0..80,
        ),
        at in proptest::collection::vec(0..400usize, 1..6),
    ) {
        use crate::editor::edit_tests::{cursors, set_at};
        let before: String = pieces.concat();
        let mut at: Vec<usize> = at.into_iter().map(|at| at.min(before.len())).collect();
        at.sort_unstable();
        at.dedup();
        let mut buffer = crate::buffer::Buffer::from_text("t", &before);
        proptest::prop_assert!(buffer.set_mode(Mode::Ruby));
        buffer.set_indent_settings(two());
        let mut editor = Editor::with_buffer(buffer);
        editor.windows[0].selections = set_at(&at);
        let id = editor.window().buffer();
        let done = command(&mut editor, |editor| editor.newline("\n", 1, true, LIMIT));
        proptest::prop_assert_eq!(done, Ok(true));
        let len = editor.buffer(id).unwrap().text().len();
        for cursor in cursors(&editor.windows[0]) {
            proptest::prop_assert!(cursor <= len);
        }
        command(&mut editor, Editor::undo).unwrap();
        proptest::prop_assert_eq!(text(&editor, id), before);
    }
}
