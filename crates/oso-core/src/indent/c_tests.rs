//! Tests of C's and C++'s indentation rules (ADR 0215): text as Emacs's cc-mode indents it in
//! the Stroustrup style at two spaces reindents to itself, and so does the same text with its
//! indentation taken away.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::pass::measure;
use super::tests::Rules;
use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, MAX_COLUMN, Settings, Style, c, cpp};
use crate::display_map::TabWidth;
use crate::rope::Rope;
use std::time::{Duration, Instant};

fn two() -> Settings {
    Settings::new(2, Style::Spaces, 8).unwrap()
}

/// The answer for every line of `text` at two spaces a level, asked in one pass.
fn answers(rules: Rules, text: &str) -> Vec<Answer> {
    let rope = Rope::from(text);
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let needed = rope.len() + lines.len() * LINE_COST + LINE_LOOKBACK;
    let mut budget = Budget::with_limit(needed);
    let answers = rules(&rope, two(), &lines, &mut budget);
    assert!(!budget.is_spent(), "the budget ran out");
    answers
}

/// `text` with each line indented as the rules answer, in one pass as `indent-region` does.
fn reindent(rules: Rules, text: &str) -> String {
    text.split('\n')
        .zip(answers(rules, text))
        .map(|(line, answer)| match answer {
            Answer::Column(column) if !measure(line, TabWidth::default()).blank => {
                format!(
                    "{}{}",
                    " ".repeat(column),
                    line.trim_start_matches([' ', '\t'])
                )
            }
            _ => line.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `text` with the indentation of each line the rules answer a column for taken away, but a
/// comment line's, which at column 0 would stay there.
fn flattened(rules: Rules, text: &str) -> String {
    text.split('\n')
        .zip(answers(rules, text))
        .map(|(line, answer)| {
            let trimmed = line.trim_start_matches([' ', '\t']);
            let comment =
                trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.is_empty();
            match answer {
                Answer::Column(_) if !comment => trimmed.to_owned(),
                _ => line.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Asserts that `text` reindents to itself, and so does it flattened.
#[track_caller]
fn fixed(rules: Rules, text: &str) {
    assert_eq!(reindent(rules, text), text);
    assert_eq!(reindent(rules, &flattened(rules, text)), text, "flattened");
}

#[test]
fn as_emacs_indents_it() {
    fixed(cpp, include_str!("c_tests/emacs.cpp"));
    fixed(c, include_str!("c_tests/emacs.c"));
}

/// The answers of `rules` for new lines at each `|` of `marked`, which the text holds
/// without them.
fn new_lines(rules: Rules, marked: &str) -> Vec<Answer> {
    let text = marked.replace('|', "");
    let mut offsets = Vec::new();
    for (index, _) in marked.match_indices('|') {
        offsets.push(index - offsets.len());
    }
    let rope = Rope::from(text.as_str());
    let lines: Vec<_> = offsets.iter().map(|&at| Line::New(at)).collect();
    rules(&rope, two(), &lines, &mut Budget::new())
}

fn column(column: usize) -> Answer {
    Answer::Column(column)
}

/// Where oso's rules part from Emacs's on purpose: after a macro's call with no `;`, which
/// Emacs reads as going on to the next line, the next line starts a statement; and the
/// parameters' declarations of an old-style C function sit with its head.
#[test]
fn where_the_rules_part_from_emacs() {
    fixed(
        cpp,
        "void f() {\n  if (a) {\n    TRACE(a)\n  } else {\n    b();\n  }\n}\n",
    );
    fixed(c, "int f(a)\nint a;\n{\n  return a;\n}\n");
}

#[test]
fn a_new_line_goes_where_the_rules_say() {
    let answers = new_lines(
        cpp,
        "int f() {|\n  if (a)|\n    b();|\n  foo(a,|\n      b);\n  x = {|\n  };\n  return y|;\n}|\n",
    );
    assert_eq!(answers, [2, 4, 2, 6, 4, 4, 0].map(column));
    // What follows the cursor counts: a closer goes back to its opener's line, a label to its
    // block's, and an `else` to its `if`.
    assert_eq!(new_lines(cpp, "int f() {\n  a();|}\n"), [column(0)]);
    assert_eq!(
        new_lines(cpp, "switch (a) {\ncase 1:\n  b();|case 2:\n}\n"),
        [column(0)]
    );
    assert_eq!(new_lines(cpp, "if (a)\n  b();|else\n  c();\n"), [column(0)]);
    assert_eq!(
        new_lines(cpp, "class A {\n  int x;|public:\n};\n"),
        [column(0)]
    );
}

#[test]
fn strings_raw_strings_comments_and_macros_keep_their_lines() {
    let text = concat!(
        "const char* a = \"x\\\n",
        "   y\";\n",
        "auto b = R\"d(\n",
        "  )\" }\n",
        ")d\";\n",
        "#define C(x) \\\n",
        "     x {\n",
        "/*\n",
        "  text\n",
        "*/\n",
        "int d;\n",
    );
    // A comment at column 0 stays there.
    let (k, z) = (Answer::Keep, column(0));
    assert_eq!(answers(cpp, text), [z, k, z, k, k, z, k, k, k, z, z, z]);
    // In C, `R"(` is a name and a string.
    fixed(c, "int R = 1;\nconst char* e = R\"(\";\nint f;\n");
}

#[test]
fn comments_line_up_as_cc_mode_lines_them_up() {
    fixed(
        cpp,
        "/* a\n   b\n*/\n/*\n * c\n * d\n */\n/**\n * e\n */\nint f;\n",
    );
    // A comment at column 0 stays there, and one past it goes where code would.
    fixed(cpp, "int f() {\n// at zero\n  // in\n  return 0;\n}\n");
}

#[test]
fn braces_close_where_what_they_open_starts() {
    fixed(
        cpp,
        concat!(
            "auto f = [](int x) {\n",
            "  return x;\n",
            "};\n",
            "g(1, [&] {\n",
            "  h();\n",
            "});\n",
            "int a[] = {\n",
            "  {1, 2},\n",
            "  {3, 4},\n",
            "};\n",
            "struct S s = {{\n",
            "    .x = 1,\n",
            "  }};\n",
        ),
    );
    // `extern "C"` opens declarations, and `extern` with a value a list.
    fixed(
        cpp,
        "extern const int t[] = {\n  1,\n  2,\n};\nextern \"C\" {\n  int a;\n}\n",
    );
    // A compound literal's list, which is no lambda: a lambda's parameters follow `]`.
    let literals = concat!(
        "void f() {\n",
        "  p = (struct P) {\n",
        "    .x = 1,\n",
        "  };\n",
        "  push(&s, ((struct P) {\n",
        "        .x = 1,\n",
        "      }));\n",
        "}\n",
    );
    fixed(c, literals);
    fixed(cpp, literals);
}

#[test]
fn tabs_count_as_their_columns() {
    let tabs = Settings::new(8, Style::Tabs, 8).unwrap();
    let rope = Rope::from("int f() {\n\tfoo(a,\n\t    b);\n}\n");
    let lines: Vec<_> = (0..4).map(Line::Row).collect();
    let answers = cpp(&rope, tabs, &lines, &mut Budget::new());
    assert_eq!(answers, [0, 8, 12, 0].map(column));
}

/// Past the reach, a new line follows the line before: a level in after a line that ends
/// with `{`, and one out before `}` (ADR 0164's rule, ADR 0215).
#[test]
fn past_the_reach_a_new_line_follows_its_blocks() {
    let mut text = String::from("int x[] = {\n");
    while text.len() < LINE_LOOKBACK + 4096 {
        text.push_str("  1,\n");
    }
    text.push_str("  if (a) {\n");
    let offset = text.len();
    text.push('}');
    let rope = Rope::from(text.as_str());
    let after = cpp(&rope, two(), &[Line::New(offset - 1)], &mut Budget::new());
    assert_eq!(after, [column(4)]);
    let before_close = cpp(&rope, two(), &[Line::New(offset)], &mut Budget::new());
    assert_eq!(before_close, [column(2)]);
}

/// Crafted lines cost their length: brackets, braces and template brackets past the depth
/// kept, comments, strings and raw strings that never close, and chains of `if`s, `else`s
/// and `do`s with no body.
#[test]
fn crafted_lines_cost_their_length() {
    let cases = [
        format!("int x;\n{}\n", "(".repeat(60_000)),
        format!("int x;\n{}\n", "{".repeat(60_000)),
        format!("int x;\n{}\n", "}".repeat(60_000)),
        format!("int x;\n{}\n", "template <".repeat(6_000)),
        format!("int x;\n{}\n", "/* a */".repeat(9_000)),
        format!("int x;\n{}\n", "R\"a(".repeat(15_000)),
        format!("int x;\n{}\n", "\"\\".repeat(30_000)),
        format!("int x;\n{}\n", "if (a) ".repeat(9_000)),
        format!("int x;\n{}\n", "else ".repeat(12_000)),
        format!("int x;\n{}\n", "do ".repeat(20_000)),
        format!("int x;\n{}\n", "if (a) b; else ".repeat(4_000)),
        format!("int x;\n{}\n", "case 1: ".repeat(8_000)),
        format!("int x;\n{}\n", "a ? b : ".repeat(8_000)),
    ];
    for text in cases {
        let rope = Rope::from(text.as_str());
        for rules in [c, cpp] {
            let started = Instant::now();
            let answers = rules(&rope, two(), &[Line::New(rope.len())], &mut Budget::new());
            let took = started.elapsed();
            assert_eq!(answers.len(), 1);
            assert!(took < Duration::from_millis(250), "{took:?}");
        }
    }
}

/// Template brackets past the depth kept are operators, so their `>`s close none of the
/// brackets kept, and the line after them goes where it would after one.
#[test]
fn template_brackets_past_the_depth_kept_close_nothing_kept() {
    let deep = format!(
        "int x;\n{}a{}\nint y;\n",
        "template <".repeat(300),
        ">".repeat(300)
    );
    let one = "int x;\ntemplate <a>\nint y;\n";
    assert_eq!(answers(cpp, &deep)[2], answers(cpp, one)[2]);
    // A `(` past the depth kept, then a `>`: nothing kept is closed.
    let mixed = format!("int x;\n{}template <(>\n{{\n", "(".repeat(255));
    let rope = Rope::from(mixed.as_str());
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    assert_eq!(
        cpp(&rope, two(), &lines, &mut Budget::new()).len(),
        lines.len()
    );
}

#[test]
fn no_column_past_the_deepest_is_answered() {
    let wide = Settings::new(32, Style::Spaces, 32).unwrap();
    let text = format!("{}f() {{\n", " ".repeat(MAX_COLUMN));
    let rope = Rope::from(text.as_str());
    let answers = cpp(&rope, wide, &[Line::New(rope.len())], &mut Budget::new());
    assert_eq!(answers, [Answer::Keep]);
    // A comment's text past the deepest column.
    let text = format!("{}/* a\nb\n", " ".repeat(MAX_COLUMN));
    let rope = Rope::from(text.as_str());
    let answers = c(&rope, two(), &[Line::Row(1)], &mut Budget::new());
    assert_eq!(answers, [Answer::Keep]);
}
