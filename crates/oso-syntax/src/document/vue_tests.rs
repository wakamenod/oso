//! Tests of Vue components (ADR 0367): the colours of their parts and tags, what stays in a part, the
//! outline, fences and Org blocks, edits against reading anew, and parts that are too slow.
//!
//! Must not depend on: the worker; these call a document directly.

use std::cell::RefCell;
use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Property, String, Type,
};
use oso_core::syntax::{Defun, Splice};
use proptest::prelude::*;

use super::highlight_tests::{assert_runs, highlighted, highlighted_with, runs};
use super::tests::{LONG, apply, cases};
use super::{Document, Highlighted, Parsed, wall};
use crate::language::Language;
use crate::queries::Queries;

const VUE: &str = r#"<script setup lang="ts" generic="T">
import A from './A.vue'
const n = ref<Array<string>>([]); // </div>
function go(a: number) { return a < 3 }
</script>

<template>
  <div v-if="a < b && c > d" :class="{ on: x > 1 }" @click.prevent="go($event)">
    {{ a < b ? 'x' : "y" }} {{ f<string>(a) }}&amp;
    <A v-model:title="t" /><!-- {{ note }} -->
  </div>
</template>

<style scoped lang="scss">
.on { color: red; }
</style>
"#;

/// Every byte of the first `part` of `text` is `highlight`, or plain.
#[track_caller]
pub(super) fn assert_all(
    document: &Document,
    text: &str,
    part: &str,
    highlight: Option<Highlight>,
) {
    let at = text.find(part).expect("a part of the text");
    for byte in at..at + part.len() {
        assert_eq!(
            document.highlights().at(byte),
            highlight,
            "{part:?} at {byte}"
        );
    }
}

fn names(document: &Document) -> Vec<std::string::String> {
    let text = document.text.to_string();
    document
        .defuns()
        .iter()
        .map(|defun| text[defun.name.clone()].to_owned())
        .collect()
}

#[test]
fn each_part_has_its_languages_colours() {
    let document = highlighted(Language::Vue, VUE);
    assert_runs(
        &runs(&document),
        &[
            ("script", Function),
            ("setup", Property),
            ("lang", Property),
            ("\"ts\"", String),
            ("import", Keyword),
            ("'./A.vue'", String),
            ("// </div>", Comment),
            ("go", Function),
            ("number", Type),
            ("template", Function),
            ("div", Function),
            ("v-if", Property),
            (":class", Property),
            ("@click.prevent", Property),
            ("&amp;", Constant),
            ("v-model:title", Property),
            ("<!-- {{ note }} -->", Comment),
            ("style", Function),
            ("scoped", Property),
            ("color", Property),
        ],
    );
    assert_all(&document, VUE, "a < b && c > d", None);
    assert_all(&document, VUE, "{{ a < b ? ", None);
    assert_all(&document, VUE, "'x'", Some(String));
    assert_all(&document, VUE, "\"y\"", Some(String));
    assert_all(
        &document,
        VUE,
        "string>(a)".split('>').next().unwrap(),
        Some(Type),
    );
    assert_eq!(names(&document), ["go"]);
}

/// A style in SCSS has the colours a `.scss` file has, here, in a fence and in an Org block, and one in CSS has its own.
#[test]
fn a_style_in_scss_has_its_own_colours() {
    let code = "$a: 1px; // b\n@mixin c($d) { &:hover { width: #{$d}; } }\n";
    let text = format!(
        "<style>\n.e {{}}\n</style>\n<style scoped lang=\"scss\">\n{code}</style>\n<style lang=\"scss\">\n{code}</style>\n"
    );
    let wanted = runs(&highlighted(Language::Scss, code));
    assert!(wanted.len() > 8, "{wanted:?}");
    for (language, text) in [
        (Language::Vue, text.clone()),
        (Language::Markdown, format!("Text.\n\n```vue\n{text}```\n")),
        (Language::Org, format!("#+begin_src vue\n{text}#+end_src\n")),
    ] {
        let document = highlighted(language, &text);
        let mut from = 0;
        for _ in 0..2 {
            let start = from + text[from..].find(code).unwrap();
            from = start + code.len();
            let found: Vec<_> = (0..code.len())
                .map(|at| document.highlights().at(start + at))
                .collect();
            let alone = highlighted(Language::Scss, code);
            let alone: Vec<_> = (0..code.len())
                .map(|at| alone.highlights().at(at))
                .collect();
            assert_eq!(found, alone, "{language:?}");
        }
        // None of its rules are in the outline, as none of CSS's are.
        assert_eq!(document.defuns().iter().count(), 0, "{language:?}");
    }
}

