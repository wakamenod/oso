//! Tests of the keys and of a save in a C# file (ADR 0390, step 3): `TAB`, `RET` and typed closers, and that a save moves no
//! line of a string, and nothing the second time.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret};
use super::tests::{command, marked};
use crate::buffer::Mode;
use crate::editor::trim_tests::{edit, put_cursor, save, stamp, text, visiting};
use crate::editor::{Editor, IndentOnSave, TrimOnSave};

#[test]
fn tab_ret_and_a_typed_closer() {
    let indent = Mode::CSharp.default_indent();
    for (before, after) in [
        ("class A {|}", "class A {\n    |\n}"),
        ("class A\n{|}", "class A\n{\n    |\n}"),
        (
            "class A\n{\n    void B()|",
            "class A\n{\n    void B()\n        |",
        ),
        ("F(a,\n  b,|", "F(a,\n  b,\n  |"),
        ("var a = \"\"\"\n  b|", "var a = \"\"\"\n  b\n  |"),
    ] {
        let (mut editor, id) = editor_with(Mode::CSharp, indent, before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    let (mut editor, id) = editor_with(Mode::CSharp, indent, "class A\n{\n|int b;\n}");
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), "class A\n{\n    |int b;\n}");
    let (mut editor, id) = editor_with(Mode::CSharp, indent, "class A\n{\n    int b;\n    }|");
    command(&mut editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(marked(&editor, id), "class A\n{\n    int b;\n}|");
}

/// As new lines, so that none keeps the distance `RET` gave it; the other lines of a statement do.
#[test]
fn a_typed_opener_goes_under_what_it_belongs_to() {
    let indent = Mode::CSharp.default_indent();
    // The `{` of its own line, alone and as pairs bring it, comes back under its statement.
    for (before, after) in [
        (
            "class A\n{\n    void B()\n        {|",
            "class A\n{\n    void B()\n    {|",
        ),
        (
            "class A\n{\n    void B()\n        {|}\n}",
            "class A\n{\n    void B()\n    {|}\n}",
        ),
        ("if (a)\n    {|}", "if (a)\n{|}"),
        ("var a = new B\n    {|}", "var a = new B\n{|}"),
        ("F(a =>\n    {|}", "F(a =>\n{|}"),
        ("F(a => {|})", "F(a => {|})"),
        // An initializer's in an argument, one in an initializer, a `switch` expression's and a property pattern's.
        ("F(1,\n  new B\n      {|}", "F(1,\n  new B\n  {|}"),
        ("var a = new B\n{\n{|}", "var a = new B\n{\n    {|}"),
        ("    return a switch\n  {|}", "    return a switch\n    {|}"),
        ("    if (a is\n            {|}", "    if (a is\n    {|}"),
        // Text stays: in strings over lines and in a comment.
        ("var a = @\"\n   {|", "var a = @\"\n   {|"),
        ("var a = \"\"\"\n   {|", "var a = \"\"\"\n   {|"),
        (
            "class A\n{\n    /* b\n         {|",
            "class A\n{\n    /* b\n         {|",
        ),
        ("class A\n{\n  // {|", "class A\n{\n  // {|"),
    ] {
        let (mut editor, id) = editor_with(Mode::CSharp, indent, before);
        command(&mut editor, Editor::indent_typed_opener).unwrap();
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
}

#[test]
fn a_save_moves_code_and_no_text() {
    let text_of = |lead: &str| {
        format!(
            "class A\n{{\n{lead}string b = @\"\n  {{\n c\";\n#if D\n{lead}int e;\n#else\n{lead}int f;\n#endif\n{lead}string g = \"\"\"\n   h {{\n  \"\"\";\n}}\n"
        )
    };
    let mut editor = visiting("a.cs", &text_of("  "));
    editor.set_trim_whitespace(TrimOnSave::Off);
    editor.set_indent_on_save(IndentOnSave::All);
    put_cursor(&mut editor, 0);
    for times in 1..4 {
        edit(&mut editor, 0..0, "// k\n");
        save(&mut editor).unwrap();
        let id = editor.window().buffer();
        editor.save_finished(id, editor.current().1.content_id(), stamp());
        assert_eq!(
            text(&editor),
            format!("{}{}", "// k\n".repeat(times), text_of("    "))
        );
    }
}
