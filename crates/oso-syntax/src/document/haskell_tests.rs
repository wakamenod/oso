//! Tests of Haskell (ADR 0375): its captures, what the preprocessor skips, its fences, the bound in
//! oso's copy of tree-sitter-haskell, and edits. Its definitions are in `defuns`' tests, and the
//! crafted nesting of every grammar is `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use std::cell::RefCell;
use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Macro, Property, String, Type,
};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::highlight_tests::{assert_plain, assert_runs, highlighted, highlighted_with, runs};
use super::tests::{LONG, apply, cases};
use super::vue_tests::{found, splices};
use super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

#[track_caller]
fn assert_haskell(text: &str, expected: &[(&str, Highlight)]) {
    assert_runs(&runs(&highlighted(Language::Haskell, text)), expected);
}

#[test]
fn haskell_declarations() {
    assert_haskell(
        "#!/usr/bin/env stack\n{-# LANGUAGE GADTs #-}\n-- | D.\nmodule Data.A (B (..), c) where\n\
         import qualified Data.Map as M\nimport E hiding (f)\n\
         data B a = G { h :: !Int } | I deriving stock (Show)\n\
         class Eq a => J a where\n  k :: a -> a\n\
         instance J Int where k = id\n\
         l, m :: forall a. [a]\ninfixr 5 +++\n",
        &[
            ("#!/usr/bin/env stack", Comment),
            ("{-# LANGUAGE GADTs #-}", Macro),
            ("-- | D.", Comment),
            ("module", Keyword),
            ("B", Type),
            ("where", Keyword),
            ("import", Keyword),
            ("qualified", Keyword),
            ("as", Keyword),
            ("import", Keyword),
            ("hiding", Keyword),
            ("data", Keyword),
            ("B", Type),
            ("G", Type),
            ("h", Property),
            ("Int", Type),
            ("I", Type),
            ("deriving", Keyword),
            ("stock", Keyword),
            ("Show", Type),
            ("class", Keyword),
            ("Eq", Type),
            ("J", Type),
            ("where", Keyword),
            ("k", Function),
            ("instance", Keyword),
            ("J", Type),
            ("Int", Type),
            ("where", Keyword),
            ("k", Function),
            ("l", Function),
            ("m", Function),
            ("forall", Keyword),
            ("infixr", Keyword),
            ("5", Constant),
        ],
    );
}

/// What a `let` or a `where` names without parameters is a value, and plain; a function there and
/// what is called are functions.
#[test]
fn haskell_expressions() {
    assert_haskell(
        "a b = do\n  let c = M.d 1 'e'\n      f g = g\n  if True then \"h\" else i `j` 2.5\n\
         k = [sql|select 1|]\n  where l = m\n",
        &[
            ("a", Function),
            ("do", Keyword),
            ("let", Keyword),
            ("d", Function),
            ("1", Constant),
            ("'e'", String),
            ("f", Function),
            ("if", Keyword),
            ("True", Constant),
            ("then", Keyword),
            ("\"h\"", String),
            ("else", Keyword),
            ("j", Function),
            ("2.5", Constant),
            ("k", Function),
            ("sql", Macro),
            ("select 1", String),
            ("where", Keyword),
        ],
    );
}

/// The grammar reads nothing from an `#else` to its `#endif`.
#[test]
fn what_the_preprocessor_skips_is_plain() {
    let runs = runs(&highlighted(
        Language::Haskell,
        "#if A\nb = 1\n#else\nb = \"c\"\n#endif\nd = 2\n",
    ));
    assert_runs(
        &runs,
        &[
            ("#if A", Macro),
            ("b", Function),
            ("1", Constant),
            ("#endif", Macro),
            ("d", Function),
            ("2", Constant),
        ],
    );
    assert_plain(&runs, "\"c\"");
}

#[test]
fn haskell_fences_take_its_grammar() {
    for name in ["haskell", "hs", "Haskell"] {
        let text = format!("```{name}\na = 1 -- b\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert!(
            runs.contains(&("-- b".to_owned(), Comment)),
            "{name}: {runs:?}"
        );
    }
}

