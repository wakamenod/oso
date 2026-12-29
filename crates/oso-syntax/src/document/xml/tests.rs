//! Tests of XML's highlighting and its elements that name themselves (ADR 0362): each piece in its
//! face, the texts nested in Markdown and Org, elements in others across the points of a long text,
//! and edits that give what a fresh read gives.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use oso_core::syntax::Highlight::{Comment, Constant, Function, Keyword, Property, String as Str};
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
<?xml version=\"1.0\"?>
<!DOCTYPE a SYSTEM \"a.dtd\">
<a id=\"top\"><!-- note --> text &amp;
  <b x:y='2'><![CDATA[<c>]]></b>
</a>
";

/// The elements that name themselves: each name, and the element's range.
fn elements(document: &Document) -> Vec<(String, Range<usize>)> {
    let text = document.text.to_string();
    let defuns = document.defuns().iter();
    defuns
        .map(|one| (text[one.name.clone()].to_owned(), one.range.clone()))
        .collect()
}

/// A text of `count` elements with a name, in one that has one too, each with one in it.
fn long(count: usize) -> String {
    let each = |at| {
        format!(
            "  <item id=\"i{at}\" note=\"a longer value\">\n    <part name=\"p{at}\"/>\n  </item>\n"
        )
    };
    let items: String = (0..count).map(each).collect();
    format!("<all name=\"all\">\n{items}</all>\n")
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
    let fresh = highlighted(Language::Xml, &document.text.to_string());
    assert_eq!(elements(document), elements(&fresh));
    assert_eq!(runs(document), runs(&fresh));
}

#[test]
fn each_piece_has_its_face() {
    let document = highlighted(Language::Xml, TEXT);
    let found = runs(&document);
    assert_runs(
        &found,
        &[
            ("<?xml", Keyword),
            ("version", Property),
            ("\"1.0\"", Str),
            ("<!DOCTYPE", Keyword),
            ("SYSTEM", Keyword),
            ("\"a.dtd\"", Str),
            ("id", Property),
            ("\"top\"", Str),
            ("<!-- note -->", Comment),
            ("&amp;", Constant),
            ("b", Function),
            ("x:y", Property),
            ("'2'", Str),
            ("<![CDATA[", Keyword),
        ],
    );
    for plain in ["text", "<c>"] {
        assert_plain(&found, plain);
    }
    let end = TEXT.find("</a>").unwrap() + 4;
    let start = TEXT.find("<a ").unwrap();
    assert_eq!(elements(&document), [("top".to_owned(), start..end)]);
}

#[test]
fn fences_and_org_blocks_are_coloured() {
    for name in ["xml", "SVG", "plist", "xsd", "xslt"] {
        let text = format!("# T\n\n```{name}\n<aa bb=\"1\"/>\n```\n");
        let document = highlighted(Language::Markdown, &text);
        assert_runs(&runs(&document), &[("aa", Function), ("bb", Property)]);
    }
    let text = "#+begin_src xml\n<aa bb=\"1\"/>\n#+end_src\n";
    let document = highlighted(Language::Org, text);
    assert_runs(&runs(&document), &[("aa", Function), ("bb", Property)]);
}

/// An element over many points is known in each piece of it, and those in it too.
#[test]
fn elements_in_others_are_found_over_a_long_text() {
    let text = long(1000);
    let mut document = highlighted(Language::Xml, &text);
    assert_eq!(document.defuns().iter().count(), 2001);
    assert_eq!(
        elements(&document)[0],
        ("all".to_owned(), 0..text.len() - 1)
    );
    // A key in the middle reads on to the next point, and the outer element stays whole.
    let middle = text.find("i500").unwrap();
    edit(&mut document, middle, 0, "x");
    assert_eq!(document.parse(LONG, wall), Parsed::Done);
    let painted: usize = document.pending.ranges().iter().map(Range::len).sum();
    assert!(painted <= 3 * STRIDE, "{painted}");
    settle(&mut document);
    assert_as_fresh(&document);
    assert_eq!(elements(&document)[0].1, 0..text.len());
    // The outer one's name, and its end tag.
    edit(&mut document, text.find("all\"").unwrap(), 3, "whole");
    settle(&mut document);
    assert_as_fresh(&document);
    let end = document.text.len() - 7;
    edit(&mut document, end, 7, "");
    settle(&mut document);
    assert_as_fresh(&document);
    assert_eq!(elements(&document)[0].1, 0..18);
}

/// A tag or a key that nothing ends keeps its name when an edit after it moves nothing.
#[test]
fn what_nothing_ends_keeps_its_name_through_an_edit() {
    for text in ["<a id=\"i\" b\n\nc", "<plist><dict><key>i\n\nc"] {
        let mut document = highlighted(Language::Xml, text);
        for _ in 0..2 {
            assert_eq!(elements(&document)[0].0, "i", "{text}");
            edit(&mut document, text.len(), 0, "d");
            settle(&mut document);
            assert_as_fresh(&document);
        }
    }
}

/// A pass stops at a point between an `id` and the `name` that names the element in its place.
#[test]
fn a_name_past_a_point_stays_through_an_edit_before_it() {
    let blanks = "\n".repeat(2 * STRIDE);
    let mut document = highlighted(
        Language::Xml,
        &format!("<a id=\"b\"{blanks}name=\"c\">\n</a>\n"),
    );
    for (at, old_len, new) in [(7, 0, "d"), (2, 0, " "), (8, 1, "")] {
        edit(&mut document, at, old_len, new);
        settle(&mut document);
        assert_as_fresh(&document);
    }
}

/// What edits put in: what opens and closes things.
fn pieces() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "",
        "a",
        "<",
        ">",
        "/>",
        "</a>",
        "<a>",
        "<b id=\"1\">",
        "\"",
        "'",
        "<!--",
        "-->",
        "<?",
        "?>",
        "<![CDATA[",
        "]]>",
        "\n",
        " ",
        "é",
        "<!DOCTYPE x [",
        "]>",
        "name=\"n\"",
        "&lt;",
        "<key>",
        "</item>",
        "</all>",
        "<c key='k'/>",
    ]);
    prop::collection::vec(piece, 0..4).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(cases(128))]

    /// After any edits, one after another or many at once, the highlights and the elements are
    /// what a fresh read gives.
    #[test]
    fn edits_give_what_a_fresh_read_gives(
        batches in prop::collection::vec(
            (prop::collection::vec((0..14_000usize, 0..60usize, pieces()), 1..4), any::<bool>()),
            1..6,
        ),
    ) {
        let mut document = highlighted(Language::Xml, &format!("{TEXT}{}", long(150)));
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
        let fresh = highlighted(Language::Xml, &document.text.to_string());
        prop_assert_eq!(elements(&document), elements(&fresh));
        prop_assert_eq!(runs(&document), runs(&fresh));
    }
}

#[test]
fn an_empty_text_is_read() {
    let document = highlighted(Language::Xml, "");
    assert_eq!(document.text.len(), Rope::from("").len());
    assert_eq!(elements(&document), []);
}
