//! Tests of Justfiles (ADR 0349): their captures, recipes as Bash or their interpreter's language,
//! joined lines, edits, recipes as defuns, fences, and the grammar's slow case.
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::{Duration, Instant};

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Macro, Property, String,
};
use oso_core::syntax::{DefunKind, Splice};

use super::highlight_tests::{assert_runs, highlighted, runs};
use super::lisp_lua_tests::bytes_read;
use super::tests::{LONG, apply};
use super::{Document, Failure, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

#[track_caller]
fn all_as(document: &Document, text: &str, parts: &[(&str, Option<Highlight>)]) {
    for (part, highlight) in parts {
        let at = text.find(part).expect("a part of the text");
        let classes: Vec<_> = (at..at + part.len())
            .map(|byte| document.highlights().at(byte))
            .collect();
        assert!(
            classes.iter().all(|class| class == highlight),
            "{part:?} as {highlight:?}: {classes:?}"
        );
    }
}

/// Every byte of the first `part` of `text`, a Justfile, is as said.
#[track_caller]
fn check(text: &str, parts: &[(&str, Option<Highlight>)]) {
    all_as(&highlighted(Language::Just, text), text, parts);
}

#[test]
fn justfile_captures() {
    let text = "# a\n\
        set shell := [\"b\"]\n\
        set export := true\n\
        export C := if D == 'e' { env('F') } else { \"g\" } # h\n\
        alias i := j\n\
        import 'k'\n\
        [private]\n\
        l m='n' *O: (p q) && r\n";
    assert_runs(
        &runs(&highlighted(Language::Just, text)),
        &[
            ("# a", Comment),
            ("set", Keyword),
            ("shell", Property),
            ("\"b\"", String),
            ("set", Keyword),
            ("export", Property),
            ("true", Constant),
            ("export", Keyword),
            ("C", Property),
            ("if", Keyword),
            ("D", Property),
            ("'e'", String),
            ("env", Function),
            ("'F'", String),
            ("else", Keyword),
            ("\"g\"", String),
            ("# h", Comment),
            ("alias", Keyword),
            ("i", Function),
            ("j", Function),
            ("import", Keyword),
            ("'k'", String),
            ("private", Macro),
            ("l", Function),
            ("m", Property),
            ("'n'", String),
            ("O", Property),
            ("p", Function),
            ("q", Property),
            ("r", Function),
        ],
    );
}

#[test]
fn recipes_are_bash() {
    check(
        "a:\n    @-if [ $Q = \"b\" ]; then \\\n      make c; fi # d\n    echo \"e\n    cc f\n",
        &[
            ("@-", None),
            ("if", Some(Keyword)),
            ("Q", Some(Property)),
            ("\"b\"", Some(String)),
            ("then", Some(Keyword)),
            ("make", Some(Function)),
            ("fi", Some(Keyword)),
            ("# d", Some(Comment)),
            // An open quote in one line does not spoil the next.
            ("cc", Some(Function)),
        ],
    );
    check(
        "a:\r\n    make \\\r\n      b; cc d\r\n",
        &[("make", Some(Function)), ("cc", Some(Function))],
    );
    // A line another goes on in keeps its `-`; one that starts a command does not.
    check("a:\n    -make \\\n    -b\n", &[("make", Some(Function))]);
    check(
        "A := `make b | cc d`\n",
        &[
            ("`", None),
            ("make", Some(Function)),
            ("cc", Some(Function)),
        ],
    );
}

/// An interpolation keeps Just's colours, and the word after one is no command.
#[test]
fn a_recipes_interpolations_are_justs() {
    check(
        "a:\n    {{cc}} rm \"{{ os() }}/x\" && {{ \"for\" }} b; make {{{{c\n",
        &[
            ("{{", None),
            ("cc", Some(Property)),
            ("}} rm ", None),
            ("\"", Some(String)),
            ("os", Some(Function)),
            ("/x\"", Some(String)),
            ("\"for\"", Some(String)),
            ("make", Some(Function)),
        ],
    );
}

#[test]
fn a_recipe_with_an_interpreter_is_in_its_language() {
    let python = "a:\n    #!/usr/bin/env python3\n    def b():\n\n        return \"{{c}}\"\n\n    if d: pass\n\ne:\n    make f\n";
    check(
        python,
        &[
            ("#!/usr/bin/env python3", Some(Comment)),
            ("def", Some(Keyword)),
            ("return", Some(Keyword)),
            ("c", Some(Property)),
            ("if", Some(Keyword)),
            ("make", Some(Function)),
        ],
    );
    let document = highlighted(Language::Just, python);
    let at = python.find("b()").unwrap();
    assert_eq!(document.highlights().at(at), Some(Function));
    // Bash reads the whole recipe, so that an `if` goes over its lines.
    check(
        "a:\n    #!/usr/bin/env bash\n    if b; then\n      make c\n    fi\n",
        &[("then", Some(Keyword)), ("fi", Some(Keyword))],
    );
    // One oso does not parse.
    check(
        "a:\n    #!/usr/bin/awk -f\n    if for\n",
        &[("if for", None)],
    );
}

/// Edits end in the colours of a fresh parse: a line's end that joins the next, and one that
/// no longer does.
#[test]
fn joined_lines_follow_edits() {
    let mut text = Rope::from("a:\n    make b\n    if c\n    -cc d");
    let mut document = highlighted(Language::Just, &text.to_string());
    let mut queries = Queries::new();
    let end = "a:\n    make b".len();
    let second = "a:\n    make b \\\n    if c".len();
    for (start, old_len, new) in [
        (end, 0, " \\"),
        (second, 0, " \\"),
        (end, 2, ""),
        (second - 2, 2, ""),
        (3, 4, ""),
        (3, 0, "    #!/usr/bin/env python\n    "),
        (3, 30, ""),
    ] {
        let splice = Splice {
            start,
            old_len,
            new_len: new.len(),
        };
        text = apply(&text, &[(splice, new.to_owned())]);
        document.edit(&[splice], &text);
        let done = document.highlight(&mut queries, &[], LONG, wall);
        assert_eq!(done, Highlighted::Done);
        let now = text.to_string();
        assert_eq!(
            runs(&document),
            runs(&highlighted(Language::Just, &now)),
            "{now:?}"
        );
    }
}

/// Joined lines past the limits keep Just's colours, and their command is plain.
#[test]
fn long_joined_lines_are_plain() {
    for (word, words, class) in [
        (" \\\n    dddd", 100, Some(Function)),
        (" \\\n    dddd", 3000, None),
        (" {{d}}", 100, Some(Function)),
        (" {{d}}", 1100, None),
    ] {
        let text = format!("a:\n    make {{{{b}}}}{}\nc:\n", word.repeat(words));
        check(
            &text,
            &[
                ("make", class),
                ("b", Some(Property)),
                ("c", Some(Function)),
            ],
        );
    }
}

#[test]
fn justfile_fences_take_its_grammar() {
    for tag in ["just", "Justfile"] {
        let text = format!("Text.\n\n```{tag}\na:\n    make {{{{c}}}}\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert_runs(&runs, &[("a", Function), ("c", Property)]);
    }
}

/// A recipe starts after its attributes, and ends with its last line.
#[test]
fn a_justfiles_defuns_are_its_recipes() {
    let text = "a := b\n[private]\n[doc('x')]\n# c\n@d e='f': g\n\nh:\n    i\n\n    j {{k}}\n\n\nl:\n    -\n# m\nn: o\n    p";
    let document = highlighted(Language::Just, text);
    let found: Vec<_> = document
        .defuns()
        .iter()
        .map(|defun| {
            assert_eq!(defun.kind, DefunKind::Function);
            (&text[defun.name.clone()], &text[defun.range.clone()])
        })
        .collect();
    assert_eq!(
        found,
        [
            ("d", "@d e='f': g"),
            ("h", "h:\n    i\n\n    j {{k}}"),
            ("l", "l:\n    -"),
            ("n", "n: o\n    p"),
        ]
    );
}

/// Crafted texts on which the lexer reads on from many places, or lines are gathered again and
/// again: a byte is read a bounded number of times, however long the text is. The scanner asks
/// for its column in a recipe, which reads the line again from its start, so that many
/// interpolations on one line cost the square of its length; no line here is long, as oso
/// highlights no file with one over 16 KiB.
#[test]
fn crafted_justfiles_are_read_a_bounded_number_of_times() {
    for atom in [
        "a:", "{{", "{{b}}", "{{{{", "{", "(", "[", "`", "'''", "\"", "f'{{", "if a {", "\\",
        "b \\", "a:\n", "[a]", "",
    ] {
        let line = format!("{atom}\n    ");
        let read = |bytes: usize| {
            bytes_read(
                Language::Just,
                &format!("a:\n    b\n    {}", line.repeat(bytes / line.len())),
            )
        };
        let (short, long) = (read(8 << 10), read(16 << 10));
        assert!(long <= 3 * short, "{atom:?}: {short}, then {long}");
    }
}

/// An unclosed bracket after a few closed parts, and then lines of one word, cost the grammar the
/// square of their number: the parse limits stop it between slices, and the file stays plain
/// (ADR 0349).
#[test]
fn an_unclosed_bracket_before_many_lines_is_stopped() {
    let sum = format!("('a'{}", " + 'a'".repeat(100));
    for open in ["f'{{a}}{{a", sum.as_str()] {
        let text = format!("x := {open}\n{}", "y\n".repeat(32_000));
        let mut document = Document::new(Language::Just, Rope::from(text.as_str()));
        document.limits.0 = Duration::from_millis(300);
        let mut queries = Queries::new();
        let mut longest = Duration::ZERO;
        let done = loop {
            let start = Instant::now();
            let done = document.highlight(&mut queries, &[], Duration::from_millis(20), wall);
            longest = longest.max(start.elapsed());
            if done != Highlighted::Paused {
                break done;
            }
        };
        assert_eq!(done, Highlighted::Failed(Failure::TooSlow), "{open}");
        // Far more than a slice, for a debug build on a loaded machine.
        assert!(longest < Duration::from_secs(1), "{open}: {longest:?}");
    }
}
