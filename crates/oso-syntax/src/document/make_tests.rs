//! Tests of Makefiles (ADR 0349): their captures, the recipes Bash's grammar paints around Make's
//! own variables, a last line with no line break, edits, rules, fences, and crafted text.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{self, Comment, Function, Keyword, Property, String};
use oso_core::syntax::{DefunKind, Splice};

use super::highlight_tests::{assert_runs, highlighted, runs};
use super::lisp_lua_tests::bytes_read;
use super::tests::{LONG, apply};
use super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

/// Every byte of the first `part` of `text`, a Makefile, is as said.
#[track_caller]
fn check(text: &str, parts: &[(&str, Option<Highlight>)]) {
    all_as(&highlighted(Language::Make, text), text, parts);
}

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

#[test]
fn makefile_captures() {
    let text = "# a\n\
        CC := gcc $(FLAGS) # b\n\
        override X += ${Y:.c=.o}\n\
        export P Q\n\
        ifeq ($(CC),\"d\")\n\
        -include $(wildcard *.mk)\n\
        else\n\
        endif\n\
        define run\n\
        echo $(1)\n\
        endef\n\
        .PHONY: all\n\
        all lib/$(N).a: e.o | f\n";
    assert_runs(
        &runs(&highlighted(Language::Make, text)),
        &[
            ("# a", Comment),
            ("CC", Property),
            ("FLAGS", Property),
            ("# b", Comment),
            ("override", Keyword),
            ("X", Property),
            ("Y", Property),
            ("export", Keyword),
            ("P", Property),
            ("Q", Property),
            ("ifeq", Keyword),
            ("CC", Property),
            ("\"d\"", String),
            ("-include", Keyword),
            ("wildcard", Function),
            ("else", Keyword),
            ("endif", Keyword),
            ("define", Keyword),
            ("run", Function),
            ("endef", Keyword),
            (".PHONY", Keyword),
            ("all", Function),
            ("lib/", Function),
            ("N", Property),
            (".a", Function),
        ],
    );
}

#[test]
fn recipes_are_bash() {
    let text = "a:\n\t@-if [ $$Q = \"b $${R}\" ]; then \\\n\t  make c; fi # d\n\t+for\n";
    check(
        text,
        &[
            ("@-", None),
            ("if", Some(Keyword)),
            ("$$", None),
            ("Q", Some(Property)),
            ("\"b ", Some(String)),
            ("R", Some(Property)),
            ("then", Some(Keyword)),
            ("make", Some(Function)),
            ("fi", Some(Keyword)),
            ("# d", Some(Comment)),
        ],
    );
    check("a: b ; make c\n", &[("make", Some(Function))]);
    check("A != make c\n", &[("make", Some(Function))]);
    check(
        "a:\r\n\tmake b\r\n\tcc d\r\n",
        &[("make", Some(Function)), ("cc", Some(Function))],
    );
    // `$$(` is a command's, and `$$1` a parameter.
    check(
        "a:\n\tx=$$(date); awk $$1\n",
        &[
            ("date", Some(Function)),
            ("awk", Some(Function)),
            ("1", Some(Property)),
        ],
    );
}

/// Make's own variables and calls keep their colours, and the word after one is no command.
#[test]
fn a_recipes_variables_are_makes() {
    check(
        "a:\n\t$(CC) -c $< -o $@ && $(Q)rm \"$(OUT)/x\"\n",
        &[
            ("$(", None),
            ("CC", Some(Property)),
            (") -c ", None),
            ("$<", Some(Property)),
            (" -o ", None),
            ("$@", Some(Property)),
            ("Q", Some(Property)),
            ("rm", Some(Function)),
            ("\"", Some(String)),
            ("OUT", Some(Property)),
            ("/x\"", Some(String)),
        ],
    );
    // A call named as a word of the shell's.
    check(
        "a:\n\t$(if $(B),c,d) e; make f\n",
        &[
            ("if", Some(Function)),
            ("B", Some(Property)),
            (",c,d) e", None),
            ("make", Some(Function)),
        ],
    );
}

#[test]
fn a_shell_call_is_bash_wherever_it_is() {
    for text in [
        "A := $(shell make b | $(C) $$d)\n",
        "A := $(sort $(shell make b | $(C) $$d))\n",
        "a:\n\techo $(shell make b | $(C) $$d) e\n",
    ] {
        check(
            text,
            &[
                ("shell", Some(Function)),
                ("make", Some(Function)),
                (" b | $(", None),
                ("C", Some(Property)),
                ("d", Some(Property)),
            ],
        );
    }
    // One in a recipe's joined lines, below the line that starts it.
    let text = "a:\n\techo \\\n\t  $(shell make b)\n";
    let mut document = highlighted(Language::Make, text);
    let splice = Splice {
        start: text.find("b)").unwrap(),
        old_len: 1,
        new_len: 1,
    };
    let after = apply(&Rope::from(text), &[(splice, "c".to_owned())]);
    document.edit(&[splice], &after);
    let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    let parts = [
        ("echo", Some(Function)),
        ("make", Some(Function)),
        (" c)", None),
    ];
    all_as(&document, &after.to_string(), &parts);
}

/// An open quote in one line does not spoil the next.
#[test]
fn each_recipe_line_is_read_alone() {
    check("a:\n\techo \"b\n\tmake c\n", &[("make", Some(Function))]);
}

