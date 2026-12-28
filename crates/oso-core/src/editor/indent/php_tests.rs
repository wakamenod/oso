//! Tests of the keys and the save in a PHP file (ADR 0366, step 4): `TAB`, `RET` between brackets, typed
//! closers, and a save that indents the whole file.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use proptest::prelude::*;

use super::languages_tests::{editor_with, ret};
use super::tests::{command, marked};
use crate::buffer::Mode;
use crate::editor::{Editor, IndentOnSave};
use crate::indent::Settings;

#[test]
fn keys_go_by_the_rules() {
    let (mut editor, id) = editor_with(
        Mode::Php,
        Settings::default(),
        "<?php\nif ($a) {\n|b();\n}\n",
    );
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), "<?php\nif ($a) {\n    |b();\n}\n");
    for (before, after) in [
        ("<?php\nif ($a) {|}", "<?php\nif ($a) {\n    |\n}"),
        ("<?php\n$a = [|];", "<?php\n$a = [\n    |\n];"),
        ("<?php\ngo(|);", "<?php\ngo(\n    |\n);"),
    ] {
        let (mut editor, id) = editor_with(Mode::Php, Settings::default(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    let (mut editor, id) = editor_with(
        Mode::Php,
        Settings::default(),
        "<?php\nif ($a) {\n    b();\n    }|",
    );
    command(&mut editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(marked(&editor, id), "<?php\nif ($a) {\n    b();\n}|");
}

/// `text` as a save writes it with every line reindented (`[save] indent = "all"`), once and twice.
fn saved(text: &str) -> [std::string::String; 2] {
    let (mut editor, id) = editor_with(Mode::Php, Settings::default(), &format!("|{text}"));
    editor.set_indent_on_save(IndentOnSave::All);
    [(); 2].map(|()| {
        editor.reindent_for_save(id);
        editor.buffer(id).unwrap().text().to_string()
    })
}

/// The lines of `text` without the blanks they start with.
fn unindented(text: &str) -> Vec<&str> {
    let blank = |c| matches!(c, ' ' | '\t' | '\r');
    text.split('\n')
        .map(|line| line.trim_start_matches(blank))
        .collect()
}

#[test]
fn a_save_keeps_the_html_the_strings_and_the_heredocs() {
    let flat = "<div>\n   <p>\n  <?php\nif ($a) {\n/* b\n     c */\n$d = <<<E\n    f\n      g\n    E;\n$h = 'i\n j';\n}\n?>\n <b>\n</div>\n";
    let right = "<div>\n   <p>\n  <?php\n  if ($a) {\n      /* b\n           c */\n      $d = <<<E\n    f\n      g\n    E;\n      $h = 'i\n j';\n  }\n  ?>\n <b>\n</div>\n";
    assert_eq!(saved(flat), [right, right]);
}

/// More than 64 KiB past its `<?php`, with nothing near that says where the code is, a save still reads from
/// the file's start, and `TAB` leaves the line where it is.
#[test]
fn a_long_file_is_stable_too() {
    let flat =
        "if ($a) {\n  go(\n1,\n      );\n}\n?>\n   <p>\n <b>\n  <?php\n$b = [\n2,\n];\n?>\n<?php\n";
    let right = "if ($a) {\n    go(\n        1,\n    );\n}\n?>\n   <p>\n <b>\n  <?php\n  $b = [\n      2,\n  ];\n  ?>\n<?php\n";
    // The code alone, then with the HTML.
    let code = |text: &str| {
        text.split_inclusive('\n')
            .take(5)
            .collect::<std::string::String>()
    };
    for (flat, right) in [
        (code(flat), code(right)),
        (flat.to_owned(), right.to_owned()),
    ] {
        let count = (128 << 10) / flat.len();
        let text = |part: &str| format!("<?php\n{}", part.repeat(count));
        let [once, twice] = saved(&text(&flat));
        assert!(once == text(&right), "a wrong line in the first save");
        assert!(twice == once, "the second save moved a line");
    }
    let far = format!(
        "<?php\n{}   |go();\n",
        code(flat).repeat((128 << 10) / code(flat).len())
    );
    let (mut editor, id) = editor_with(Mode::Php, Settings::default(), &far);
    for _ in 0..2 {
        command(&mut editor, Editor::indent_for_tab).unwrap();
        assert!(marked(&editor, id) == far, "TAB moved a line");
    }
}

const PIECES: [&str; 48] = [
    "\n",
    "\n",
    "\n",
    "\n  ",
    "\n     ",
    " ",
    "<?php\n",
    "<?php ",
    "<?= ",
    "?>",
    "?>\n",
    "<p>",
    "}\n",
    "{\n",
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    ";",
    ";\n",
    ",",
    ":",
    "::",
    "\"",
    "'",
    "<<<E\n",
    "\nE",
    "{$",
    "/*",
    "*/",
    "//",
    "#",
    "#[",
    "if (",
    "else",
    "endif;",
    "switch (a) {",
    "case 1:",
    "function f($a)",
    "class A",
    "use B\\{",
    "->c()",
    "&&",
    "a",
    "match (a) {",
    "=>",
];

/// A file with every kind of line that has a place.
const RIGHT: &str = r"<?php
namespace A;
#[B]
class C implements
    D
{
    const E = [
        1,
    ];
    public function f(
        int $g,
    ): int {
        switch ($g) {
            case 1:
                go();
                break;
        }
        if (
            $h
            && $i
        ) {
            $j
                ->k()
                ->l(fn () => 1);
        } else {
            $m = match ($n) {
                1 => $o
                    ? 'p'
                    : 'q',
            };
        }
        foreach ($r as $s):
            go();
        endforeach;
    }
}
";

proptest! {
    /// Whatever a file is cut to, a save changes the blanks at lines' starts alone, and the next one nothing.
    #[test]
    fn saving_twice_is_saving_once(pieces in prop::collection::vec(prop::sample::select(&PIECES[..]), 0..40)) {
        for start in ["", "<?php\n"] {
            let text = format!("{start}{}", pieces.concat());
            let [once, twice] = saved(&text);
            prop_assert_eq!(unindented(&once), unindented(&text));
            prop_assert_eq!(twice, once);
        }
    }

    /// A file that is right is what a save makes of its lines, wherever each started.
    #[test]
    fn a_save_finds_every_lines_place(blanks in prop::collection::vec(0..14usize, RIGHT.lines().count())) {
        let lines = RIGHT.lines().zip(blanks).enumerate();
        // The code goes by the column of its `<?php`.
        let text: std::string::String = lines
            .map(|(row, (line, blanks))| format!("{}{}\n", " ".repeat(if row == 0 { 0 } else { blanks }), line.trim_start()))
            .collect();
        prop_assert_eq!(saved(&text), [RIGHT, RIGHT]);
    }
}
