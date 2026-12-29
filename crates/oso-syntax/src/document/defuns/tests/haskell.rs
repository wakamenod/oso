//! Tests of the defuns Haskell's definitions query finds (ADR 0375).
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::rope::Rope;
use oso_core::syntax::DefunKind::{Function, Implementation, Interface, Method, Type};
use oso_core::syntax::Splice;

use super::{highlighted, named, of};
use crate::document::tests::LONG;
use crate::document::{Document, wall};
use crate::language::Language;
use crate::queries::Queries;

/// Each defun's text, by start.
fn texts(document: &Document) -> Vec<String> {
    let text = document.text.to_string();
    (document.defuns().iter())
        .map(|defun| text[defun.range.clone()].to_owned())
        .collect()
}

/// Not a module, an import, a fixity, a splice, nor what a `let` or a `where` names.
#[test]
fn haskell_types_classes_and_functions() {
    let text = "module A where\nimport B\ndata C a = D a | E\nnewtype F = F Int\ntype G = Int\n\
                type family H a\ndata family I a\ninfixl 6 <+>\n\
                class Eq a => J a where\n  j :: a\n  j = k\n    where k = l\n\
                instance J (C a) where\n  j = E\n  (==) a b = True\n\
                deriving instance Show F\n\
                m, n :: Int\nm = let o = 1 in o\nn = 2\n\
                (<+>) :: Int -> Int\na <+> b = p\n  where p = q\n\
                (a, b) = c\nmakeLenses ''C\n";
    assert_eq!(
        named(&highlighted(Language::Haskell, text)),
        of(&[
            (Type, "C"),
            (Type, "F"),
            (Type, "G"),
            (Type, "H"),
            (Type, "I"),
            (Interface, "J"),
            (Method, "j"),
            (Implementation, "J (C a)"),
            (Method, "j"),
            (Method, "=="),
            (Function, "m"),
            (Function, "n"),
            (Function, "<+>"),
        ])
    );
}

/// With the comments and pragmas between them, but none after the last.
#[test]
fn a_haskell_signature_and_its_equations_are_one() {
    let text = "f :: Int\n-- c\nf 0 = 1\n{-# INLINE f #-}\n\nf a = b\n-- d\ng = 1\na `h` b = 1\nh c d = 2\nf = 3\n";
    assert_eq!(
        texts(&highlighted(Language::Haskell, text)),
        [
            "f :: Int\n-- c\nf 0 = 1\n{-# INLINE f #-}\n\nf a = b",
            "g = 1",
            "a `h` b = 1\nh c d = 2",
            "f = 3",
        ]
    );
}

/// A function longer than a piece of the text is one too, found from any of its equations.
#[test]
fn a_long_haskell_function_is_one() {
    let equations =
        "f 1 = \"a line as long as the equations of a table often are\"\n".repeat(1_000);
    let text = format!("f :: Int -> String\n{equations}g = 1\n");
    let found = texts(&highlighted(Language::Haskell, &text));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].len(), text.len() - "\ng = 1\n".len());
}

/// An edit between two equations makes them one function or two, though neither of them changed.
#[test]
fn an_edit_between_haskell_equations_joins_and_parts_them() {
    let (joined, parted) = ("f 0 = 1\n\n\nf a = b\n", "f 0 = 1\n\ng = 2\n\nf a = b\n");
    for (from, to) in [(joined, parted), (parted, joined)] {
        let mut document = highlighted(Language::Haskell, from);
        let [old_len, new_len] = [from, to].map(|text| text.len() - joined.len());
        let splice = Splice {
            start: "f 0 = 1\n\n".len(),
            old_len,
            new_len,
        };
        document.edit(&[splice], &Rope::from(to));
        document.highlight(&mut Queries::new(), &[], LONG, wall);
        assert_eq!(texts(&document), texts(&highlighted(Language::Haskell, to)));
    }
}

/// A block comment at the end, closed or not, is in no definition, whether a line break ends the text or
/// not, and whether an edit cut the text off there or it is read anew.
#[test]
fn a_block_comment_at_the_end_is_in_no_haskell_definition() {
    for definition in [
        "class I a where",
        "class I a where\n  j :: a",
        "instance I B where",
        "f = do\n  a",
        "f = a\n  where\n    b = c",
    ] {
        for comment in ["{- d", "{- d -}", "{- {- d -}"] {
            let ends = [
                format!("{definition}\n{comment}"),
                format!("{definition}\n{comment}\n"),
            ];
            for text in ends {
                let whole = format!("{text}  k = l\n\nm = n\n");
                let mut edited = highlighted(Language::Haskell, &whole);
                let splice = Splice {
                    start: text.len(),
                    old_len: whole.len() - text.len(),
                    new_len: 0,
                };
                edited.edit(&[splice], &Rope::from(text.as_str()));
                edited.highlight(&mut Queries::new(), &[], LONG, wall);
                let anew = highlighted(Language::Haskell, &text);
                assert_eq!(texts(&edited)[0], definition, "edited: {text:?}");
                assert_eq!(texts(&anew)[0], definition, "anew: {text:?}");
            }
        }
    }
}

/// Other comments and pragmas are in a definition or not as the grammar says, also at the end.
#[test]
fn a_haskell_definition_ends_as_its_node_with_other_comments() {
    let text = "class A b where\n  c :: b\n  -- d\n\nx = 1 -- e\n  + 2\n\ny = 3\n  -- f\n\n\
                instance A B where\n  c = 4\n  {-# INLINE c #-}";
    let expected = [
        "class A b where\n  c :: b",
        "c :: b",
        "x = 1 -- e\n  + 2",
        "y = 3",
        "instance A B where\n  c = 4\n  {-# INLINE c #-}",
        "c = 4",
    ];
    for end in ["", "\n"] {
        let document = highlighted(Language::Haskell, &format!("{text}{end}"));
        assert_eq!(texts(&document), expected, "{end:?}");
    }
}