/// A context as long as the bound is known for one; the text of a longer one is an error.
#[test]
fn a_context_is_known_up_to_the_bound() {
    let is_known = |classes: usize| {
        let text = format!("f::({}B a)=>a\n", "A,".repeat(classes));
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&Language::Haskell.grammar().unwrap())
            .unwrap();
        !parser.parse(&text, None).unwrap().root_node().has_error()
    };
    assert!(is_known(2_045));
    assert!(!is_known(2_047));
}

/// What an edit puts in: layouts, comments and declarations that open and close, and halves of them.
const PIECES: [&str; 18] = [
    "",
    "",
    "\n",
    "\n  ",
    " ",
    "(",
    ")",
    "{-",
    "-}",
    "-- a\n",
    "\"",
    "'",
    "b = 1\n",
    "f 2 = c\n",
    " where\n",
    "do\n    ",
    "#if A\n",
    "\u{e9}",
];

const EDITED: &str = "module A where\n\nimport B\n\ndata C = D Int | E\n\n-- g\nf :: Int -> C\nf 0 = E\nf a = h\n  \
     where\n    h = D a\n\nclass I a where\n  j :: a\n  j = k\n\nl = do\n  m <- n\n  pure (m, 'o', \"p\")\n";

/// Whether the tree of `document` holds no error.
fn clean(document: &Document) -> bool {
    !document.tree().unwrap().root_node().has_error()
}

/// Edited and painted after each batch, or in slices with edits between, a file has the colours
/// and the outline that reading it anew gives, wherever neither tree holds an error.
#[test]
fn edits_give_what_reading_anew_does() {
    // Compiled once for all cases; each case still reads its texts anew.
    let queries = RefCell::new(Queries::new());
    proptest!(cases(256), |(
        batches in prop::collection::vec(
            prop::collection::vec(
                (0usize..=1000, prop::sample::select(vec![0usize, 0, 0, 1, 9, 60]), 0..PIECES.len()),
                1..3,
            ),
            1..6,
        ),
        slices in prop::collection::vec(prop::sample::select(vec![0u64, 60, 1_000_000, 1_000_000]), 6),
    )| {
        let mut queries = queries.borrow_mut();
        let mut text = Rope::from(EDITED);
        let mut document = highlighted_with(&mut queries, Language::Haskell, EDITED);
        let last = batches.len() - 1;
        for (at, (drawn, micros)) in batches.into_iter().zip(slices).enumerate() {
            let batch = splices(&text.to_string(), &PIECES, drawn);
            text = apply(&text, &batch);
            let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&splices, &text);
            let slice = if at == last { LONG } else { Duration::from_micros(micros) };
            let done = document.highlight(&mut queries, &[], slice, wall);
            prop_assert_eq!(document.highlights().len(), text.len());
            if done != Highlighted::Done {
                continue;
            }
            let fresh = highlighted_with(&mut queries, Language::Haskell, &text.to_string());
            if clean(&document) && clean(&fresh) {
                prop_assert_eq!(found(&document), found(&fresh), "{}", text);
            }
        }
    });
}

/// What a run of the property found: an edit of a signature's name alone parted it from its equation,
/// and the outline lost the equation.
#[test]
fn a_renamed_signature_leaves_its_equation_in_the_outline() {
    let batches = [
        (vec![(584, 60, 0)], 0),
        (vec![(892, 9, 12)], 0),
        (vec![(660, 60, 14), (548, 0, 15)], 1_000_000),
        (vec![(594, 1, 17)], 1_000_000),
    ];
    let mut text = Rope::from(EDITED);
    let mut document = highlighted(Language::Haskell, EDITED);
    let mut queries = Queries::new();
    for (drawn, micros) in batches {
        let batch = splices(&text.to_string(), &PIECES, drawn);
        text = apply(&text, &batch);
        let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
        document.edit(&splices, &text);
        document.highlight(&mut queries, &[], Duration::from_micros(micros), wall);
    }
    assert!(
        text.to_string()
            .ends_with("\u{e9} :: Int do\n    -> C\nf 0 = E where\n")
    );
    assert_eq!(
        document.highlight(&mut queries, &[], LONG, wall),
        Highlighted::Done
    );
    let fresh = highlighted(Language::Haskell, &text.to_string());
    assert!(clean(&document) && clean(&fresh));
    assert_eq!(found(&document), found(&fresh));
}
