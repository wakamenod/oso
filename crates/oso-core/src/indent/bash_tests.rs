//! Tests of Bash's indentation rules (ADR 0215): text as Emacs's sh-mode indents it at two
//! spaces reindents to itself, and so does the same text with its indentation taken away.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::pass::measure;
use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, MAX_COLUMN, Settings, Style, bash};
use crate::display_map::TabWidth;
use crate::rope::Rope;
use crate::test_time::costs_its_length;
use std::time::Duration;

fn two() -> Settings {
    Settings::new(2, Style::Spaces, 8).unwrap()
}

/// The answer for every line of `text` at two spaces a level, asked in one pass.
fn answers(text: &str) -> Vec<Answer> {
    let rope = Rope::from(text);
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let needed = rope.len() + lines.len() * LINE_COST + LINE_LOOKBACK;
    let mut budget = Budget::with_limit(needed);
    let answers = bash(&rope, two(), &lines, &mut budget);
    assert!(!budget.is_spent(), "the budget ran out");
    answers
}

/// `text` with each line indented as the rules answer, in one pass as `indent-region` does.
fn reindent(text: &str) -> String {
    text.split('\n')
        .zip(answers(text))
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

/// `text` with the indentation of each line the rules answer a column for taken away.
fn flattened(text: &str) -> String {
    text.split('\n')
        .zip(answers(text))
        .map(|(line, answer)| match answer {
            Answer::Column(_) => line.trim_start_matches([' ', '\t']).to_owned(),
            Answer::Keep => line.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Asserts that `text` reindents to itself, and so does it flattened.
#[track_caller]
fn fixed(text: &str) {
    assert_eq!(reindent(text), text);
    assert_eq!(reindent(&flattened(text)), text, "flattened");
}
#[test]
fn as_emacs_indents_it() {
    fixed(include_str!("bash_tests/emacs.sh"));
}

/// The answers for new lines at each `|` of `marked`, which the text holds without them.
fn new_lines(marked: &str) -> Vec<Answer> {
    let text = marked.replace('|', "");
    let mut offsets = Vec::new();
    for (index, _) in marked.match_indices('|') {
        offsets.push(index - offsets.len());
    }
    let rope = Rope::from(text.as_str());
    let lines: Vec<_> = offsets.iter().map(|&at| Line::New(at)).collect();
    bash(&rope, two(), &lines, &mut Budget::new())
}

fn column(column: usize) -> Answer {
    Answer::Column(column)
}

/// Where oso's rules part from Emacs's on purpose: a `$(`'s `)` on its own line goes back to
/// the line the `$(` is on; a `for`'s words, and a command's after an assignment, go one level
/// past the line before; a `\` at the end of a comment goes on with nothing.
#[test]
fn where_the_rules_part_from_emacs() {
    fixed("x=$(\n  ls\n)\n");
    fixed("for i in a \\\n  b; do\n  c\ndone\n");
    fixed("CC=cc \\\n  make all\n");
    fixed("x=1 # a comment \\\ny=2\n");
}

#[test]
fn a_new_line_goes_where_the_rules_say() {
    let nested = new_lines(concat!(
        "f() {|\n",
        "  if a; then|\n",
        "    case b in|\n",
        "      c)|\n",
        "        d &&|\n",
        "          e|\n",
        "        ;;|\n",
        "    esac|\n",
        "  fi|\n",
        "}|\n",
    ));
    assert_eq!(nested, [2, 4, 6, 8, 10, 8, 6, 4, 2, 0].map(column));
    // What follows the cursor counts: a closing word goes back to its block.
    assert_eq!(new_lines("if a; then\n  b|fi\n"), [column(0)]);
    assert_eq!(new_lines("while a; do\n  b|done\n"), [column(0)]);
    assert_eq!(new_lines("case a in\n  b) c ;;|esac\n"), [column(0)]);
    assert_eq!(new_lines("if a; then\n  b|else\n"), [column(0)]);
    assert_eq!(new_lines("f() {\n  a|}\n"), [column(0)]);
    // A line that starts with an operator goes on with the statement.
    assert_eq!(new_lines("find . \\\n  |&& b\n"), [column(2)]);
    assert_eq!(
        answers("find .\n&& b\na; b &&\nc\n")[1..],
        [2, 0, 2, 0].map(column)
    );
}

#[test]
fn operators_and_backslashes_go_on_with_the_statement() {
    // One level, and one more each time the operator changes, but from `|` to `&&` or `||`.
    fixed("a &&\n  b ||\n    c\na |\n  b &&\n  c\na | b ||\n  c\n");
    // A line that starts with an operator stays with those before it.
    fixed("[ a ] && [ b ] \\\n  && [ c ] \\\n  || d\n");
    // In a condition, two levels past `if`, or one past its test's `[`.
    fixed("if a &&\n    b; then\n  c\nfi\nif [ a ] ||\n     [ b ]; then\n  c\nfi\n");
    fixed("while [[ a ]] &&\n        [[ b ]]; do\n  c\ndone\n");
    // A command's lines line up with its first argument, or go a level past it.
    fixed("cmd --a \\\n    --b \\\n    --c\ncmd \\\n  --a\n");
    fixed("echo a |\n  sed b \\\n      c\n");
    // After `;`, a `\` goes on with nothing.
    fixed("while a; \\\ndo b; \\\n   c; \\\ndone\n");
}

#[test]
fn bodies_line_up_with_what_follows_their_opener_on_its_line() {
    fixed("if a; then b\n           c\nfi\nfor i in a; do b\n               c\ndone\n");
    fixed("case a in\n  b) c\n     d ;;\nesac\n");
    fixed("f() { a\n      b\n    }\n( a\n  b )\n");
    fixed("x=(a b\n   c d)\ny=$((1 +\n     2))\necho ${a:-\n       b}\n");
    // An `if` after `;` on a line starts there.
    fixed("x=1; if a; then\n       b\n     fi\n");
}

#[test]
fn strings_heredocs_and_comments_keep_their_lines() {
    let text = concat!(
        "cat <<EOF; cat <<-'END'\n",
        "  if\n",
        "EOF\n",
        "\t\tdone\n",
        "\tEND\n",
        "  tr a b\n",
        "s='a\n",
        "  b'\n",
        "t=$'c\\'\n",
        "  d'\n",
        "u=`e\n",
        "  f`\n",
        "x <<< \"$y\"\n",
        "echo $# ${#a} a#b # if )\n",
        "z\n",
    );
    let (k, z) = (Answer::Keep, column(0));
    assert_eq!(
        answers(text),
        [z, k, k, k, k, z, z, k, z, k, z, k, z, z, z, z]
    );
}

#[test]
fn tabs_count_as_their_columns() {
    let tabs = Settings::new(8, Style::Tabs, 8).unwrap();
    let rope = Rope::from("f() {\n\tcmd\ta \\\n\t\t\tb\n}\n");
    let lines: Vec<_> = (0..4).map(Line::Row).collect();
    let answers = bash(&rope, tabs, &lines, &mut Budget::new());
    assert_eq!(answers, [0, 8, 16, 0].map(column));
}

/// Past the reach, a new line follows the line before: a level in after a line that opens a
/// block, and one out before one that closes it (ADR 0164's rule, ADR 0215).
#[test]
fn past_the_reach_a_new_line_follows_its_blocks() {
    let mut text = String::from("cat <<EOF\n");
    while text.len() < LINE_LOOKBACK + 4096 {
        text.push_str("  body\n");
    }
    text.push_str("EOF\n  if a; then\n");
    let offset = text.len();
    text.push_str("fi");
    let rope = Rope::from(text.as_str());
    let after = bash(&rope, two(), &[Line::New(offset - 1)], &mut Budget::new());
    assert_eq!(after, [column(4)]);
    let before_close = bash(&rope, two(), &[Line::New(offset)], &mut Budget::new());
    assert_eq!(before_close, [column(2)]);
}

/// Crafted lines cost their length: brackets and blocks past the depth kept, strings that
/// never close, heredocs past those waited for, and long chains.
#[test]
fn crafted_lines_cost_their_length() {
    let cases: [(String, &str, usize); 18] = [
        ("x\n".to_owned(), "(", 60_000),
        ("x\n".to_owned(), "$(", 30_000),
        ("x\n".to_owned(), "${", 30_000),
        ("x\n".to_owned(), "{ ", 30_000),
        ("x\n".to_owned(), "if a; then ", 6_000),
        ("x\n".to_owned(), "case a in b) ", 5_000),
        ("x\n".to_owned(), "<<a ", 15_000),
        ("x\n".to_owned(), "a && ", 12_000),
        ("x\n".to_owned(), "\"\\", 30_000),
        ("x\n".to_owned(), "f() ", 15_000),
        // Closing words that look through every block kept.
        (format!("x\n{}", "{ ".repeat(256)), "fi; ", 14_000),
        (format!("x\n{}", "{ ".repeat(256)), ";;", 30_000),
        (format!("x\n{}", "( ".repeat(256)), "};", 30_000),
        (format!("x\n{}", "$(".repeat(256)), "<a", 30_000),
        ("x\n\"".to_owned(), "$(", 30_000),
        ("x\n\"$(".to_owned(), "a <<b ", 10_000),
        ("x\n".to_owned(), "`cat <<a ", 6_000),
        // Past the reach a line is hardly read: shorter, so that it is read whole.
        ("x\n".to_owned(), "if a; then ", 5_000),
    ];
    for (open, piece, count) in cases {
        let text = |part| {
            let line = piece.repeat(count / part);
            Rope::from(format!("{open}{line}\n").as_str())
        };
        let answers = costs_its_length(Duration::from_millis(250), piece, text, |rope| {
            bash(rope, two(), &[Line::New(rope.len())], &mut Budget::new())
        });
        assert_eq!(answers.len(), 1);
    }
}

/// Past the depth kept, closers close nothing kept, and the line after them goes where it
/// would after one.
#[test]
fn brackets_past_the_depth_kept_close_nothing_kept() {
    let deep = format!(
        "f() {{\n  x=$({}a{})\n  y\n",
        "(".repeat(300),
        ")".repeat(300)
    );
    let one = "f() {\n  x=$((a))\n  y\n";
    assert_eq!(answers(&deep)[2], answers(one)[2]);
}

#[test]
fn no_column_past_the_deepest_is_answered() {
    let text = format!("{}if a; then\n", " ".repeat(MAX_COLUMN));
    let rope = Rope::from(text.as_str());
    let answers = bash(&rope, two(), &[Line::New(rope.len())], &mut Budget::new());
    assert_eq!(answers, [Answer::Keep]);
}

/// Past what the lexer keeps of heredocs, every line after keeps its indentation: moving a
/// line Bash reads as a body's could make it the body's end.
#[test]
fn heredocs_past_what_is_kept_keep_every_line_after_them() {
    let names: Vec<String> = (0..17).map(|n| format!("h{n}")).collect();
    let mut text = format!("cat <<{}\n", names.join(" <<"));
    for name in &names[..16] {
        text.push_str(&format!("{name}\n"));
    }
    text.push_str("    h16\nx\nh16\n");
    let many = answers(&text);
    assert!(many[17..].iter().all(|&answer| answer == Answer::Keep));
    // A terminator longer than the bytes kept, and one a `\` goes on past its line.
    let long = "A".repeat(80);
    let text = format!("cat <<{long}X\n{long}Y\n    {long}X\nx\n{long}X\ny\n");
    assert!(
        answers(&text)[1..]
            .iter()
            .all(|&answer| answer == Answer::Keep)
    );
    let split = answers("cat <<E\\\nOF\nE\n    EOF\nx\n");
    assert!(split[1..].iter().all(|&answer| answer == Answer::Keep));
}

/// A `\` before a character of more than one byte escapes it whole.
#[test]
fn a_backslash_escapes_a_wide_character() {
    fixed("cmd a\\é \\\n    b\ncase x in\n  \\あ) y ;;\nesac\n");
}

/// A `for`'s `((` is arithmetic: its `<<` is a shift, no heredoc.
#[test]
fn a_for_s_arithmetic_holds_no_heredoc() {
    fixed("for ((i = 1; i < n; i <<= 1)); do\n  x\ndone\ny\n");
}

/// Past the depth kept, `;;` and the words that start a block's part change none of the
/// frames kept.
#[test]
fn case_and_if_words_past_the_depth_kept_change_nothing_kept() {
    for inner in ["case a in b) c ;; esac", "if a; then b; else c; fi"] {
        let deep = format!(
            "case x in\n  y)\n    z=$({}{inner}{})\n    w\n",
            "(".repeat(300),
            ")".repeat(300)
        );
        let one = "case x in\n  y)\n    z=$((a))\n    w\n";
        assert_eq!(answers(&deep)[3], answers(one)[3], "{inner}");
    }
}

/// Past the reach, a line after a block's first word, a comment's `then` or a pattern's `;;`
/// goes where its own line tells.
#[test]
fn past_the_reach_block_words_comments_and_patterns_count() {
    for (before, after) in [("  if a\n", 4), ("  x # then\n", 2), ("    c\n    ;;\n", 2)] {
        let mut text = String::from("cat <<EOF\n");
        while text.len() < LINE_LOOKBACK + 4096 {
            text.push_str("  body\n");
        }
        text.push_str("EOF\n");
        text.push_str(before);
        let rope = Rope::from(text.as_str());
        let answer = bash(&rope, two(), &[Line::New(rope.len())], &mut Budget::new());
        assert_eq!(answer, [column(after)], "{before:?}");
    }
}

/// The answer for row `row` of `text` alone, as `TAB` asks it: from the nearest anchor.
fn row(text: &str, row: usize) -> Answer {
    let rope = Rope::from(text);
    bash(&rope, two(), &[Line::Row(row)], &mut Budget::new())[0]
}

/// Read from an anchor past the buffer's start, a line that is one word, which could end a
/// heredoc the pass never saw open, keeps its indentation; reserved words, lines of more
/// than one word, and a pass from the buffer's start answer as ever.
#[test]
fn from_an_anchor_a_line_of_one_word_keeps_its_indentation() {
    let text = "cat <<END\ntext\n}\n  END\nmore\nEND\n";
    assert_eq!(row(text, 3), Answer::Keep);
    let text = "f() {\n  a\n}\ng() {\n      b\n  if a; then\n      c d\n      fi\n}\n";
    assert_eq!(row(text, 4), Answer::Keep);
    assert_eq!(row(text, 6), column(4));
    assert_eq!(row(text, 7), column(2));
    fixed("f() {\n  a\n}\ng() {\n  b\n}\n");
}

/// A pass that started at an anchor past the buffer's start stays unsure past the anchors
/// it reads on through.
#[test]
fn past_a_later_anchor_the_pass_stays_unsure() {
    let rope = Rope::from("x\n}\ny z\n}\n  END\n");
    let answers = bash(
        &rope,
        two(),
        &[Line::Row(2), Line::Row(4)],
        &mut Budget::new(),
    );
    assert_eq!(answers[1], Answer::Keep);
}

/// A line that is only a closing word is an anchor when the pass looks back for one, as when
/// it reads on to it.
#[test]
fn a_closing_word_alone_on_its_line_is_an_anchor() {
    for anchor in ["}", "fi", "done", "esac"] {
        // From the anchor, a line of one word keeps its indentation; from the buffer's
        // start, it would not.
        let text = format!("x\n{anchor}\n  END\n");
        assert_eq!(row(&text, 2), Answer::Keep, "{anchor}");
    }
}

/// Whether every line of `text` from `from` to `to` keeps its indentation, and the line
/// after `to` is answered column 0: where a heredoc's body ends as Bash reads it.
#[track_caller]
fn body_ends_after(text: &str, from: usize, to: usize) {
    let answers = answers(text);
    assert!(
        answers[from..=to]
            .iter()
            .all(|&answer| answer == Answer::Keep),
        "{answers:?}"
    );
    assert_eq!(answers[to + 1], column(0), "{answers:?}");
}

/// A heredoc's body is where Bash reads it: named in a command substitution in a string,
/// after a line a `\` joins to the next, and with a terminator a `\r` is part of.
#[test]
fn a_heredoc_s_body_is_where_bash_reads_it() {
    body_ends_after(
        "x=\"$(cat <<END\nsaid \"hi\n  END\nmore\nEND\n)\"\ny\n",
        1,
        5,
    );
    body_ends_after("x=`cat <<END\n  a\nEND\n`\ny\n", 1, 3);
    body_ends_after("cat <<END\nx\\\nEND\n  END\nmore\nEND\ny\n", 1, 5);
    body_ends_after("cat <<'END'\nx\\\nEND\ny\n", 1, 2);
    body_ends_after("cat <<END \\\nEND\nx\n  END\nmore\nEND\ny\n", 2, 5);
    // A blank line ends the line a `\` joins to the one naming the heredoc.
    let blank = answers("cat <<END \\\n\nEND\ny\n");
    assert_eq!(blank[2], Answer::Keep);
    assert_ne!(blank[3], Answer::Keep);
    // An anchor on the line a `\` joins, read on through, drops no heredoc.
    let rope = Rope::from("cat <<END \\\n}\n  two words\nEND\ny\n");
    let rows = [Line::Row(0), Line::Row(2)];
    assert_eq!(
        bash(&rope, two(), &rows, &mut Budget::new())[1],
        Answer::Keep
    );
    body_ends_after("cat <<END\nEND\r\n  END\nmore\nEND\ny\n", 1, 4);
    body_ends_after("cat <<END\r\na\r\nEND\r\ny\r\n", 1, 2);
    // A `\` that joins a line to a command substitution's text where a heredoc waits.
    let joined = answers("x=\"$(cat <<END \\\n  a\nEND\n)\"\ny\n");
    assert!(joined[1..].iter().all(|&answer| answer == Answer::Keep));
    // A shift in arithmetic in a string names no heredoc.
    assert_eq!(answers("x=\"$((1 << 2))\"\ny\n")[1], column(0));
}