/// The line being typed at the end of a file, which has no line break yet, has its colours.
#[test]
fn a_last_line_without_a_break_has_its_colours() {
    let parts = [("make", Some(Function)), ("C", Some(Property))];
    check("a:\n\tmake $(C)", &parts);
    let mut document = highlighted(Language::Make, "a:");
    let mut text = Rope::from("a:");
    let mut queries = Queries::new();
    for typed in ["\n", "\t", "make", " ", "$(", "C)", " \\", "\n", "\n", "d:"] {
        let splice = Splice {
            start: text.len(),
            old_len: 0,
            new_len: typed.len(),
        };
        text = apply(&text, &[(splice, typed.to_owned())]);
        document.edit(&[splice], &text);
        let done = document.highlight(&mut queries, &[], LONG, wall);
        assert_eq!(done, Highlighted::Done);
        let now = text.to_string();
        assert_eq!(
            runs(&document),
            runs(&highlighted(Language::Make, &now)),
            "{now:?}"
        );
    }
    let now = text.to_string();
    all_as(&document, &now, &parts);
    all_as(&document, &now, &[("d", Some(Function))]);
}

/// A recipe line past the limits, of bytes and of parts, keeps Make's colours, and its command is plain.
#[test]
fn a_long_recipe_line_is_plain() {
    let joined = " \\\n\tdddd";
    for (word, words, class) in [
        (joined, 100, Some(Function)),
        (joined, 3000, None),
        (" $(D)", 100, Some(Function)),
        (" $(D)", 1100, None),
    ] {
        let text = format!("a:\n\tmake $(B){}\nc:\n", word.repeat(words));
        check(
            &text,
            &[
                ("make", class),
                ("B", Some(Property)),
                ("c", Some(Function)),
            ],
        );
    }
}

#[test]
fn makefile_fences_take_its_grammar() {
    for tag in ["make", "Makefile"] {
        let text = format!("Text.\n\n```{tag}\na: b\n\tmake $(C)\n```\n");
        // The recipe is plain: code in a fence's code is not parsed again.
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert_runs(&runs, &[("a", Function), ("C", Property)]);
    }
}

/// A rule ends with its recipe, a conditional in it too, and not with the blank lines after.
#[test]
fn a_makefiles_defuns_are_its_rules_and_defines() {
    let text = ".PHONY: a\n# A.\na: b\n\tc \\\n\t  d\n\nifdef E\n\tf\nendif\n\n\n\
        G = h\n.DEFAULT:\n\ti\n.j.o k:\n\ndefine l\nm\nendef\n\nn: O = p\nq: r\n\ts";
    let document = highlighted(Language::Make, text);
    let found: Vec<_> = document
        .defuns()
        .iter()
        .map(|defun| {
            (
                defun.kind,
                &text[defun.name.clone()],
                &text[defun.range.clone()],
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (
                DefunKind::Function,
                "a",
                "a: b\n\tc \\\n\t  d\n\nifdef E\n\tf\nendif"
            ),
            (DefunKind::Function, ".DEFAULT", ".DEFAULT:\n\ti"),
            (DefunKind::Function, ".j.o k", ".j.o k:"),
            (DefunKind::Macro, "l", "define l\nm\nendef"),
            (DefunKind::Function, "q", "q: r\n\ts"),
        ]
    );
}

/// The grammar puts every conditional after a recipe in it: one with rules or assignments of its
/// own is not the rule's.
#[test]
fn a_rule_ends_before_a_conditional_that_is_not_its_recipes() {
    for (after, end) in [
        ("\nifdef C\nd:\n\te\nendif\n", "a:\n\tb"),
        (
            "\nifdef C\nD = e\nendif\n# f\nifdef G\nH = i\nendif\n",
            "a:\n\tb",
        ),
        (
            "ifdef C\n\td\nelse ifdef E\n\tf\nelse\n\tg\nendif\n\nifdef H\ni:\nendif\n",
            "a:\n\tb\nifdef C\n\td\nelse ifdef E\n\tf\nelse\n\tg\nendif",
        ),
        ("ifdef C\nifdef D\ne: f\nendif\nendif\n", "a:\n\tb"),
        ("# c\n\td\n", "a:\n\tb\n# c\n\td"),
    ] {
        let text = format!("a:\n\tb\n{after}");
        let document = highlighted(Language::Make, &text);
        let first = document.defuns().iter().next().unwrap().range.clone();
        assert_eq!(&text[first], end, "{text:?}");
    }
}

/// Crafted texts on which the lexer reads on from many places: a byte is read a bounded number of
/// times, however long the text is.
#[test]
fn crafted_makefiles_are_read_a_bounded_number_of_times() {
    for atom in [
        "a:\n\t",
        "$(",
        "${",
        "$$(",
        "$(shell ",
        "$(call a,",
        "$(A:",
        "\\\n",
        "a:\\\n",
        "ifdef A\n",
        "ifeq (a,",
        "define A\n",
        "\"",
        "a(",
        "#\\\n",
        "\n",
        "\t\n",
        "a:\n\n",
    ] {
        let read = |bytes: usize| {
            bytes_read(
                Language::Make,
                &format!("a:\n\tb\n{}", atom.repeat(bytes / atom.len())),
            )
        };
        let (short, long) = (read(8 << 10), read(16 << 10));
        assert!(long <= 3 * short, "{atom:?}: {short}, then {long}");
    }
}
