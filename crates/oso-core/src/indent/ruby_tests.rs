//! Tests of Ruby's indentation rules (ADR 0215): text as Emacs's ruby-mode indents it with
//! its defaults reindents to itself, and so does the same text with its indentation taken
//! away.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::pass::measure;
use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style, ruby};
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
    let answers = ruby(&rope, two(), &lines, &mut budget);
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
    fixed(include_str!("ruby_tests/emacs.rb"));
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
    ruby(&rope, two(), &lines, &mut Budget::new())
}

fn column(column: usize) -> Answer {
    Answer::Column(column)
}

/// Where oso's rules part from Emacs's on purpose: a `for` loop's `do`, which Emacs reads as a
/// block's, a `rescue` modifier, after which Emacs goes on with the statement, a method name
/// after `alias`, an `if` written as an argument, and a comment before `else` or `end`,
/// which Emacs lines up with the line after it.
#[test]
fn where_the_rules_part_from_emacs() {
    fixed("for i in 1..3 do\n  p i\nend\nx = 1\n");
    fixed("x = y rescue nil\nunless a\n  b\nend\n");
    fixed("alias cert= certificate=\n\ndef reset\n  x\nend\n");
    fixed("puts(if a > b\n       'a'\n     else\n       'b'\n     end)\n");
    fixed("begin\n  x\nrescue\n  # nothing to do\nensure\n  y\nend\n");
}

#[test]
fn a_new_line_goes_where_the_rules_say() {
    let answers = new_lines(
        "def f|\n  if a|\n    b|\n  end|\nend|\nfoo(a,|\n    b)\nx = [|\n]\nitems.each do|\nend\n",
    );
    let expected = [2, 4, 4, 2, 0, 4, 2, 2].map(column);
    assert_eq!(answers, expected);
    // What follows the cursor counts: an `end` or a middle word goes back to its block, and a
    // closer to its opener's line.
    assert_eq!(new_lines("if a\n  b|else\n  c\nend\n"), [column(0)]);
    assert_eq!(new_lines("case x\nwhen 1|when 2\nend\n"), [column(0)]);
    assert_eq!(new_lines("x = {\n  a: 1,|}\n"), [column(0)]);
    assert_eq!(new_lines("x = if a|\n"), [column(6)]);
}

#[test]
fn strings_heredocs_and_comments_keep_their_lines() {
    let text =
        "x = \"a\n   b\"\ny = %w[\n  c\n]\nz = <<~EOS\n  end\nEOS\n=begin\n  end\n=end\nw = 1\n";
    let keep = [1, 3, 4, 6, 7, 8, 9, 10];
    for (row, answer) in answers(text).iter().enumerate() {
        let expected = if keep.contains(&row) {
            Answer::Keep
        } else {
            column(0)
        };
        assert_eq!(*answer, expected, "row {row}");
    }
    // Text after `__END__` is not code.
    assert_eq!(answers("x = 1\n__END__\n  def\n")[2], Answer::Keep);
}

#[test]
fn heredocs_end_at_their_terminators_in_order() {
    // Two on one line, a quoted terminator, and `<<-` whose terminator may be indented; the
    // line that names them goes on as code.
    fixed(concat!(
        "foo(<<~A, <<-'B', <<C) do |x|\n",
        "  in a\n",
        "A\n",
        "    in b\n",
        "    B\n",
        "in c\n",
        "C\n",
        "  x\n",
        "end\n",
    ));
    // `<<` appends where an operand ends, and `class << self` opens its block.
    fixed("a << B\nb = a <<C\nclass << self\n  def x\n  end\nend\n");
}

#[test]
fn literals_that_look_like_code_count_for_nothing() {
    fixed(concat!(
        "a = ?{ + ?(\n",
        "b = x / 2 + y / 3\n",
        "c = s =~ /[\\/(]+ end/ ? 1 : 2\n",
        "d = :end, :if, :\"do\"\n",
        "e = %q(if (x) do) + %i[end]\n",
        "f = \"#{x.map { |y| \"}\" }}\" if g\n",
        "h = a % b\n",
        "def f\n",
        "  x.end + x.class + x.if\n",
        "end\n",
    ));
}

