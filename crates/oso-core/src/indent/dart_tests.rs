//! Tests of Dart's rules (ADR 0343): text as `dart format` writes it is a fixed point of them,
//! asked as a whole and line by line (its tables are `formatted`'s), new lines, strings and
//! comments, what the rules leave to the person, and the answer past the budget.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

mod formatted;

use super::pass::measure;
use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style, dart};
use crate::display_map::TabWidth;
use crate::rope::Rope;

/// Two spaces a level, as `dart format` writes.
fn two() -> Settings {
    Settings::new(2, Style::Spaces, 8).unwrap()
}

/// The rows of `text` whose answer is a column other than the one they have, with the answer:
/// every line asked in one pass, and each alone.
fn wrong(settings: Settings, text: &str) -> Vec<(usize, usize)> {
    let rope = Rope::from(text);
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let mut budget = Budget::with_limit(rope.len() + lines.len() * LINE_COST + LINE_LOOKBACK);
    let together = dart(&rope, settings, &lines, &mut budget);
    assert!(!budget.is_spent(), "the budget ran out");
    let alone = lines
        .iter()
        .map(|&line| dart(&rope, settings, &[line], &mut Budget::new())[0]);
    text.split('\n')
        .zip(together.into_iter().zip(alone))
        .enumerate()
        .flat_map(|(row, (line, (together, alone)))| {
            let written = measure(line, TabWidth::default());
            [together, alone].into_iter().filter_map(move |answer| {
                let Answer::Column(column) = answer else {
                    return None;
                };
                (!written.blank && column != written.column).then_some((row, column))
            })
        })
        .collect()
}

#[track_caller]
fn fixed(text: &str) {
    assert_eq!(wrong(two(), text), [], "{text}");
}

/// The answer for a new line where `|` is in `marked`.
fn new_line(marked: &str) -> Answer {
    let at = marked.find('|').unwrap();
    let rope = Rope::from(marked.replacen('|', "", 1).as_str());
    dart(&rope, two(), &[Line::New(at)], &mut Budget::new())[0]
}

#[test]
fn strings_and_what_is_in_them() {
    fixed(
        r##"void f() {
  print('brackets ( [ { and "quotes"');
  print("it's ${names.map((n) => '{$n').join("}")} {");
  print(r'raw \');
  print(r"$x ${");
  log(
    'one '
    'two',
  );
  log(
    'format',
    'one '
        'two',
  );
  final a =
      'one '
      'two';
  final sql = '''
select {
   from ( ${call(1, [2])}
''';
  final raw = r"""
  ${ not code ''' {
""";
  final b = '${call(
    1,
  )} {';
  done();
}
"##,
    );
    let text = "f() {\n  a = '''\nx {\n    y\n''';\n}\n";
    let rope = Rope::from(text);
    let rows: Vec<_> = (0..6).map(Line::Row).collect();
    let (keep, at) = (Answer::Keep, Answer::Column);
    assert_eq!(
        dart(&rope, two(), &rows, &mut Budget::new()),
        [at(0), at(2), keep, keep, keep, at(0)]
    );
}

