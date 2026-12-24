//! Tests of Markdown's captures: its marks, strong text, emphasis and headings, and the looks that
//! add up inside them (ADR 0351).
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::Highlight::{
    self, Emphasis, Heading, Link, Markup, PlainEmphasis, String, Strong,
};
use oso_core::syntax::{OrgClass, OrgLooks};

use super::highlight_tests::{assert_has, highlighted, runs};
use crate::language::Language;

#[test]
fn markdown_captures() {
    let text = "# Title *here*\n\n- item with `code` and **bold**\n\n\
                > a quote\n> [link](https://example.com)\n\n| a | *b* |\n|---|---|\n| c | d |\n";
    assert_has(
        Language::Markdown,
        text,
        &[
            ("#", Markup),
            ("Title ", Heading),
            ("*", Markup),
            ("- ", Markup),
            ("`", Markup),
            ("code", String),
            ("**", Markup),
            ("bold", Strong),
            ("> ", Markup),
            ("link", Link),
            ("](", Markup),
            ("https://example.com", Link),
            ("a ", Strong),
            ("|---|---|", Markup),
        ],
    );
    let runs = runs(&highlighted(Language::Markdown, text));
    let cell = |text: &str| runs.iter().find(|(run, _)| run.trim() == text);
    assert_eq!(cell("c"), None, "a row's cells are plain: {runs:?}");
}

/// `class` inside strong text or a heading, inside emphasis, or both.
fn inside(class: OrgClass, strong: bool, emphasis: bool) -> Highlight {
    let around = OrgLooks {
        strong,
        emphasis,
        ..OrgLooks::default()
    };
    Highlight::OrgNested { class, around }
}

#[test]
fn markdown_inside_strong_text_emphasis_and_headings_takes_their_looks_too() {
    use OrgClass::{InlineCode, Link as Linked, PlainEmphasis as Slanted, Strong as Bold};
    assert_has(
        Language::Markdown,
        "# A *slanted* `head`\n\n**one *two* `three` [four](u)** five\n\n*six **seven** x*\n\n\
         ***eight***\n",
        &[
            ("slanted", inside(Slanted, true, false)),
            ("head", inside(InlineCode, true, false)),
            ("one ", Strong),
            ("two", inside(Slanted, true, false)),
            ("three", inside(InlineCode, true, false)),
            ("four", inside(Linked, true, false)),
            ("six ", PlainEmphasis),
            ("seven", inside(Bold, false, true)),
            ("eight", inside(Bold, false, true)),
        ],
    );
}

#[test]
fn emphasis_with_a_letter_no_font_slants_keeps_its_colour() {
    assert_has(
        Language::Markdown,
        "*plain* and *\u{4fdd}\u{7559}*, *mixed \u{4e2d}*, *caf\u{e9} \u{1f389}*, *\u{d55c}*\n\n\
         **bold *\u{304b}* bold**\n\n***\u{4e21}*** *\u{516d} **\u{4e03}***\n",
        &[
            ("plain", PlainEmphasis),
            ("\u{4fdd}\u{7559}", Emphasis),
            ("mixed \u{4e2d}", Emphasis),
            ("caf\u{e9} \u{1f389}", PlainEmphasis),
            ("\u{d55c}", Emphasis),
            ("\u{304b}", inside(OrgClass::Emphasis, true, false)),
            // Strong text inside it is bold, in that colour.
            ("\u{4e21}", inside(OrgClass::Emphasis, true, true)),
            ("\u{4e03}", inside(OrgClass::Emphasis, true, true)),
        ],
    );
}

#[test]
fn markdown_headings_of_every_level_are_headings() {
    let text = "# One\n\n## Two\n\n### Three\n\n#### Four\n\n##### Five\n\n###### Six\n\n\
                Over\n===\n\nUnder\n---\n";
    assert_has(
        Language::Markdown,
        text,
        &[
            ("One", Heading),
            ("Two", Heading),
            ("Three", Heading),
            ("Four", Heading),
            ("Five", Heading),
            ("Six", Heading),
            ("Over", Heading),
            ("===", Markup),
            ("Under", Heading),
            ("---", Markup),
        ],
    );
}
