//! Tests of the keys and of a save in a Perl file (ADR 0391, step 2): `TAB`, `RET` and typed closers, and that a save moves
//! no line of a heredoc, and nothing the second time.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret};
use super::tests::{command, marked};
use crate::buffer::Mode;
use crate::editor::trim_tests::{edit, put_cursor, save, stamp, text, visiting};
use crate::editor::{Editor, IndentOnSave, TrimOnSave};

#[test]
fn tab_ret_and_a_typed_closer() {
    let indent = Mode::Perl.default_indent();
    for (before, after) in [
        ("sub a {|}", "sub a {\n    |\n}"),
        ("my %a = (|)", "my %a = (\n    |\n)"),
        ("foo($a,\n  $b,|", "foo($a,\n  $b,\n  |"),
        ("print <<A;\n  b|", "print <<A;\n  b\n  |"),
    ] {
        let (mut editor, id) = editor_with(Mode::Perl, indent, before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    let (mut editor, id) = editor_with(Mode::Perl, indent, "sub a {\n|b();\n}");
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), "sub a {\n    |b();\n}");
    let (mut editor, id) = editor_with(Mode::Perl, indent, "sub a {\n    b();\n    }|");
    command(&mut editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(marked(&editor, id), "sub a {\n    b();\n}|");
}

#[test]
fn a_save_moves_code_and_no_text() {
    let text_of = |lead: &str| {
        format!(
            "sub a {{\n{lead}print <<A . <<'B';\n  {{\n      b\nA\n sub c {{\nB\n{lead}my @d = qw(\n  e\n f);\n#   g();\n}}\n\n=head1 H\n\n  i {{\n\n=cut\n\n1;\n__END__\n  j\n"
        )
    };
    let mut editor = visiting("a.pl", &text_of("  "));
    editor.set_trim_whitespace(TrimOnSave::Off);
    editor.set_indent_on_save(IndentOnSave::All);
    put_cursor(&mut editor, 0);
    for times in 1..4 {
        edit(&mut editor, 0..0, "# k\n");
        save(&mut editor).unwrap();
        let id = editor.window().buffer();
        editor.save_finished(id, editor.current().1.content_id(), stamp());
        assert_eq!(
            text(&editor),
            format!("{}{}", "# k\n".repeat(times), text_of("    "))
        );
    }
}
