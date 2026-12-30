//! Tests of the previews Kotlin's definitions query finds (ADR 0360).
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::DefunKind::{Annotation, Function, Mark, Method, Preview, Type};

use super::{defuns, highlighted, highlighted_with, named, of};
use crate::language::Language;
use crate::queries::Queries;

/// A function with `@Preview` is a preview, by its own name, with or without arguments, after or
/// before other annotations, qualified, in a class, and once with several of them. So is one with
/// one of Google's four that stand for several. A function with another annotation is what it was, and so is a class with `@Preview`.
#[test]
fn kotlin_previews() {
    let text = "package a\n\
                @Preview @Composable fun One() { Card() }\n\
                @Composable\n@Preview(name = \"Card, short\", widthDp = 320)\nfun Two() { Card() }\n\
                @Preview(name = \"a\")\n@Preview(name = \"b\", uiMode = 1)\n@Composable\n\
                private fun Three() = Card()\n\
                @androidx.compose.ui.tooling.preview.Preview @Composable fun Four() {}\n\
                @a.b.Preview(\"x\") @Composable internal fun Five(@PreviewParameter(P::class) p: Int) {}\n\
                @Preview @Composable fun `名前 で`() {}\n\
                class C { @Preview @Composable fun Six() {} }\n\
                @Composable fun Card() {}\n\
                @PreviewLightDark @Composable fun Seven() {}\n\
                @a.b.PreviewFontScale() fun Ten() {}\n@PreviewDynamicColors fun Eleven() {}\n\
                @PreviewScreenSizes fun Twelve() {}\n@PreviewMine fun Thirteen() {}\n\
                @Preview.Other fun Eight() {}\n\
                fun Nine(@Preview p: Int) {}\n\
                @Preview annotation class Themes\n\
                // @Preview fun No() {}\nval s = \"@Preview fun No() {}\"\n";
    let found = named(&highlighted(Language::Kotlin, text));
    let found: Vec<_> = found.into_iter().filter(|(_, name)| name != "s").collect();
    assert_eq!(
        found,
        of(&[
            (Preview, "One"),
            (Preview, "Two"),
            (Preview, "Three"),
            (Preview, "Four"),
            (Preview, "Five"),
            (Preview, "`名前 で`"),
            (Type, "C"),
            (Preview, "Six"),
            (Function, "Card"),
            (Preview, "Seven"),
            (Preview, "Ten"),
            (Preview, "Eleven"),
            (Preview, "Twelve"),
            (Function, "Thirteen"),
            (Function, "Eight"),
            (Function, "Nine"),
            (Type, "Themes"),
        ])
    );
}

/// Each `@Preview` of a function is a mark, by its first argument or the one called `name` if that is
/// a string, and by none else. Google's four are marks with no name. So are those of an annotation class. No
/// other annotation is one, and no mark is a definition.
#[test]
fn each_kotlin_preview_annotation_is_a_mark() {
    let text = "@Preview fun A() {}\n\
                @Preview(name = \"a\", uiMode = 1)\n@Composable\n@Preview(widthDp = 3, name = \"b, c\")\n\
                @a.b.Preview(\"d\", \"group\")\nprivate fun B() {}\n\
                @Preview(name = NAME) @Preview(group = \"g\") @Preview() @Preview(name = \"e\" + \"f\")\n\
                fun C() {}\n\
                @Preview(name = \"\") @Preview(name = \"\"\"raw\"\"\") @Preview(name = \"名 \\\"x\\\" $y\") fun D() {}\n\
                class E { @Preview(\"in\") fun F() {} }\n\
                @PreviewLightDark @PreviewMine @Composable fun G() {}\n\
                @Preview(\"no\") annotation class Themes\nfun H(@Preview(\"no\") p: Int) {}\n\
                // @Preview(\"no\") fun I() {}\n";
    let document = highlighted(Language::Kotlin, text);
    let marks: Vec<_> = (document.defuns().marks())
        .filter(|mark| mark.kind == Mark)
        .map(|mark| {
            assert!(text[mark.range.clone()].starts_with('@'));
            &text[mark.name.clone()]
        })
        .collect();
    let b = ["a", "b, c", "d"];
    let (c, d) = (["", "", "", ""], ["", "raw", "名 \\\"x\\\" $y"]);
    let expected: Vec<&str> = [&[""][..], &b, &c, &d, &["in"], &["", "no"]].concat();
    assert_eq!(marks, expected);
    assert!(document.defuns().iter().all(|defun| defun.kind != Mark));
}

/// Any other annotation of a function or an annotation class is kept apart too, and none of a class,
/// a property or a parameter.
#[test]
fn another_annotation_of_a_function_or_an_annotation_class_is_kept() {
    let text = "@Cards @Preview @a.b.Dark(1) @Composable fun A() {}\n\
                @Kept internal annotation class B\n@No class C { @In fun d() {} }\n\
                @No val e = 1\nfun f(@No p: Int) {}\n";
    let document = highlighted(Language::Kotlin, text);
    let kept: Vec<_> = (document.defuns().marks())
        .filter(|mark| mark.kind == Annotation)
        .map(|mark| &text[mark.range.clone()])
        .collect();
    assert_eq!(
        kept,
        ["@Cards", "@a.b.Dark(1)", "@Composable", "@Kept", "@In"]
    );
    assert!(
        document
            .defuns()
            .iter()
            .all(|defun| defun.kind != Annotation)
    );
}

/// A preview starts at its function's head, as any definition with annotations does.
#[test]
fn a_kotlin_preview_starts_after_its_annotations() {
    let text =
        "@Preview(name = \"a\")\n@Preview(name = \"b\")\n@Composable\nprivate fun F() {\n}\n";
    let found = defuns(&highlighted(Language::Kotlin, text));
    assert_eq!(found.len(), 1);
    let head = text.find("private").unwrap();
    assert_eq!(found[0].2, text[head..head + 12]);
}

/// While a preview is typed, the definitions around it stay at each length of it, with its open
/// brackets and quote closed, as oso types them in pairs (ADR 0218). A lone `@`, and a `fun` before
/// its parameters, take the next definition's first words for their own, in any Kotlin code.
#[test]
fn an_unfinished_kotlin_preview_leaves_the_other_definitions() {
    let (before, after) = (
        "class A {\n  fun f() {}\n}\n\n",
        "\n\nclass B {}\n\nfun g() {}\n",
    );
    let typed = "@Preview(name = \"Card\", widthDp = 320)\n@Composable\nfun P() { Card() }";
    let mut queries = Queries::new();
    for end in 0..=typed.len() {
        let typed = &typed[..end];
        let quote = if typed.matches('"').count() == 1 {
            "\""
        } else {
            ""
        };
        let mut closers = String::new();
        for (open, close) in [('{', '}'), ('(', ')')] {
            let left = typed.matches(open).count() - typed.matches(close).count();
            closers = format!("{}{closers}", close.to_string().repeat(left));
        }
        let text = format!("{before}{typed}{quote}{closers}{after}");
        let names = named(&highlighted_with(&mut queries, Language::Kotlin, &text));
        assert_eq!(names[..2], of(&[(Type, "A"), (Method, "f")]), "{typed:?}");
        if typed.ends_with('@') || (typed.contains("fun") && !typed.contains("P(")) {
            continue;
        }
        assert_eq!(
            names[names.len() - 2..],
            of(&[(Type, "B"), (Function, "g")]),
            "{typed:?}"
        );
    }
}