#[test]
fn methods_endless_setters_and_operators() {
    fixed(concat!(
        "def a = 1\n",
        "def b(x) = x + 1\n",
        "def c=(v)\n",
        "  @c = v\n",
        "end\n",
        "def d= v\n",
        "  @d = v\n",
        "end\n",
        "def ==(o)\n",
        "  o\n",
        "end\n",
        "def self.e? = true\n",
        "private def f\n",
        "  1\n",
        "end\n",
    ));
}

#[test]
fn a_loop_s_do_may_come_on_its_condition_s_next_line() {
    fixed("until a ||\n      b do\n  c\nend\nwhile d do\n  e\nend\n");
    // A `do` inside the loop's body is a block's.
    fixed("while a\n  b.each do\n    c\n  end\nend\n");
}

#[test]
fn tabs_count_as_their_columns() {
    let tabs = Settings::new(8, Style::Tabs, 8).unwrap();
    let rope = Rope::from("def f\n\tfoo(a,\n\t    b)\nend\n");
    let lines: Vec<_> = (0..4).map(Line::Row).collect();
    let answers = ruby(&rope, tabs, &lines, &mut Budget::new());
    assert_eq!(answers, [0, 8, 12, 0].map(column));
}

/// Past the reach, a new line follows the line before: a level in after a line that opens
/// a block, and one out before `end` (ADR 0164's rule, ADR 0215).
#[test]
fn past_the_reach_a_new_line_follows_its_blocks() {
    let mut text = String::from("x = [\n");
    while text.len() < LINE_LOOKBACK + 4096 {
        text.push_str("  1,\n");
    }
    text.push_str("  items.each do |i|\n");
    let offset = text.len();
    text.push_str("end");
    let rope = Rope::from(text.as_str());
    let after = ruby(&rope, two(), &[Line::New(offset - 1)], &mut Budget::new());
    assert_eq!(after, [column(4)]);
    let before_end = ruby(&rope, two(), &[Line::New(offset)], &mut Budget::new());
    assert_eq!(before_end, [column(2)]);
}

/// Crafted lines cost their length: regular expressions and literals that never close, a
/// line of heredocs, an `end` with no block under deep brackets, and block parameters that
/// never close.
#[test]
fn crafted_lines_cost_their_length() {
    let cases: [(String, &str, usize); 15] = [
        ("x = 1\n".to_owned(), "puts /a", 10_000),
        ("x = 1\n".to_owned(), "/[/,", 16_000),
        ("x = 1\n".to_owned(), "+", 60_000),
        ("x = 1\n\"#{".to_owned(), " <<a", 15_000),
        ("x = 1\n\"#{".to_owned(), " <<\"a", 15_000),
        ("x = 1\n".to_owned(), "a ", 30_000),
        ("x = 1\n".to_owned(), "a = %w(", 10_000),
        ("x = 1\n".to_owned(), "<<~A ", 12_000),
        (format!("{}\n", "(".repeat(300)), "end ", 15_000),
        ("x = 1\n".to_owned(), "do |{(", 10_000),
        ("x = 1\n".to_owned(), "def ", 15_000),
        ("x = 1\n".to_owned(), "foo a, ", 9_000),
        // Past the reach a line is hardly read: shorter, so that it is read whole.
        ("x = 1\n".to_owned(), "puts /a", 8_000),
        ("x = 1\n\"#{".to_owned(), " <<\"a", 12_000),
        ("x = 1\n".to_owned(), "a = %w(", 8_000),
    ];
    for (open, piece, count) in cases {
        let text = |part| {
            let line = piece.repeat(count / part);
            Rope::from(format!("{open}{line}\n").as_str())
        };
        let answers = costs_its_length(Duration::from_millis(250), piece, text, |rope| {
            ruby(rope, two(), &[Line::New(rope.len())], &mut Budget::new())
        });
        assert_eq!(answers.len(), 1);
    }
}

