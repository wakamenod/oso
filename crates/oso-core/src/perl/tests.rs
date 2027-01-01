//! Tests of the Perl reader (ADR 0391): code, what a `/` is, quoted texts, heredocs, POD, what is being typed, and what an
//! outline lists.
//!
//! Must not depend on: anything but the reader.

use std::time::Duration;

use proptest::prelude::*;

use super::Token::*;
use super::*;
use crate::test_time::costs_its_length;

/// Each piece of `text`, but signs and brackets, with what it is.
fn pieces(text: &str) -> Vec<(&str, Token)> {
    let mut state = State::default();
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        let mut end = 0;
        state.read(line, |range, token| {
            assert!(end <= range.start && range.start < range.end, "{line:?}");
            end = range.end;
            out.push((&line[range], token));
        });
    }
    out.retain(|(_, token)| !matches!(token, Sign | Open(_) | Close(_)));
    out
}

/// The strings in `text`.
fn strings(text: &str) -> Vec<&str> {
    let strings = pieces(text)
        .into_iter()
        .filter(|(_, token)| *token == String);
    strings.map(|(piece, _)| piece).collect()
}

fn listed(text: &str) -> Vec<(&str, &str)> {
    let (mut state, mut open, mut found, mut start) = (State::default(), Vec::new(), Vec::new(), 0);
    for line in text.split_inclusive('\n') {
        state.read_definitions((start, line), &mut open, |one| found.push(one));
        start += line.len();
    }
    found.extend(open);
    found.sort_by_key(|one| (one.range.start, usize::MAX - one.range.end));
    (found.iter())
        .map(|one| (&text[one.name.clone()], &text[one.range.clone()]))
        .collect()
}

#[test]
fn code() {
    assert_eq!(
        pieces(
            "#!/usr/bin/perl\nuse strict; package Sea::Port v1.2;\nmy ($x, @y) = (1_000.5e-3, a => 0x1F);\nsub new { bless {}, shift }\nprint STDERR foo($x), Sea::Port->new->depth unless -e $file && $h{key};\n"
        ),
        [
            ("#!/usr/bin/perl", Comment),
            ("use", Keyword),
            ("strict", Type),
            ("package", Definition),
            ("Sea::Port", Package),
            ("v1.2", Number),
            ("my", Keyword),
            ("$x", Variable),
            ("@y", Variable),
            ("1_000.5e-3", Number),
            ("a", Key),
            ("0x1F", Number),
            ("sub", Definition),
            ("new", Defined),
            ("bless", Function),
            ("shift", Function),
            ("print", Function),
            ("STDERR", Constant),
            ("foo", Function),
            ("$x", Variable),
            ("Sea::Port", Type),
            ("new", Function),
            ("depth", Function),
            ("unless", Keyword),
            ("-e", Function),
            ("$file", Variable),
            ("$h", Variable),
            ("key", Key),
        ]
    );
}

#[test]
fn a_slash_divides_or_starts_a_pattern() {
    for divides in [
        "$a / $b / 2",
        "10 / 2 / 1",
        "$h{a} / $h{b} / 3",
        "$x[1] / 2 / 3",
        "foo($x) / 2 / 3",
        "shift / 2 / 3",
        "time / 60 / 60",
        "$o->s / 2 / 3",
        "$o->length / 2 / 3",
        "$a // $b // 1",
        "size / 2 / 3",
        "($a) / 2; $b = 1 / 2",
    ] {
        assert!(strings(divides).is_empty(), "{divides}");
    }
    for (text, pattern) in [
        ("if (/a b/) {}", "/a b/"),
        ("$x =~ /a\\/b/gi;", "/a\\/b/gi"),
        ("split /,/, $x", "/,/"),
        ("grep { /x/ } @y", "/x/"),
        ("return /x/ ? 1 : 2", "/x/"),
        ("$a and /x/", "/x/"),
        ("!/x/", "/x/"),
        ("has_one /x/", "/x/"),
    ] {
        assert_eq!(strings(text), [pattern], "{text}");
    }
    // After a word, one with no end on its line divides; where a value must come it goes on.
    assert_eq!(strings("return / 2;\n'a'\n"), ["'a'"]);
    assert_eq!(strings("$y = /\n a\n /x; 1;\n"), ["/", "a", "/x"]);
    assert_eq!(strings("$x =~ /\n a # '\n/x; 1;\n"), ["/", "a # '", "/x"]);
}