#[test]
fn comments_hold_no_code() {
    fixed(
        r#"/*
 * A nested /* { */ comment (
 */
void f() {
  // if (a) {
  a(); // {
  /* [ */ b();
  /* one
  /* two */
  three { */
  call(
    // The first.
    1,
    // The end.
  );
  x
      .a()
      // Then b.
      .b();
  final c = d + // {
      e;
}

/// Doc {
void g() {}
"#,
    );
}

#[test]
fn a_new_line_goes_where_its_text_would() {
    let cases = [
        ("f() {|", 2),
        ("f() {|}", 0),
        ("f(|", 2),
        ("f(a, |b)", 4),
        ("f() {\n  x = [|", 4),
        ("f() {\n  x =|", 6),
        ("f() {\n  x =\n      a +|", 6),
        ("f() {\n  return a &&|", 6),
        ("f() =>|", 4),
        ("f() {\n  a();|", 2),
        ("f() {\n  a()|\n", 6),
        ("f() {\n  a|.b()", 6),
        ("f() {\n  a|..b()", 4),
        ("f() {\n  if (a)|", 4),
        ("f() {\n  if (a) {\n    b();\n  }|", 2),
        ("f() {\n  switch (a) {|", 4),
        ("f() {\n  switch (a) {\n    case 1:|", 6),
        ("f() {\n  switch (a) {\n    case 1:\n      b();|", 6),
        ("f() {\n  switch (a) {\n    case 1:\n      b();|case 2:", 4),
        ("f() {\n  x = switch (a) {\n    1 =>|", 6),
        ("f() {\n  x = switch (a) {\n    1 => 2,|", 4),
        ("class A {\n  @override|", 2),
        ("f(\n  a,|", 2),
        ("f(\n  child: B(|", 4),
        ("f(\n  a, {|", 2),
        ("enum E {\n  a,|", 2),
        ("enum E {\n  a;\n  int b,|", 6),
    ];
    for (marked, column) in cases {
        assert_eq!(new_line(marked), Answer::Column(column), "{marked:?}");
    }
    assert_eq!(new_line("a = '''|"), Answer::Keep);
}

#[test]
fn comparisons_open_no_types() {
    fixed(
        r#"void f() {
  for (var i = 0; i < n; i++) {
    a(i <= n, i >> 2, b<int>(c), d < e);
  }
  if (a < b && c > d) {
    e();
  }
  final x = a<b;
  g();
  h(a<b);
  i();
}

bool operator <(A other) {
  return true;
}

bool operator ==(Object other) {
  return other is A && other.b == b;
}
"#,
    );
}

#[test]
fn another_indentation_size_counts_the_same_levels() {
    let four = Settings::new(4, Style::Spaces, 8).unwrap();
    let text = "f() {\n    a(\n        b,\n    );\n    x =\n            1;\n    c\n        ..d()\n        \
                ..e();\n    y = a\n            ? 1\n            : 2;\n}\n";
    assert_eq!(wrong(four, text), []);
}

/// Shapes `dart format` writes that a pass forward cannot tell: what comes later moves an
/// earlier line (ADR 0343, "Step 3"). A rule that comes to cover one takes it off this list.
#[test]
fn what_needs_a_look_ahead_is_left_to_the_person() {
    let cases: [(&str, &[(usize, usize)]); 4] = [
        // An operand split before a looser operator.
        (
            "x =\n    a ==\n            b &&\n    c;\n",
            &[(2, 4), (2, 4)],
        ),
        (
            "f(\n      a,\n    )\n    .b()\n    .c();\n",
            &[(1, 2), (1, 2), (2, 0), (2, 0)],
        ),
        // A group whose operator splits inside another's operand.
        ("if ((a ||\n        b) &&\n    c) {}\n", &[(1, 4), (1, 4)]),
        // A comment before a cascade.
        ("a\n  // b\n  ..c();\n", &[(1, 4), (1, 4)]),
    ];
    for (text, expected) in cases {
        assert_eq!(wrong(two(), text), expected, "{text}");
    }
}

#[test]
fn an_unfinished_line_ends_at_the_next_item() {
    // The class at column 0 starts afresh, whatever the function before left open.
    let text = "f() {\n  a(b, [\n\nclass C {\n  int x = 1;\n}\n";
    let rope = Rope::from(text);
    let rows = [Line::Row(4), Line::Row(5)];
    assert_eq!(
        dart(&rope, two(), &rows, &mut Budget::new()),
        [Answer::Column(2), Answer::Column(0)]
    );
    // Closers with nothing open end no more than there is.
    assert_eq!(new_line(")]}|"), Answer::Column(0));
}

#[test]
fn past_the_budget_and_the_depth_a_new_line_follows_the_one_before() {
    let deep = "f(\n".repeat(400);
    let rope = Rope::from(format!("{deep}    g(").as_str());
    let answer = dart(&rope, two(), &[Line::New(rope.len())], &mut Budget::new());
    assert_eq!(answer, [Answer::Column(6)]);
    let rope = Rope::from("f() {\n  g(\n");
    let mut none = Budget::with_limit(0);
    let lines = [Line::Row(1), Line::New(10)];
    let answers = dart(&rope, two(), &lines, &mut none);
    assert_eq!(answers, [Answer::Keep, Answer::Column(4)]);
}

#[test]
fn levels_past_the_most_kept_do_not_go_deeper() {
    let mut text = String::from("x");
    for _ in 0..2000 {
        text.push_str(" =\ny");
    }
    let rope = Rope::from(text.as_str());
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let answers = dart(&rope, two(), &lines, &mut Budget::new());
    assert_eq!(answers.len(), lines.len());
    assert_eq!(answers.last(), answers.get(answers.len() - 2));
}
