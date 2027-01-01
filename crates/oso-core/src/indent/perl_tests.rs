//! Tests of Perl's indentation rules (ADR 0391): a file that must reindent to itself, also from flat text, lines that keep
//! their shape, what never moves, new lines, that a second time moves nothing, and long texts in time.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use proptest::prelude::*;

use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style, perl};
use crate::rope::Rope;
use crate::test_time::within;

fn four() -> Settings {
    Settings::new(4, Style::Spaces, 8).unwrap()
}

fn answers(text: &str) -> Vec<Answer> {
    let rope = Rope::from(text);
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let mut budget = Budget::with_limit(rope.len() + lines.len() * LINE_COST + LINE_LOOKBACK);
    let answers = perl(&rope, four(), &lines, &mut budget);
    assert!(!budget.is_spent(), "the budget ran out");
    answers
}

/// `text` as a save leaves it.
fn moved(text: &str) -> String {
    let lines = text.split('\n').zip(answers(text));
    let lines = lines.map(|(line, answer)| match answer {
        Answer::Column(column) if !line.trim().is_empty() => " ".repeat(column) + line.trim_start(),
        _ => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[track_caller]
fn goes(before: &str, after: &str) {
    let found = moved(before);
    assert!(found == after, "found:\n{found}\nwanted:\n{after}");
    assert_eq!(moved(after), after, "a second time");
}

/// Every line of it goes by level, so that it comes from flat text too.
const BY_LEVEL: &str = r#"package Sea::Port;
use strict;

my %kinds = (
    quay => 1,
    pier => [
        'a', 'b',
        'c',
    ],
    dock => {
        depth => 2,
    },
);

sub new {
    my ($class, %args) = @_;
    my $self = bless {
        %args,
        kind => 'quay',
    }, $class;
    return $self;
}

sub depth
{
    my $self = shift;
    if ($self->{name} eq '}') {
        return 0;
    } elsif ($_[0]) {
        print "a {";
    }
    else {
        foo($self->{list}[0]);
    }
    foreach my $x (@_) {
        next unless $x;
    }
    while (1) { last; }
    my @deep = map {
        my $y = $_;
        $y + 1;
    } grep { $_ } @_;
    my $code = sub {
        my $z = shift;
        return $z;
    };
    eval {
        $code->(1);
    };
    do {
        $code->();
    } while ($x);
    {
        local $_ = 1;
    }
    call(
        1,
        sub {
            2;
        },
    );
    return 1;
}

package Sea::Pier {
    sub new { 1 }
}

1;
"#;

#[test]
fn a_file_by_level_comes_from_flat_text() {
    goes(BY_LEVEL, BY_LEVEL);
    let flat: Vec<_> = BY_LEVEL.split('\n').map(str::trim_start).collect();
    goes(&flat.join("\n"), BY_LEVEL);
}

/// A line that goes on keeps its distance from its statement's first, and goes with it.
#[test]
fn what_goes_on_keeps_its_shape() {
    goes(
        "sub a {\n  my $x = $y\n         ? 1\n         : 2;\n  foo($x,\n      $y);\n  my ($p,\n      $q) = @_;\n  return $a\n    && $b;\n}\n",
        "sub a {\n    my $x = $y\n           ? 1\n           : 2;\n    foo($x,\n        $y);\n    my ($p,\n        $q) = @_;\n    return $a\n      && $b;\n}\n",
    );
    goes(
        "my $x =\n[\n  1,\n];\nfoo(1); # a\n        # b\n  # c\n",
        "my $x =\n[\n    1,\n];\nfoo(1); # a\n        # b\n  # c\n",
    );
    goes(
        "{\n  a => 1,\n  'b' => [\n    2,\n  ],\n}\n",
        "{\n    a => 1,\n    'b' => [\n        2,\n    ],\n}\n",
    );
    goes(
        "my %x = (\n       9 => 1,\n      10 => 2,\n  3,\n2,\n  );\n",
        "my %x = (\n    9 => 1,\n   10 => 2,\n    3,\n    2,\n);\n",
    );
    // A table that a program wrote.
    let text = "my $x =\n[\n    [\n1,\n 2, # a\n[ 3 ],\n    ],\n    [\n4,\n    ],\n];\n";
    goes(text, text);
    // One that stands no deeper goes one level in.
    goes(
        "my $x =\n$y\n. $z;\n$w;\n",
        "my $x =\n    $y\n    . $z;\n$w;\n",
    );
}

#[test]
fn texts_pod_and_comments_at_the_edge_stay() {
    for kept in [
        "print <<A, 1;\n  sub b {\n}\n      A\nA",
        "print(<<A,\n  b (\nA\n      1);",
        "print <<~A;\n   b\n  A",
        "my @x = qw(\n a\n     b\n );",
        "my $x = 'a\n  {\n ';",
        "$x =~ s{\n  a {2}\n }{b}x;",
    ] {
        let text = format!("sub a {{\n    {kept}\n    1;\n}}\n");
        goes(&text, &text);
    }
    let text = "sub a {\n#   old();\n    # New.\n    b();\n\n=head1 C\n\n   Text {\n\n=cut\n\n    OUTER: for (1) { }\nINNER: for (1) { }\n    d();\n}\n__END__\n  e {\n f\n";
    goes(text, text);
    let text = "format STDOUT =\n  @<< {\n$a\n.\nb();\n";
    goes(text, text);
}

/// A pass for one line starts at a `sub` at column 0, and knows whether that stands in a text.
#[test]
fn a_line_of_a_heredoc_that_looks_like_code_stays_alone_too() {
    let text = "print <<A;\nsub b {\n  c;\n      d;\n}\nA\nsub e {\n  f;\n}\n";
    let rope = Rope::from(text);
    for (row, answer) in [(2, Answer::Keep), (3, Answer::Keep), (7, Answer::Column(4))] {
        let found = perl(&rope, four(), &[Line::Row(row)], &mut Budget::new());
        assert_eq!(found, [answer], "{row}");
    }
}

#[test]
fn a_new_line_goes_where_the_rules_say() {
    for (text, at) in [
        ("sub a {|", 4),
        ("sub a {|}", 0),
        ("sub a|{", 0),
        ("if ($a) {\n    b();|", 4),
        ("if ($a) {\n    b();\n}|", 0),
        ("my %a = (|", 4),
        ("my %a = (\n    b => 1,|", 4),
        ("my %a = (\n    b => 1,|)", 0),
        ("foo($a,|", 4),
        ("foo($a,\n  $b,|", 2),
        ("my $a =|", 4),
        ("my $a = $b\n  + 1|", 2),
        ("a();|", 0),
        ("print <<A;\n   b|", 3),
        ("my $a = sub {|", 4),
    ] {
        let at_text = text.find('|').unwrap();
        let rope = Rope::from(text.replace('|', "").as_str());
        let answer = perl(&rope, four(), &[Line::New(at_text)], &mut Budget::new())[0];
        assert_eq!(answer, Answer::Column(at), "{text:?}");
    }
}

#[test]
fn a_long_text_is_read_in_time() {
    for (case, text) in [
        ("blocks", "sub a {\n  b($c,\n 1);\n}\n".repeat(20_000)),
        ("steps", "{\n".repeat(80_000)),
        ("braces", "{".repeat(1 << 20)),
        ("quotes", "q{".repeat(1 << 19)),
        ("slashes", "$x / ".repeat(1 << 18)),
    ] {
        within(Duration::from_secs(5), case, || answers(&text));
    }
}

proptest! {
    /// Whatever a file holds, a second save moves nothing, and a save changes blanks at lines' starts alone.
    #[test]
    fn a_second_time_moves_nothing(
        lines in prop::collection::vec((0..7usize, prop::sample::select(vec![
            "sub a {", "sub a", "{", "}", "b();", "b(", ")", "c,", "", "# d", "if ($e) {", "} else {", "my $f = (", ");", "$g = {", "};", "map {", "} @h;", "+ 1", "$i{", "[",
            "]", "q{", "print <<A;", "A", "=head1 B", "=cut", "LABEL: for (1) {", "'", "$x =~ /a", "sub {", "__END__", "package B;", "=> 1,", "return",
        ])), 0..30)
    ) {
        let text: Vec<_> = lines.iter().map(|(blanks, line)| " ".repeat(*blanks) + line).collect();
        let text = text.join("\n");
        let once = moved(&text);
        prop_assert_eq!(moved(&once), once.clone());
        prop_assert!(once.split('\n').map(str::trim_start).eq(text.split('\n').map(str::trim_start)));
    }
}