#[test]
fn quoted_texts() {
    for text in [
        "q{a{b}c}",
        "qq(a (b) \\) c)",
        "qw/a b/",
        "q'a'",
        "qx<a>",
        "q#a#",
        "m{a/b}xms",
        "qr/a/i",
        "s/a/b/ge",
        "s|a|/|",
        "s{a} {b}x",
        "s{a}\n  {b}",
        "tr/a-z/A-Z/r",
        "y/a/b/",
        "s,a/b,c,g",
        "qw,a b,",
        "$x =~ tr\n[a]\n[b]",
        "\"a \\\" b\"",
        "'a\nb'",
        "`ls`",
    ] {
        let found = strings(text).concat();
        let bare = |text: &str| text.replace([' ', '\n'], "");
        assert_eq!(
            bare(&found),
            bare(text.trim_start_matches("$x =~")),
            "{text}"
        );
        let after = format!("{text}; $z");
        assert_eq!(pieces(&after).last(), Some(&("$z", Variable)), "{text}");
    }
    for text in [
        "$h{s} = $h{y}",
        "(s => 1, y => 2, q => 3)",
        "$o->m / 2",
        "-s $file",
        "$s / $y",
        "sub y { 1 }",
        "&q(1)",
        "$q{1}",
        "y = 2",
        "tr;",
    ] {
        assert!(strings(text).is_empty(), "{text}: {:?}", strings(text));
    }
    assert_eq!(
        pieces("Old'name $x"),
        [("Old'name", Type), ("$x", Variable)]
    );
    // A quote's sign in a variable's name is none.
    assert_eq!(strings("$' $\" $/ $# @{$x} $$ $$y ${^W} $; 'a'"), ["'a'"]);
}

#[test]
fn heredocs() {
    let text = "f(<<A, << \"B c\", 1);\n a '\nA\n$b\n B c\nB c\n$x = <<~'D';\n   e\n   D\n$y << 2; $y <<E\n";
    assert_eq!(
        pieces(text),
        [
            ("f", Function),
            ("<<A", Heredoc),
            ("<< \"B c\"", Heredoc),
            ("1", Number),
            ("a '", String),
            ("A", Heredoc),
            ("$b", String),
            ("B c", String),
            ("B c", Heredoc),
            ("$x", Variable),
            ("<<~'D'", Heredoc),
            ("e", String),
            ("D", Heredoc),
            ("$y", Variable),
            ("2", Number),
            ("$y", Variable),
            ("<<E", Heredoc),
        ]
    );
    // A template's `<<name>>` is none, nor is a fifth on one line.
    assert_eq!(pieces("<<name>>\n$x\n").last(), Some(&("$x", Variable)));
    let text = "<<A . <<B . <<C . <<D . <<E\nA\nB\nC\nD\n$x\n";
    assert_eq!(pieces(text).last(), Some(&("$x", Variable)));
}

#[test]
fn pod_formats_and_the_end() {
    let text = "$a;\n=head1 NAME and so\n\nText $x\n\n=cut\n$b\n=cut;\nformat STDOUT =\n@<< ' @>>\n$c\n.\n$d;\n__END__\n$e\n=head2 F\n";
    assert_eq!(
        pieces(text),
        [
            ("$a", Variable),
            ("=head1", Pod),
            ("NAME and so", Heading(1)),
            ("Text $x", Pod),
            ("=cut", Pod),
            ("$b", Variable),
            ("=cut;", Pod),
            ("format", Keyword),
            ("@<< ' @>>", String),
            ("$c", String),
            (".", String),
            ("$d", Variable),
            ("__END__", Keyword),
            ("$e", Pod),
            ("=head2", Pod),
            ("F", Heading(2)),
        ]
    );
}

