//! Tests of the defuns Haskell's definitions query finds (ADR 0375).
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::rope::Rope;
use oso_core::syntax::DefunKind::{Function, Implementation, Interface, Method, Type};
use oso_core::syntax::Splice;

use super::{highlighted, highlighted_with, named, of};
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
    let mut queries = Queries::new();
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
                let mut edited = highlighted_with(&mut queries, Language::Haskell, &whole);
                let splice = Splice {
                    start: text.len(),
                    old_len: whole.len() - text.len(),
                    new_len: 0,
                };
                edited.edit(&[splice], &Rope::from(text.as_str()));
                edited.highlight(&mut queries, &[], LONG, wall);
                let anew = highlighted_with(&mut queries, Language::Haskell, &text);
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

/// The document of `text`, painted, after each of `edits`: a place, how many bytes go there, and what comes.
fn edited(text: &str, edits: &[(usize, usize, &str)]) -> Document {
    let mut queries = Queries::new();
    let mut document = highlighted_with(&mut queries, Language::Haskell, text);
    let mut text = text.to_owned();
    for &(start, old_len, new) in edits {
        text.replace_range(start..start + old_len, new);
        let splice = Splice {
            start,
            old_len,
            new_len: new.len(),
        };
        document.edit(&[splice], &Rope::from(text.as_str()));
        document.highlight(&mut queries, &[], LONG, wall);
    }
    document
}

/// A line break typed in the line after it and taken back: the grammar may read the equation as either of
/// two kinds, and the outline has it with both.
#[test]
fn a_haskell_equation_of_either_kind_is_its_functions() {
    let text = "f 0 (A n) = g n\nx <+> y = z\ndata T = A\n";
    let after = edited(text, &[(18, 0, "\n"), (18, 1, "")]);
    assert_eq!(after.text.to_string(), text);
    assert_eq!(
        texts(&after),
        ["f 0 (A n) = g n", "x <+> y = z", "data T = A"]
    );
}

/// The edited line alone is painted again.
#[test]
fn an_edited_haskell_instance_of_a_class_with_no_parameters_stays() {
    let after = edited("instance A B where\n\nk = l\n", &[(10, 5, "")]);
    assert_eq!(after.text.to_string(), "instance Aere\n\nk = l\n");
    assert_eq!(texts(&after), ["instance Aere", "k = l"]);
}

/// A class that ended before the lines painted again, and then reaches into them, is there once.
#[test]
fn a_haskell_class_that_grows_into_the_painted_lines_is_there_once() {
    let edits = [(21, 0, "f"), (15, 5, "{-"), (16, 1, "    g\n")];
    let after = edited("class D where\n    n =", &edits);
    assert_eq!(texts(&after), ["class D where\n {    g\n=f", "g\n=f"]);
}

/// Every text of four lines, each an equation of one of two functions, another declaration or a
/// comment, and every change of one of its lines: the outline is as read anew, at the file's top and
/// in a class between two functions.
#[test]
fn a_changed_haskell_line_joins_and_parts_the_functions_around_it() {
    let top = ("", "", ["f 0 = 1\n", "g 0 = 1\n", "data D = E\n", "-- f\n"]);
    let class = (
        "f 0 = 1\nclass K a where\n",
        "f 0 = 1\n",
        ["  f 0 = 1\n", "  g 0 = 1\n", "  type T a\n", "  -- f\n"],
    );
    // Compiled once: most of the time of so many texts.
    let mut queries = Queries::new();
    let mut read = |document: &mut Document| {
        document.highlight(&mut queries, &[], LONG, wall);
        texts(document)
    };
    for (head, tail, kinds) in [top, class] {
        for drawn in 0..256 {
            let lines: [usize; 4] = std::array::from_fn(|line| drawn >> (2 * line) & 3);
            let from = format!("{head}{}{tail}", lines.map(|kind| kinds[kind]).concat());
            for (line, to) in (0..4).flat_map(|line| (0..4).map(move |to| (line, to))) {
                let mut changed = lines;
                changed[line] = to;
                let to = format!("{head}{}{tail}", changed.map(|kind| kinds[kind]).concat());
                let same = |(a, b): &(u8, u8)| a == b;
                let start = from.bytes().zip(to.bytes()).take_while(same).count();
                let most = from.len().min(to.len()) - start;
                let end = (from.bytes().rev().zip(to.bytes().rev()))
                    .take(most)
                    .take_while(same)
                    .count();
                let splice = Splice {
                    start,
                    old_len: from.len() - end - start,
                    new_len: to.len() - end - start,
                };
                let mut document =
                    Document::with_long_lines(Language::Haskell, Rope::from(from.as_str()));
                read(&mut document);
                document.edit(&[splice], &Rope::from(to.as_str()));
                let edited = read(&mut document);
                let mut anew =
                    Document::with_long_lines(Language::Haskell, Rope::from(to.as_str()));
                assert_eq!(edited, read(&mut anew), "{from:?} to {to:?}");
            }
        }
    }
}
