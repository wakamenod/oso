//! Tests of [`read`] (ADR 0367): the parts, the tags and each `{{ }}`, in whole components and in
//! ones being typed.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`, as the module it tests.

use proptest::prelude::*;

use super::*;

/// The parts of `text` in order: each text with its language's letter, tags as `t`, holes as `{`.
fn read_as(text: &str) -> Vec<(char, &str)> {
    let parts = read(text);
    let letter = |code: &Code| match code {
        Code::Html => 'h',
        Code::JavaScript => 'j',
        Code::TypeScript => 's',
        Code::Tsx => 'x',
        Code::Css => 'c',
        Code::Scss => 'y',
        Code::Other => '-',
    };
    let texts = parts
        .texts
        .iter()
        .map(|(range, code)| (range.clone(), letter(code)));
    let tags = parts.tags.iter().map(|range| (range.clone(), 't'));
    let holes = parts.holes.iter().map(|range| (range.clone(), '{'));
    let mut all: Vec<_> = texts.chain(tags).chain(holes).collect();
    all.sort_by_key(|(range, _)| range.start);
    // All of the text, once.
    let mut at = 0;
    for (range, _) in &all {
        assert!(range.start == at && range.end > at, "{all:?} of {text:?}");
        at = range.end;
    }
    assert_eq!(at, text.len(), "{all:?} of {text:?}");
    all.into_iter()
        .map(|(range, letter)| (letter, &text[range]))
        .collect()
}

#[test]
fn a_components_parts() {
    assert_eq!(
        read_as(
            "<script setup lang=\"ts\">\na < b\n</script>\n<template>\n  <p :a=\"b > {{\">{{ a < b }}</p>\n</template>\n<style\n  lang='scss'>\n</style>\n"
        ),
        [
            ('t', "<script setup lang=\"ts\">"),
            ('s', "\na < b\n"),
            ('t', "</script>"),
            ('h', "\n<template>\n  <p :a=\"b > {{\">"),
            ('{', "{{ a < b }}"),
            ('h', "</p>\n</template>\n"),
            ('t', "<style\n  lang='scss'>"),
            ('y', "\n"),
            ('t', "</style>"),
            ('h', "\n"),
        ]
    );
}

#[test]
fn the_language_is_what_lang_says() {
    for (tag, letter) in [
        ("script", 'j'),
        ("script lang=js", 'j'),
        ("script setup lang = \"tsx\" generic=\"T\"", 'x'),
        ("script a='lang=\"ts\"'", 'j'),
        ("script lang='coffee'", '-'),
        ("style", 'c'),
        ("style lang=\"less\"", 'c'),
        ("style scoped lang=scss", 'y'),
        ("style scoped lang=\"stylus\"", '-'),
        ("template lang=\"pug\"", '-'),
        ("template lang=\"html\"", 'h'),
    ] {
        let text = format!("<{tag}>\na\n");
        assert_eq!(read_as(&text).last().unwrap().0, letter, "{tag}");
    }
    assert_eq!(
        read_as("<template lang=\"pug\">\np a <b\n</template>\na"),
        [
            ('t', "<template lang=\"pug\">"),
            ('-', "\np a <b\n"),
            ('t', "</template>"),
            ('h', "\na")
        ]
    );
}

#[test]
fn a_style_in_scss_is_told_by_its_tag() {
    for (text, scss) in [
        ("<style lang=\"scss\">", true),
        ("<style\n  scoped\n  lang='scss'\n>\na", true),
        ("<style>", false),
        ("<style lang=\"css\" a=\"scss\">", false),
        ("<script lang=\"scss\">", false),
        ("</style lang=\"scss\">", false),
        ("<style lang=\"scss\"", true),
        ("<style lang=\"scss\"\na>", true),
        ("<style\n<style lang=\"scss\">", false),
        ("a <style lang=\"scss\">", false),
    ] {
        assert_eq!(starts_scss(text), scss, "{text:?}");
    }
    // Cut within a character past what is read.
    assert!(!starts_scss(&format!("<style {}", "é".repeat(MOST_LINE))));
}

#[test]
fn a_part_that_ends_on_its_line() {
    assert_eq!(
        read_as("<script src=\"./a>.ts\" lang=\"ts\" />\n<template>\n<style>a{}</style>\n<i18n>"),
        [
            ('t', "<script src=\"./a>.ts\" lang=\"ts\" />"),
            ('h', "\n<template>\n"),
            ('t', "<style>"),
            ('c', "a{}"),
            ('t', "</style>"),
            ('h', "\n<i18n>"),
        ]
    );
}

#[test]
fn where_braces_end() {
    let holes = |text: &str| -> Vec<String> {
        read(text)
            .holes
            .into_iter()
            .map(|range| text[range].to_owned())
            .collect()
    };
    assert_eq!(holes("{{ a\n  + b }}c"), ["{{ a\n  + b }}"]);
    // At the first `}}`, in a string too, as Vue has it.
    assert_eq!(holes("{{ '}}' }}"), ["{{ '}}"]);
    // Being typed: with its line, whatever comes instead of its end.
    assert_eq!(holes("{{ a\n<p>{{ b }}</p>"), ["{{ a", "{{ b }}"]);
    assert_eq!(
        holes("<template>\n{{ a <\n</template>\n<i>{{ b }}</i>"),
        ["{{ a <", "{{ b }}"]
    );
    assert_eq!(holes("{{ a <b"), ["{{ a <b"]);
    assert_eq!(
        holes("<!-- {{ a }} --> <p a='{{ b }}' v-pre>{{ c }}</p> { {"),
        ["{{ c }}"]
    );
    let many = "{{a}}".repeat(MOST_HOLES + 1);
    assert_eq!(read(&many).holes.len(), MOST_HOLES);
    assert_eq!(
        read(&many).texts,
        [(many.len() - 5..many.len(), Code::Html)]
    );
    let many = "<style>\n".repeat(MOST_TAGS + 9);
    let parts = read(&many);
    assert_eq!(parts.tags.len(), MOST_TAGS);
    assert_eq!(parts.texts.last().unwrap().0.end, many.len());
}

#[test]
fn a_tag_being_typed_ends_with_its_line() {
    assert_eq!(
        read_as("<script lang=\"ts\nlet a\n<template>\na"),
        [
            ('t', "<script lang=\"ts"),
            ('s', "\nlet a\n"),
            ('h', "<template>\na")
        ]
    );
}

proptest! {
    /// Whatever the text, its parts are all of it, once and in order.
    #[test]
    fn the_parts_are_the_text(
        pieces in prop::collection::vec(prop::sample::select(vec![
            "<script", "<script lang=\"ts\">", "</script>", "<style>", "</style>", "<template>", "<template lang='pug'>",
            "</template>", "\n", "\n", "<", ">", "/>", "{{", "}}", "{", "\"", "'", "<!--", "-->", "é", " a", "="
        ]), 0..40)
    ) {
        let text = pieces.concat();
        read_as(&text);
    }
}
