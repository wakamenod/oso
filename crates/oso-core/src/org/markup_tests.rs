//! Tests of a line's inline markup, on synthetic Org.
//!
//! Must not depend on: any Org file but the text written here.

use super::{Inline, inline};

fn span_texts(line: &str) -> Vec<(String, Inline)> {
    inline(line)
        .into_iter()
        .map(|(range, kind)| (line[range].to_owned(), kind))
        .collect()
}

#[test]
fn emphasis_follows_orgs_rules() {
    let s = |text: &str, kind: Inline| (text.to_owned(), kind);
    assert_eq!(
        span_texts("a *b* /c/ _d_ +e+ =f= ~g~."),
        [
            s("*b*", Inline::Strong),
            s("/c/", Inline::Emphasis),
            s("_d_", Inline::Underline),
            s("+e+", Inline::Strike),
            s("=f=", Inline::Verbatim),
            s("~g~", Inline::Code),
        ]
    );
    for line in [
        "a*b*",
        "* b*",
        "*b *",
        "*b*c",
        "**",
        "=",
        "a = b = c",
        "2*3*4",
    ] {
        assert_eq!(span_texts(line), [], "{line:?}");
    }
    assert_eq!(span_texts("(*b*)"), [s("*b*", Inline::Strong)]);
    assert_eq!(span_texts("-*b*-"), [s("*b*", Inline::Strong)]);
    assert_eq!(span_texts("\"=b=\""), [s("=b=", Inline::Verbatim)]);
    assert_eq!(span_texts("*b*\\x"), [s("*b*", Inline::Strong)]);
    assert_eq!(span_texts("\u{200B}*b*"), []);
    // The first closer ends the span.
    assert_eq!(span_texts("*a* b*"), [s("*a*", Inline::Strong)]);
}

#[test]
fn emphasis_nests_and_verbatim_holds_no_markup() {
    let s = |text: &str, kind: Inline| (text.to_owned(), kind);
    assert_eq!(
        span_texts("*a /b/ c*"),
        [s("*a /b/ c*", Inline::Strong), s("/b/", Inline::Emphasis)]
    );
    assert_eq!(span_texts("=a *b* c="), [s("=a *b* c=", Inline::Verbatim)]);
    // A span inside another ends before it.
    assert_eq!(span_texts("*a /b* c/"), [s("*a /b*", Inline::Strong)]);
}

#[test]
fn links_are_found_with_their_parts() {
    let line = "see [[https://a.org/x][the site]] and [[file:b.org]].";
    let spans = inline(line);
    assert_eq!(spans.len(), 2);
    let (
        range,
        Inline::Link {
            target,
            description,
        },
    ) = spans[0].clone()
    else {
        panic!("{spans:?}");
    };
    assert_eq!(&line[range], "[[https://a.org/x][the site]]");
    assert_eq!(&line[target], "https://a.org/x");
    assert_eq!(&line[description.unwrap()], "the site");
    let (
        range,
        Inline::Link {
            target,
            description,
        },
    ) = spans[1].clone()
    else {
        panic!("{spans:?}");
    };
    assert_eq!(&line[range], "[[file:b.org]]");
    assert_eq!(&line[target], "file:b.org");
    assert_eq!(description, None);
    for line in ["[[]]", "[[a]", "[[a[b]]", "[[a][]]", "[[a]x", "[a]"] {
        assert_eq!(inline(line), [], "{line:?}");
    }
}

#[test]
fn plain_links_end_before_closing_punctuation() {
    let line = "go to https://example.org/a_b*c, or (http://x.y).";
    let texts: Vec<_> = span_texts(line).into_iter().map(|(t, _)| t).collect();
    assert_eq!(texts, ["https://example.org/a_b*c", "http://x.y"]);
    assert_eq!(inline("xhttps://a.b"), []);
    assert_eq!(inline("https://"), []);
    // A link in emphasis ends with it.
    let texts: Vec<_> = span_texts("*see https://a.b*")
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert_eq!(texts, ["*see https://a.b*", "https://a.b"]);
}

#[test]
fn markup_in_a_link_is_the_links() {
    let texts: Vec<_> = span_texts("[[x][*b*]] *c*")
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert_eq!(texts, ["[[x][*b*]]", "*c*"]);
}

#[test]
fn non_ascii_text_around_markers() {
    let s = |text: &str, kind: Inline| (text.to_owned(), kind);
    assert_eq!(span_texts("日本 *語* é"), [s("*語*", Inline::Strong)]);
    assert_eq!(span_texts("語*b*"), []);
    assert_eq!(
        span_texts("a\u{3000}=b=\u{3000}"),
        [s("=b=", Inline::Verbatim)]
    );
}
