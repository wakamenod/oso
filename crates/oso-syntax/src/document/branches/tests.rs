//! Tests of the colours of C#'s branches after the first (ADR 0390): each branch's code and its directive, branches within one,
//! what stays plain, and edits that give what a fresh read gives.
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{
    Comment, Constant, Function, Keyword, Macro, String as Str, Type,
};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::super::highlight_tests::highlighted;
use super::super::tests::{LONG, apply, cases};
use super::super::vue_tests::{Drawn, assert_all, found as found_in, splices};
use super::super::{Document, Highlighted, wall};
use super::MAX_BYTES;
use crate::language::Language;
use crate::queries::Queries;

fn csharp(text: &str) -> Document {
    highlighted(Language::CSharp, text)
}

#[test]
fn every_branch_has_its_colours() {
    let text = "class A {\n#if X\n  int a;\n# elif Y && !Z // w\n  string B() { return \"c\"; }\n#else\n  private const long D = 1;\n  // e\n#endif\n  int f;\n}\n";
    let document = csharp(text);
    for (part, class) in [
        ("# elif", Macro),
        ("Y", Constant),
        ("Z", Constant),
        ("// w", Comment),
        ("string", Type),
        ("B", Function),
        ("return", Keyword),
        ("\"c\"", Str),
        ("#else", Macro),
        ("private", Keyword),
        ("long", Type),
        ("// e", Comment),
        ("#endif", Macro),
    ] {
        assert_all(&document, text, part, Some(class));
    }
    assert_all(&document, text, " && !", None);
    let after = text.rfind("int").unwrap();
    assert_eq!(document.highlights().at(after), Some(Type));
}

/// An `#if` within a branch is code of it, and the branch goes on after its `#endif`.
#[test]
fn a_branch_may_hold_branches() {
    let text =
        "#if A\n#else\nint b;\n#if C\nlong d;\n#else\nshort e;\n#endif\nbyte f;\n#endif\nint g;\n";
    let document = csharp(text);
    for (part, class) in [
        ("int b", Some(Type)),
        ("long", Some(Type)),
        ("short e;", None),
        ("byte", Some(Type)),
        ("int g", Some(Type)),
    ] {
        let part = part
            .split_once(' ')
            .filter(|_| class.is_some())
            .map_or(part, |(first, _)| first);
        assert_all(&document, text, part, class);
    }
}

/// A branch that starts in the middle of something, and one that leaves a string or a comment open, spoil nothing after the
/// `#endif`.
#[test]
fn what_a_branch_leaves_open_ends_with_it() {
    for branch in [
        "  : Base {",
        "  b = \"",
        "  /* c",
        "  } } }",
        "  $\"{",
        "  \"\"\" d",
        "",
    ] {
        let text = format!("class A\n#if X\n  {{\n#else\n{branch}\n#endif\n  int f;\n}}\n");
        let document = csharp(&text);
        assert_all(&document, &text, "#endif", Some(Macro));
        assert_all(&document, &text, "int", Some(Type));
    }
}

#[test]
fn branches_past_the_limit_stay_plain() {
    let text = format!(
        "#if A\n#else\n{}#endif\nint b;\n",
        "long a;\n".repeat(MAX_BYTES / 8)
    );
    let document = csharp(&text);
    assert_all(&document, &text, "#else", None);
    assert_all(&document, &text, "long", None);
    assert_all(&document, &text, "int", Some(Type));
}

/// A long branch gains and loses its colours to its last line, as its `#else` is typed and taken away, painted in the
/// worker's pieces.
#[test]
fn an_else_typed_and_taken_away_repaints_the_whole_branch() {
    let head = "#if A\nint a;\n";
    let plain = format!(
        "{head}{}#endif\nint c;\n",
        "string b = \"d\"; // e\n".repeat(600)
    );
    let mut text = Rope::from(plain.as_str());
    let mut document = csharp(&plain);
    let mut queries = Queries::new();
    for (old, new) in [
        ("", "#else\n"),
        ("#else\n", ""),
        ("", "#elif B\n"),
        ("#elif B\n", "#else\n"),
    ] {
        let splice = Splice {
            start: head.len(),
            old_len: old.len(),
            new_len: new.len(),
        };
        text = apply(&text, &[(splice, new.to_owned())]);
        document.edit(&[splice], &text);
        let mut done = Highlighted::Paused;
        while done == Highlighted::Paused {
            done = document.highlight(&mut queries, &[], Duration::from_micros(1), wall);
        }
        assert_eq!(done, Highlighted::Done, "{new:?}");
        assert_eq!(
            found_in(&document),
            found_in(&csharp(&text.to_string())),
            "{new:?}"
        );
        let last = text.to_string().rfind("string").unwrap();
        assert_eq!(document.highlights().at(last), Some(Type), "{new:?}");
    }
}

const TEXT: &str = "using A;\n#if B\nclass C {\n#elif D\nclass C : E {\n#else\nstruct C {\n#endif\n  int f;\n#if G\n  string H() => \"i\";\n#else\n  /* j */ long k = $\"{l}\";\n#endif\n}\n";

const PIECES: [&str; 16] = [
    "",
    "",
    "#else\n",
    "#elif M\n",
    "#endif\n",
    "#if N\n",
    "\n",
    "#",
    "\"",
    "/*",
    "*/",
    "{",
    "}",
    "int o;\n",
    "else",
    "  ",
];

proptest! {
    #![proptest_config(cases(192))]

    /// After any edits the colours are what a fresh read gives, wherever both trees are sound.
    #[test]
    fn edits_give_what_a_fresh_read_gives(
        batches in prop::collection::vec(
            prop::collection::vec((0usize..=1000, prop::sample::select(vec![0usize, 0, 1, 6]), 0..PIECES.len()), 1..3),
            1..5,
        ),
    ) {
        let mut text = Rope::from(TEXT);
        let mut document = csharp(TEXT);
        for drawn in batches {
            let drawn: Vec<Drawn> = drawn;
            let batch = splices(&text.to_string(), &PIECES, drawn);
            text = apply(&text, &batch);
            let edits: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&edits, &text);
            let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
            prop_assert_eq!(done, Highlighted::Done);
            let fresh = csharp(&text.to_string());
            let sound = |document: &Document| document.tree.as_ref().is_some_and(|tree| !tree.root_node().has_error());
            if sound(&document) && sound(&fresh) {
                prop_assert_eq!(found_in(&document), found_in(&fresh), "{}", text);
            }
        }
    }
}
