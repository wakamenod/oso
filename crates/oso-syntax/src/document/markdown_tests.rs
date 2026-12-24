//! Tests of Markdown's captures: its marks, strong text, emphasis and headings, and the looks that
//! add up inside them (ADR 0351).
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{
    self, Emphasis, Heading, Link, Markup, PlainEmphasis, String, Strong,
};
use oso_core::syntax::{OrgClass, OrgLooks};

use super::highlight_tests::{assert_has, highlighted, runs};
use super::inline;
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
fn emphasis_in_strong_text_opens_right_after_a_letter_no_font_slants() {
    // A full-width comma or a letter is right against the star, with no blank between them.
    let within = inside(OrgClass::Emphasis, true, false);
    for text in [
        "**\u{524d}\u{3001}*\u{4e2d}***\n",
        "\u{5148}**\u{524d}\u{306f}*\u{4e2d}*\u{5f8c}**\u{306d}\n",
        "> **\u{524d}\n> \u{524d}\u{306f}*\u{4e2d}*\u{5f8c}**\n",
    ] {
        let runs = runs(&highlighted(Language::Markdown, text));
        let of = |part: &str| runs.iter().find(|(run, _)| run == part).map(|run| run.1);
        assert_eq!(of("\u{4e2d}"), Some(within), "{text:?}: {runs:?}");
        assert_eq!(
            runs.iter().filter(|run| run.1 == Emphasis).count(),
            0,
            "{text:?}"
        );
        assert!(runs.iter().any(|run| run.1 == Strong), "{text:?}: {runs:?}");
    }
}

#[test]
fn a_star_that_closes_after_a_letter_no_font_slants_still_does() {
    // Strong text in quotation marks or with a full-width mark at its end, right before a letter,
    // which the rules of ASCII's marks would not close.
    for (text, part, class) in [
        (
            "\u{306f}**\u{300c}\u{5f37}\u{300d}**\u{3067}\n",
            "\u{300c}\u{5f37}\u{300d}",
            Strong,
        ),
        (
            "\u{306f}**\u{6ce8}\u{ff01}**\u{3067}\n",
            "\u{6ce8}\u{ff01}",
            Strong,
        ),
        ("**\u{307e}\u{3001}**\u{6b21}\n", "\u{307e}\u{3001}", Strong),
        ("*\u{307e}\u{3001}*\u{6b21}\n", "\u{307e}\u{3001}", Emphasis),
    ] {
        assert_has(Language::Markdown, text, &[(part, class)]);
    }
}

#[test]
fn a_read_from_inside_a_stood_in_letter_gives_the_rest_of_it() {
    let text = Rope::from("**\u{306f}\u{3001}*a***");
    let range = tree_sitter::Range {
        start_byte: 0,
        end_byte: text.len(),
        start_point: tree_sitter::Point::new(0, 0),
        end_point: tree_sitter::Point::new(0, text.len()),
    };
    let letters = inline::stand_ins(&text, &[range]);
    assert_eq!(letters.len(), 1);
    let given = b"**\xe3\x81\xaf,,,*a***";
    let mut read = inline::reader(&text, "", &letters);
    for byte in (0..=2).chain(5..=given.len() + 1) {
        let rest = given.get(byte..).unwrap_or_default();
        assert_eq!(
            &*read(byte, tree_sitter::Point::new(0, byte)),
            rest,
            "{byte}"
        );
    }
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
