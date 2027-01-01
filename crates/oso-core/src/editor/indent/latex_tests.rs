//! Tests of the keys and of a save in a LaTeX file (ADR 0389, step 2): `TAB`, `RET` and an `\end`, which files a save
//! reindents, and that one save after another moves nothing.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret};
use super::tests::{command, marked};
use crate::buffer::Mode;
use crate::editor::trim_tests::{edit, put_cursor, save, stamp, text, visiting};
use crate::editor::{Editor, IndentOnSave, TrimOnSave};

/// Flush and indented environments, a drawing, text as it stands, math, a list and `document`, by nobody's one rule.
const MIXED: &str = "\\documentclass{a}\n\\begin{document}\n\\section{A}\n   Text\n\\begin{figure}\n\\centering\n\\begin{tabular}{l}\n     a \\\\\n         b\n\\end{tabular}\n\\end{figure}\n\\begin{quote}\n      \\draw (0,0)\n          -- (1,1);\n\\begin{verbatim}\n c\n      d\n  \\end{verbatim}\n\\begin{align}\n e &= f \\\\\n    &= g\n   \\end{align}\n\\end{quote}\n\\begin{itemize}\n % h\n    \\item i\n      j\n\\item k\n\\end{itemize}\n\\end{document}\n";
/// The same after one save.
const SAVED: &str = "\\documentclass{a}\n\\begin{document}\n\\section{A}\n   Text\n\\begin{figure}\n\\centering\n\\begin{tabular}{l}\n  a \\\\\n      b\n\\end{tabular}\n\\end{figure}\n\\begin{quote}\n  \\draw (0,0)\n      -- (1,1);\n  \\begin{verbatim}\n c\n      d\n  \\end{verbatim}\n  \\begin{align}\n e &= f \\\\\n    &= g\n  \\end{align}\n\\end{quote}\n\\begin{itemize}\n % h\n  \\item i\n    j\n  \\item k\n\\end{itemize}\n\\end{document}\n";

fn visiting_with(name: &str, content: &str, on_save: IndentOnSave) -> Editor {
    let mut editor = visiting(name, content);
    editor.set_trim_whitespace(TrimOnSave::Off);
    editor.set_indent_on_save(on_save);
    put_cursor(&mut editor, 0);
    editor
}

/// Saves `editor`, edited first, and reports the save done.
fn saved(editor: &mut Editor) -> String {
    edit(editor, 0..0, "% x\n");
    save(editor).unwrap();
    let id = editor.window().buffer();
    editor.save_finished(id, editor.current().1.content_id(), stamp());
    text(editor)
}

#[test]
fn a_save_reindents_documents_and_one_after_it_moves_nothing() {
    for name in ["paper.tex", "a.ltx"] {
        let mut editor = visiting_with(name, MIXED, IndentOnSave::All);
        assert_eq!(saved(&mut editor), format!("% x\n{SAVED}"), "{name}");
        for times in 2..5 {
            let comments = "% x\n".repeat(times);
            assert_eq!(saved(&mut editor), format!("{comments}{SAVED}"), "{name}");
        }
    }
}

/// Packages and classes are program code laid out by hand (the author, 2027-01-01).
#[test]
fn a_save_leaves_packages_and_classes_alone_and_tab_does_not() {
    for name in ["a.sty", "a.cls", "a.STY"] {
        for on_save in [IndentOnSave::All, IndentOnSave::Edited] {
            let mut editor = visiting_with(name, MIXED, on_save);
            assert_eq!(editor.current().1.mode(), Mode::Latex, "{name}");
            assert_eq!(saved(&mut editor), format!("% x\n{MIXED}"), "{name}");
        }
        let mut editor = visiting_with(name, "\\begin{a}\nb\n c\n", IndentOnSave::All);
        put_cursor(&mut editor, "\\begin{a}\n".len());
        edit(&mut editor, 10..10, " ");
        put_cursor(&mut editor, 11);
        command(&mut editor, Editor::indent_for_tab).unwrap();
        assert_eq!(text(&editor), "\\begin{a}\n  b\n c\n", "{name}");
    }
}

#[test]
fn with_true_a_save_reindents_only_the_lines_edited() {
    let mut editor = visiting_with("paper.tex", MIXED, IndentOnSave::Edited);
    let at = MIXED.find("\\item k").unwrap();
    edit(&mut editor, at..at, " ");
    save(&mut editor).unwrap();
    assert_eq!(text(&editor), MIXED.replace("\n\\item k", "\n  \\item k"));
}

#[test]
fn tab_ret_and_a_typed_end_follow_the_rules() {
    for (before, after) in [
        ("\\begin{a}|", "\\begin{a}\n  |"),
        ("\\begin{document}|", "\\begin{document}\n|"),
        ("\\begin{a}\nb|", "\\begin{a}\nb\n|"),
        ("\\emph{|}", "\\emph{\n  |\n}"),
        // `RET` after an `\end` puts its line where it belongs too.
        (
            "\\begin{a}\n  b\n  \\end{a}|",
            "\\begin{a}\n  b\n\\end{a}\n|",
        ),
        ("  \\begin{verbatim}\n c|", "  \\begin{verbatim}\n c\n |"),
    ] {
        let (mut editor, id) = editor_with(Mode::Latex, Mode::Latex.default_indent(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    for (before, after) in [
        ("\\begin{a}\n  b\n  |\\end{a}", "\\begin{a}\n  b\n|\\end{a}"),
        // One that stands deeper than the first stays, and one that stands before it goes to it.
        ("\\begin{a}\n  b\n    |c", "\\begin{a}\n  b\n    |c"),
        ("\\begin{a}\n  b\n|c", "\\begin{a}\n  b\n  |c"),
    ] {
        let (mut editor, id) = editor_with(Mode::Latex, Mode::Latex.default_indent(), before);
        command(&mut editor, Editor::indent_for_tab).unwrap();
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
}