/// An edit in a style in SCSS reaches what its reader says, and no more than the style.
#[test]
fn a_style_in_scss_follows_edits() {
    let text = "<style lang=\"scss\">\n$a: 1;\n$b: 2;\n</style>\n<style lang=\"scss\">\n$c: 3;\n</style>\n";
    assert_follows(text, "$a", "/* $a", "$b", [Some(Property), Some(Comment)]);
    assert_follows(text, "$a", "/* $a", "$c", [Some(Property), Some(Property)]);
    assert_follows(text, "scss", "less", "2", [Some(Constant), None]);
    assert_follows(
        text,
        "</style>\n<style lang=\"scss\">\n",
        "",
        "$c",
        [Some(Property), Some(Property)],
    );
    assert_follows(
        "<style>\n@mixin a { b: $c }\n</style>\n",
        "<style",
        "<style lang=\"scss\"",
        "$c",
        [None, Some(Property)],
    );
}

/// A script that closes itself holds nothing: what follows has its colours.
#[test]
fn a_script_with_a_source_takes_in_nothing() {
    let text = "<script src=\"./x.ts\" lang=\"ts\" />\n<template>\n<p id=\"a\"/>\n</template>\n<style>\n/* c */\n</style>\n";
    let document = highlighted(Language::Vue, text);
    assert_runs(
        &runs(&document),
        &[
            ("\"./x.ts\"", String),
            ("p", Function),
            ("id", Property),
            ("/* c */", Comment),
        ],
    );
}

/// What is not closed in one script paints nothing outside it, though both scripts are one tree.
#[test]
fn a_part_paints_only_itself() {
    let text = "<script>\nfunction a() { b(`c\n</script>\n<template>\n<p>d</p>\n</template>\n<script setup>\nlet e\n</script>\n";
    let document = highlighted(Language::Vue, text);
    assert_all(&document, text, "d", None);
    assert_all(&document, text, "p", Some(Function));
    for defun in document.defuns().iter() {
        assert!(
            defun.range.end <= text.find("</script>").unwrap(),
            "{defun:?}"
        );
    }
    // A template oso does not read is plain, and its tags are not.
    let pug = "<template lang=\"pug\">\np(a=\"b\") c <d\n</template>\n";
    let document = highlighted(Language::Vue, pug);
    assert_all(&document, pug, "p(a=\"b\") c <d", None);
    assert_all(&document, pug, "template", Some(Function));
}

/// The outline goes over every script, in the file's order, whatever language each is in.
#[test]
fn the_outline_is_in_the_files_order() {
    let text = "<script lang=\"ts\">\nexport class A { b() {} }\n</script>\n<style>\n.c {}\n</style>\n<script setup>\nfunction d() {}\n</script>\n";
    assert_eq!(names(&highlighted(Language::Vue, text)), ["A", "b", "d"]);
}

#[test]
fn an_interfaces_method_in_a_script() {
    let text = "<script lang=\"ts\">\ninterface A { get(): void }\nclass B { put() {} }\n</script>\n<p>get</p>\n";
    let document = highlighted(Language::Vue, text);
    assert!(Language::Vue.may_declare_only(text));
    assert!(document.declares_only(text.find("get").unwrap()));
    assert!(!document.declares_only(text.find("put").unwrap()));
    assert!(!document.declares_only(text.rfind("get").unwrap()));
}

