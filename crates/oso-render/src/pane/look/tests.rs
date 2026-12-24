//! Tests of a look: a changed word's in a git status is its text's own.
//!
//! Must not depend on: the GPU, `rows` or `scene`.

use oso_core::syntax::{Highlight, OrgClass, OrgLooks};

use super::Look;

/// Markup inside a span of emphasis.
fn nested(class: OrgClass, strong: bool, strike: bool) -> Highlight {
    Highlight::OrgNested {
        class,
        around: OrgLooks {
            strong,
            strike,
            ..OrgLooks::default()
        },
    }
}

/// A changed word's looks are its markup's own, as the core says them, so that a git status's
/// changed word is drawn as the text beside it is (ADR 0354).
#[test]
fn a_refined_word_looks_as_its_markup_does() {
    let mut markup = vec![
        Highlight::Strong,
        Highlight::Emphasis,
        Highlight::Underline,
        Highlight::Strike,
        Highlight::Heading,
        Highlight::PlainEmphasis,
        Highlight::Todo,
        Highlight::Done,
        Highlight::OrgHeading(0),
        Highlight::Link,
        Highlight::Markup,
        Highlight::Code,
        Highlight::Keyword,
    ];
    for class in [OrgClass::Emphasis, OrgClass::Strong, OrgClass::Meta] {
        markup.extend([nested(class, true, false), nested(class, false, true)]);
    }
    for highlight in markup {
        let looks = highlight.markup_looks();
        for refined in [Highlight::DiffRefineAddedIn, Highlight::DiffRefineRemovedIn] {
            assert_eq!(
                Look::of(Some(refined(looks))),
                Look::of(Some(highlight)),
                "{highlight:?}"
            );
        }
    }
}
