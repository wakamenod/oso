//! Tests of Objective-C's highlighting and definitions (ADR 0364): each piece in its face, the texts
//! nested in Markdown and Org, definitions in others across the points of a long text,
//! and edits that give what a fresh read gives.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use oso_core::syntax::Highlight::{
    Comment, Constant, Function, Keyword, Macro, Property, String as Str, Type,
};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::super::highlight_tests::{assert_plain, assert_runs, highlighted, runs};
use super::super::line_reader::STRIDE;
use super::super::tests::{LONG, apply, cases};
use super::super::{Document, Highlighted, Parsed, wall};
use super::*;
use crate::language::Language;
use crate::queries::Queries;

const TEXT: &str = "\
// A class.
#import <a.h>
@interface B
- (void)cc:(int)dd;
@end
void ee(void) {
    [ff gg].hh = @\"i\" + 1;
}
";

/// The definitions: each name, and its range.
fn definitions(document: &Document) -> Vec<(String, Range<usize>)> {
    let text = document.text.to_string();
    let defuns = document.defuns().iter();
    defuns
        .map(|one| {
            assert!(one.range.start <= one.name.start && one.name.end <= one.range.end);
            (text[one.name.clone()].to_owned(), one.range.clone())
        })
        .collect()
}

/// A class of `count` methods, each with a message in it.
fn long(count: usize) -> String {
    let each = |at| {
        format!("- (void)part{at}:(int)a {{\n    [self note:@\"a longer value\" at:{at}];\n}}\n")
    };
    let parts: String = (0..count).map(each).collect();
    format!("@implementation All\n{parts}@end\n")
}

fn edit(document: &mut Document, start: usize, old_len: usize, new: &str) {
    let splice = Splice {
        start,
        old_len,
        new_len: new.len(),
    };
    let after = apply(&document.text.clone(), &[(splice, new.to_owned())]);
    document.edit(&[splice], &after);
}

fn settle(document: &mut Document) {
    assert_eq!(document.parse(LONG, wall), Parsed::Done);
    let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
}

fn assert_as_fresh(document: &Document) {
    let fresh = highlighted(Language::ObjectiveC, &document.text.to_string());
    assert_eq!(definitions(document), definitions(&fresh));
    assert_eq!(runs(document), runs(&fresh));
}

#[test]
fn each_piece_has_its_face() {
    let document = highlighted(Language::ObjectiveC, TEXT);
    let found = runs(&document);
    assert_runs(
        &found,
        &[
            ("// A class.", Comment),
            ("#import", Macro),
            ("<a.h>", Str),
            ("@interface", Keyword),
            ("B", Type),
            ("void", Type),
            ("cc", Function),
            ("int", Type),
            ("ee", Function),
            ("gg", Function),
            ("hh", Property),
            ("@\"i\"", Str),
            ("1", Constant),
        ],
    );
    for plain in ["dd", "ff"] {
        assert_plain(&found, plain);
    }
    let names: Vec<_> = definitions(&document)
        .into_iter()
        .map(|one| one.0)
        .collect();
    assert_eq!(names, ["B", "cc:", "ee"]);
}

#[test]
fn fences_and_org_blocks_are_coloured() {
    for name in ["objc", "Objective-C", "objectivec"] {
        let text = format!("# T\n\n```{name}\n[aa bb];\n```\n");
        let document = highlighted(Language::Markdown, &text);
        assert_runs(&runs(&document), &[("bb", Function)]);
    }
    let document = highlighted(Language::Org, "#+begin_src objc\n[aa bb];\n#+end_src\n");
    assert_runs(&runs(&document), &[("bb", Function)]);
}

/// A class over many points is known in each piece of it, and its methods too.
#[test]
fn definitions_in_others_are_found_over_a_long_text() {
    let text = long(1000);
    let mut document = highlighted(Language::ObjectiveC, &text);
    assert_eq!(document.defuns().iter().count(), 1001);
    let all = |document: &Document| definitions(document)[0].clone();
    assert_eq!(all(&document), ("All".to_owned(), 0..text.len() - 1));
    // A key in the middle reads on to the next point, and the class stays whole.
    let middle = text.find("part500").unwrap();
    edit(&mut document, middle, 0, "x");
    assert_eq!(document.parse(LONG, wall), Parsed::Done);
    let painted: usize = document.pending.ranges().iter().map(Range::len).sum();
    assert!(painted <= 3 * STRIDE, "{painted}");
    settle(&mut document);
    assert_as_fresh(&document);
    assert_eq!(all(&document).1, 0..text.len());
    // The class's name, its word off and on, a comment around all of it, and its `@end`.
    for (at, old, new) in [
        (16, 3, "Whole"),
        (0, 1, ""),
        (0, 0, "@"),
        (0, 0, "/*"),
        (0, 2, ""),
    ] {
        edit(&mut document, at, old, new);
        settle(&mut document);
        assert_as_fresh(&document);
    }
    let end = document.text.len() - 5;
    edit(&mut document, end, 5, "");
    settle(&mut document);
    assert_as_fresh(&document);
}