/// A fence, one in a quote, whose lines start with `> `, and an Org block have the same colours.
#[test]
fn components_in_markdown_and_org() {
    let code = "<script setup lang=\"ts\">\nconst a: number = 1\n</script>\n<template>\n  <p :b=\"c(8)\" @d=\"e = 'f' + g\">{{ d < 9 }}</p>\n</template>\n<style>\n.f { color: red }\n</style>\n";
    let quoted: std::string::String = code.lines().map(|line| format!("> {line}\n")).collect();
    for (language, text) in [
        (Language::Markdown, format!("Text.\n\n```vue\n{code}```\n")),
        (Language::Markdown, format!("> ```vue\n{quoted}> ```\n")),
        (Language::Org, format!("#+begin_src vue\n{code}#+end_src\n")),
    ] {
        let document = highlighted(language, &text);
        assert_runs(
            &runs(&document),
            &[
                ("script", Function),
                ("\"ts\"", String),
                ("const", Keyword),
                ("number", Type),
                ("p", Function),
                (":b", Property),
                ("c", Function),
                ("8", Constant),
                ("'f'", String),
                ("9", Constant),
                ("color", Property),
            ],
        );
    }
}

/// Lines that leave a part whose language is given up in the same parse lose their colours too, though
/// no tree is left to say that they changed.
#[test]
fn lines_that_leave_a_part_too_slow_are_plain() {
    let half = "let a = [1, 2, 3];\n".repeat(5_000);
    let text = format!("<script>\n{half}{half}</script>\n");
    let mut document = highlighted(Language::Vue, &text);
    let last = text.rfind("let").unwrap();
    assert_eq!(document.highlights().at(last), Some(Keyword));
    let new = "</script>\n<script lang=\"coffee\">\n".to_owned();
    let splice = Splice {
        start: "<script>\n".len() + half.len(),
        old_len: 0,
        new_len: new.len(),
    };
    let now = apply(&Rope::from(text.as_str()), &[(splice, new)]);
    document.edit(&[splice], &now);
    // For the parse alone, which stops after its first slice.
    let limit = std::mem::replace(&mut document.limits.1, Duration::ZERO);
    while document.parse(Duration::from_micros(1), wall) == Parsed::Paused {}
    document.limits.1 = limit;
    let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    let trees = document.parts.as_ref().unwrap();
    let mut scripts = trees
        .trees()
        .filter(|(language, _)| *language == Language::JavaScript);
    assert!(scripts.all(|(_, tree)| tree.is_none()));
    assert_all(&document, &now.to_string(), &half, None);
    assert_eq!(document.highlights().at(last + splice.new_len), None);
}

/// Text that is a language's own trouble leaves its parts plain, and no other's.
#[test]
fn a_part_too_slow_to_parse_is_plain_alone() {
    let script = "let a = [1, 2, 3];\n".repeat(20_000);
    let text = format!("<template>\n<p id=\"b\"></p>\n</template>\n<script>\n{script}</script>\n");
    let mut document = Document::new(Language::Vue, Rope::from(text.as_str()));
    let has = |document: &Document, language| {
        let mut trees = document.parts.iter().flat_map(|parts| parts.trees());
        trees.any(|(of, tree)| of == language && tree.is_some())
    };
    // The template's parse has all its time, on a slow machine too; the script's then has none.
    let slice = Duration::from_millis(1);
    while !has(&document, Language::Html) {
        assert_eq!(document.parse(slice, wall), Parsed::Paused);
    }
    let limit = std::mem::replace(&mut document.limits.0, slice);
    while document.parse(slice, wall) == Parsed::Paused {}
    document.limits.0 = limit;
    let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    assert_all(&document, &text, "let a", None);
    assert_all(&document, &text, "id", Some(Property));
    assert!(!has(&document, Language::JavaScript));
}

/// The trees of `document`, or none if one holds an error or is not there.
fn clean(document: &Document) -> bool {
    let trees = document.parts.as_ref().expect("a component's trees");
    // A style in SCSS has none.
    (trees
        .trees()
        .filter(|(language, _)| *language != Language::Scss))
    .all(|(_, tree)| tree.is_some_and(|tree| !tree.root_node().has_error()))
}

pub(super) type Found = (Vec<(std::ops::Range<usize>, Option<Highlight>)>, Vec<Defun>);

pub(super) fn found(document: &Document) -> Found {
    let highlights = document.highlights();
    (
        highlights.runs(0..highlights.len()).collect(),
        document.defuns().iter().cloned().collect(),
    )
}