/// The answer for row `row` of `text` alone, as `TAB` asks it: from the nearest anchor.
fn row(text: &str, row: usize) -> Answer {
    let rope = Rope::from(text);
    ruby(&rope, two(), &[Line::Row(row)], &mut Budget::new())[0]
}

/// Read from an anchor past the buffer's start, a line that is one word, which could end a
/// heredoc the pass never saw open, keeps its indentation; keywords, lines of more than one
/// word, and a pass from the buffer's start answer as ever.
#[test]
fn from_an_anchor_a_line_of_one_word_keeps_its_indentation() {
    let text = "x = <<END\ntext\nend\n  END\nmore\nEND\n";
    assert_eq!(row(text, 3), Answer::Keep);
    let text = "def f\n  a\nend\ndef g\n      b\n  if a\n      c d\n      end\nend\n";
    assert_eq!(row(text, 4), Answer::Keep);
    assert_eq!(row(text, 6), column(4));
    assert_eq!(row(text, 7), column(2));
    fixed("def f\n  a\nend\ndef g\n  b\nend\n");
}

/// Past what the lexer keeps of heredocs, every line after keeps its indentation.
#[test]
fn heredocs_past_what_is_kept_keep_every_line_after_them() {
    let names: Vec<String> = (0..17).map(|n| format!("H{n}")).collect();
    let mut text = format!("x = [<<{}]\n", names.join(", <<"));
    for name in &names[..16] {
        text.push_str(&format!("{name}\n"));
    }
    text.push_str("    H16\ny\nH16\n");
    let many = answers(&text);
    assert!(many[17..].iter().all(|&answer| answer == Answer::Keep));
    let long = "A".repeat(80);
    let text = format!("x = <<{long}X\n{long}Y\n    {long}X\ny\n{long}X\nz\n");
    assert!(
        answers(&text)[1..]
            .iter()
            .all(|&answer| answer == Answer::Keep)
    );
}

/// A pass that started at an anchor past the buffer's start stays unsure past the anchors
/// it reads on through.
#[test]
fn past_a_later_anchor_the_pass_stays_unsure() {
    let rope = Rope::from("x\nend\ny z\nend\n  END\n");
    let answers = ruby(
        &rope,
        two(),
        &[Line::Row(2), Line::Row(4)],
        &mut Budget::new(),
    );
    assert_eq!(answers[1], Answer::Keep);
}

/// Whether every line of `text` from `from` to `to` keeps its indentation, and the line
/// after `to` is answered column 0: where a heredoc's body ends as Ruby reads it.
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

/// A heredoc's body is where Ruby reads it: with a terminator in lower case, named in an
/// interpolation, and on the next line though a string goes on past it.
#[test]
fn a_heredoc_s_body_is_where_ruby_reads_it() {
    body_ends_after("x = <<eos\n  eos\nmore\neos\ny\n", 1, 3);
    body_ends_after("y = \"#{<<END}\"\n  END\nmore\nEND\nz\n", 1, 3);
    body_ends_after("y = \"#{<<END}\n  text\nEND\n  more\"\nz\n", 1, 3);
    body_ends_after("y = <<END + \"a\nEND\n  END\nb\"\nz\n", 1, 3);
    // A shift names no heredoc, nor does a singleton class.
    for shift in ["a << b", "@a <<b", "f(1) <<b", "f(\" <<b\")"] {
        let text = format!("x = \"#{{{shift}}}\"\ny\n");
        assert_eq!(answers(&text)[1], column(0), "{shift}");
    }
    assert_eq!(answers("class <<self\ndef x\nend\nend\n")[1], column(2));
}