#[test]
fn an_enum_in_a_type_does_not_name_it() {
    let text = format!("{}typedef struct {{NS_ENUM(int, H) {{", long(150));
    let mut document = highlighted(Language::ObjectiveC, &text);
    let names = |document: &Document| definitions(document).pop().map(|(name, _)| name);
    assert_eq!(names(&document).as_deref(), Some("part149:"));
    // An edit far above moves what is known of the last line.
    edit(&mut document, 5404, 27, "");
    settle(&mut document);
    assert_as_fresh(&document);
    let end = document.text.len();
    edit(&mut document, end, 0, "a}} D;");
    settle(&mut document);
    assert_as_fresh(&document);
    assert_eq!(names(&document).as_deref(), Some("D"));
}

/// A pass stops at a point between two parts of a method's name.
#[test]
fn a_name_over_a_point_stays_whole_through_an_edit_before_it() {
    // With its second part the name fits in the 200 bytes of one, or does only after the edit.
    for first in [1, 150] {
        let head = format!(
            "//{}\n@implementation A\n- (void){}:(int)b\n",
            "/".repeat(STRIDE - 60 - first),
            "a".repeat(first)
        );
        let blanks = "\n".repeat(STRIDE);
        let text = format!("{head}{}:(int)d\n{{\n}}\n@end\n{blanks}", "c".repeat(180));
        let mut document = highlighted(Language::ObjectiveC, &text);
        let points = document.lines.as_ref().unwrap().points();
        assert!(points.contains(&head.len()), "{points:?}");
        let name = head.find("a:").unwrap() + 1 - first;
        for (at, old_len, new) in [(name, first - 1, ""), (name, 0, "e"), (name - 1, 0, " ")] {
            edit(&mut document, at, old_len, new);
            settle(&mut document);
            assert_as_fresh(&document);
        }
    }
}

/// What edits put in: what opens and closes things.
fn pieces() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "",
        "a",
        "{",
        "}",
        "(",
        ")",
        "[",
        "]",
        "\"",
        "@\"",
        "'",
        "\\\n",
        "/*",
        "*/",
        "//",
        "\n",
        " ",
        "é",
        ";",
        "\n@interface A\n",
        "\n@implementation A (B)\n",
        "\n@protocol A",
        "\n@end\n",
        "\n- (void)a:(int)b",
        "\n+ (id)c {\n",
        "\n#if A\n",
        "\n#else\n",
        "\n#endif\n",
        "\n#define A ",
        "typedef struct {",
        "} D;",
        "enum E {",
        "int f(int g) {",
        "extern \"C\" {",
        "namespace n {",
        "NS_ENUM(int, H) {",
        "R\"x(",
        ")x\"",
        " = ",
        ":",
    ]);
    prop::collection::vec(piece, 0..4).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(cases(128))]

    /// After any edits, one after another or many at once, the highlights and the definitions are
    /// what a fresh read gives.
    #[test]
    fn edits_give_what_a_fresh_read_gives(
        batches in prop::collection::vec(
            (prop::collection::vec((0..14_000usize, 0..60usize, pieces()), 1..4), any::<bool>()),
            1..6,
        ),
    ) {
        let mut document = highlighted(Language::ObjectiveC, &format!("{TEXT}{}", long(150)));
        for (mut edits, parse) in batches {
            let text = document.text.clone();
            let mut batch: Vec<(Splice, String)> = Vec::new();
            edits.sort_by_key(|(at, ..)| *at);
            for (at, old_len, new) in edits {
                let start = text.clip_offset(at.min(text.len()), Bias::Left);
                let end = text.clip_offset((start + old_len).min(text.len()), Bias::Left);
                let past = batch.last().map_or(0, |(last, _)| last.start + last.old_len + 1);
                if start >= past && start <= end {
                    let splice = Splice { start, old_len: end - start, new_len: new.len() };
                    batch.push((splice, new));
                }
            }
            let after = apply(&text, &batch);
            let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&splices, &after);
            // Some batches come before the last is read.
            if parse {
                settle(&mut document);
            }
        }
        settle(&mut document);
        let fresh = highlighted(Language::ObjectiveC, &document.text.to_string());
        prop_assert_eq!(definitions(&document), definitions(&fresh));
        prop_assert_eq!(runs(&document), runs(&fresh));
    }
}

#[test]
fn an_empty_text_is_read() {
    let document = highlighted(Language::ObjectiveC, "");
    assert_eq!(document.text.len(), Rope::from("").len());
    assert_eq!(definitions(&document), []);
}