/// What an edit puts in: whole pieces, so that many texts hold no error; what opens or closes
/// something of several lines, whose colours change past the edited line; and halves of tags.
const PIECES: [&str; 42] = [
    "\n<style lang=\"scss\">\n$w: 1; // x\n</style>\n",
    "\n<style lang=\"scss\">\n",
    "//",
    "#{",
    "",
    "",
    "=",
    "\"",
    ">",
    "<script q\n",
    "\n",
    " a",
    "<p>b</p>",
    "{{ a < b }}",
    "{{",
    "}}",
    "/*",
    "*/",
    "`",
    "<!--",
    "-->",
    "\n<script>\nlet c = `\n`\n</script>\n",
    "\n<script lang=\"ts\">\nfunction d() {\n}\n</script>\n",
    "\n<style>\n.e {}\n</style>\n",
    "\n<script>\n",
    "\n</script>\n",
    "\n<style>\n",
    "\n</style>\n",
    "\n<template>\n",
    "\n</template>\n",
    "\n<script src=\"f\" />\n",
    "\u{e9}",
    "<p :q=\"{ r: 1,\n s: 't' }\"/>",
    "{{ u /* v\n w */ }}",
    ":",
    "@",
    "'",
    "<i v-for=\"(x, y) in\n 9\"/>",
    "gql`",
    "gql",
    "/* GraphQL */ `",
    "${",
];

/// A part's tree is told of each edit: without it the parser takes a text of the same length for the
/// same one. The smallest case that the test below found.
#[test]
fn a_part_follows_an_edit_of_the_same_length() {
    let text = "<script>\nlet a\n</script>\n<style>\n.k { color: red }\n</style>\n";
    assert_follows(text, ".k", ">k", "k", [Some(Type), Some(Function)]);
}

/// Lines far from an edit whose colours it changes are painted again, as their part's tree says.
#[test]
fn a_part_follows_an_edit_some_lines_above() {
    let text = "<script>\nlet a\nlet b\nlet word /* c */\n</script>\n";
    assert_follows(text, "let a", "/* a", "word", [None, Some(Comment)]);
}

/// A component of several lines a part, and a tag too, in which most of `PIECES` leave no error
/// somewhere.
const EDITED: &str = "<script\n  n\n  o=\"p\"\n>\nlet a = 1\nlet b = /* c */ `d\n`\nconst q = gql`\n  query r { s }\n  ${t} # u\n`\nfunction e() {\n  return 2\n}\n</script>\n\n\
     <template>\n  <p>\n    f {{ g\n    < h }}\n  </p>\n  <b\n :a=\"[1,\n 'c']\"\n d=\"e\n 2\"/>\n  <!-- i -->\n  j\n</template>\n\n\
     <style>\n.k { color: red }\n/* l */\n.m { margin: 0 }\n</style>\n\
     <style lang=\"scss\">\n$s: 1;\n.t {\n  u: $s; // v\n  &:w { x: #{$s} }\n}\n/* y\n z */\n@mixin a { b: c }\n</style>\n";

/// `text`, coloured, then with `new` for the first `old`, coloured again: as when read anew, with `word`
/// in the first of `colours`, then in the second.
#[track_caller]
pub(super) fn assert_follows(
    text: &str,
    old: &str,
    new: &str,
    word: &str,
    colours: [Option<Highlight>; 2],
) {
    assert_follows_in(Language::Vue, text, old, new, word, colours);
}

/// [`assert_follows`] in `language`.
#[track_caller]
pub(super) fn assert_follows_in(
    language: Language,
    text: &str,
    old: &str,
    new: &str,
    word: &str,
    colours: [Option<Highlight>; 2],
) {
    let mut document = highlighted(language, text);
    assert_all(&document, text, word, colours[0]);
    // The edit is what differs: the lines that stay are not edited.
    let same = (old.bytes().rev().zip(new.bytes().rev()))
        .take_while(|(a, b)| a == b)
        .count();
    let start = text.find(old).unwrap();
    let (old, new) = (&old[..old.len() - same], &new[..new.len() - same]);
    let splice = Splice {
        start,
        old_len: old.len(),
        new_len: new.len(),
    };
    let now = apply(&Rope::from(text), &[(splice, new.to_owned())]);
    document.edit(&[splice], &now);
    let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    let now = now.to_string();
    assert_all(&document, &now, word, colours[1]);
    assert_eq!(found(&document), found(&highlighted(language, &now)));
}