/// A pattern that is open ends with the next declaration; what holds code as text does not.
#[test]
fn a_wrong_guess_ends_soon() {
    for open in ["$x =~ /a", "s{a", "tr/a", "y|", "m{"] {
        let text = format!("{open}\nb\nsub c {{ $d }}\n");
        assert_eq!(pieces(&text).last(), Some(&("$d", Variable)), "{open}");
        let text = format!("{open}\n=head1 B\n\n=cut\n$d\n");
        assert_eq!(pieces(&text).last(), Some(&("$d", Variable)), "{open}");
    }
    for open in ["q{", "print <<A;", "'"] {
        let text = format!("{open}\nsub c {{ $d }}\n");
        assert_eq!(pieces(&text).last().unwrap().1, String, "{open}");
    }
}

#[test]
fn an_outline_has_packages_subs_and_headings() {
    let text = "package A;\n=head1 N\n\nText\n\n=cut\nsub f { if (1) { } }\nsub g;\nsub h($x) { my $y = sub { 1 }; }\npackage B { sub i { } }\npackage C::D 1.0;\n1;\n";
    assert_eq!(
        listed(text),
        [
            (
                "A",
                "package A;\n=head1 N\n\nText\n\n=cut\nsub f { if (1) { } }\nsub g;\nsub h($x) { my $y = sub { 1 }; }"
            ),
            ("N", "=head1 N\n\nText\n\n=cut"),
            ("f", "sub f { if (1) { } }"),
            ("g", "sub g;"),
            ("h", "sub h($x) { my $y = sub { 1 }; }"),
            ("B", "package B { sub i { } }"),
            ("i", "sub i { }"),
            ("C::D", "package C::D 1.0;\n1;"),
        ]
    );
}

/// Each opener that never closes, again and again, on one line and on many.
#[test]
fn a_text_costs_its_length() {
    for part in [
        "a ",
        "/",
        " /a",
        "$x /",
        "q{",
        "s{a}",
        "s/",
        "m{",
        "tr/a",
        "\"",
        "'",
        "<<A ",
        "<<",
        "<",
        "{",
        "}",
        "$",
        "$$",
        "$#",
        "${",
        "@",
        "%",
        "&",
        "*",
        "-e ",
        "=pod ",
        "=",
        "sub ",
        "sub a(",
        "package ",
        "format A =",
        "__END__",
        "x",
        "::",
        "a::",
        "1.",
        "\\",
        "é",
        "#",
    ] {
        for broken in ["", "\n"] {
            let text = |half: usize| format!("{part}{broken}").repeat(400_000 / part.len() / half);
            costs_its_length(
                Duration::from_secs(2),
                format!("{part:?} {broken:?}"),
                text,
                |text| listed(text).len(),
            );
        }
    }
}

proptest! {
    /// Whatever a text holds, its pieces ascend, are apart and end on characters.
    #[test]
    fn pieces_are_whole_and_in_order(
        parts in prop::collection::vec(prop::sample::select(vec![
            "a", "{", "}", "[", "]", "(", ")", "$", "@", "%", "&", "*", "/", "\\", "'", "\"", "`", "#", "<", "<<", "<<A", "<<~\"B\"", "A", "B", "=", "=head1 C", "=cut", "=~",
            "=>", "->", "-", "q", "qw", "s", "tr", "y", "m", "x", "sub ", "package ", "format D =", ".", "::", "1", ";", ",", "|", " ", "\n", "\n\n", "é", "__END__",
        ]), 0..40)
    ) {
        let text = parts.concat();
        prop_assert!(pieces(&text).len() <= text.len());
        for (name, whole) in listed(&text) {
            prop_assert!(whole.contains(name));
        }
    }
}