/// An edit in the first line of a tag of several changes the lines below it. No tree has a part's own
/// tag, so none says so, whether the tag ends elsewhere now or where it did.
#[test]
fn a_tag_of_several_lines_follows_an_edit_in_its_first() {
    let text = "<script lang=\"coffee\"\n  setup\n>\na = 1\n</script>\n";
    assert_follows(
        text,
        "\n  setup",
        ">\n  setup",
        "setup",
        [Some(Property), None],
    );
    let text = "<script lang=\"coffee\">\nb' setup>\n</script>\n";
    assert_follows(text, ">\nb", " a='>\nb", "setup", [None, Some(Property)]);
    let text = "<script lang=\"ts\" a\n  setup\n>\n</script>\n";
    assert_follows(
        text,
        "\n  setup",
        "=\n  setup",
        "setup",
        [Some(Property), Some(String)],
    );
}

/// One edit: where, in thousandths of the text, how many bytes go, and what is put in.
pub(super) type Drawn = (usize, usize, usize);

/// `drawn` as splices of `text`, each putting in one of `pieces`, in order and apart, on characters'
/// boundaries.
pub(super) fn splices(
    text: &str,
    pieces: &[&str],
    mut drawn: Vec<Drawn>,
) -> Vec<(Splice, std::string::String)> {
    let floor = |at: usize| {
        let mut at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    drawn.sort_unstable();
    let mut batch: Vec<(Splice, std::string::String)> = Vec::new();
    for (at, len, piece) in drawn {
        // At a line's start three times in four, where the parts' tags are.
        let mut start = floor(text.len() * at / 1000);
        if at % 4 != 0 {
            start = text[..start].rfind('\n').map_or(0, |at| at + 1);
        }
        let end = floor(start + len);
        if (batch.last()).is_none_or(|(last, _)| last.start + last.old_len < start) {
            let new = pieces[piece].to_owned();
            let (old_len, new_len) = (end - start, new.len());
            batch.push((
                Splice {
                    start,
                    old_len,
                    new_len,
                },
                new,
            ));
        }
    }
    batch
}

/// Edited and painted after each batch, or in slices with edits between, a component has the
/// colours and the outline that reading it anew gives, wherever no tree holds an error.
#[test]
fn edits_give_what_reading_anew_does() {
    // Compiled once for all cases; each case still reads its texts anew.
    let queries = RefCell::new(Queries::new());
    proptest!(cases(256), |(
        batches in prop::collection::vec(
            prop::collection::vec(
                (0usize..=1000, prop::sample::select(vec![0usize, 0, 0, 1, 9, 60]), 0..PIECES.len()),
                1..3,
            ),
            1..6,
        ),
        slices in prop::collection::vec(prop::sample::select(vec![0u64, 60, 1_000_000, 1_000_000]), 6),
    )| {
        let mut queries = queries.borrow_mut();
        let mut text = Rope::from(EDITED);
        let mut document = highlighted_with(&mut queries, Language::Vue, EDITED);
        let last = batches.len() - 1;
        for (at, (drawn, micros)) in batches.into_iter().zip(slices).enumerate() {
            let batch = splices(&text.to_string(), &PIECES, drawn);
            text = apply(&text, &batch);
            let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&splices, &text);
            let slice = if at == last { LONG } else { Duration::from_micros(micros) };
            let done = document.highlight(&mut queries, &[], slice, wall);
            prop_assert_eq!(document.highlights().len(), text.len());
            if done != Highlighted::Done {
                continue;
            }
            let fresh = highlighted_with(&mut queries, Language::Vue, &text.to_string());
            if clean(&document) && clean(&fresh) {
                prop_assert_eq!(found(&document), found(&fresh), "{}", text);
            }
        }
    });
}
