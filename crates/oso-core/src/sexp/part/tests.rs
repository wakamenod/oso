//! Tests of [`Syntax::at`] (ADR 0367): the part each line of a component is in, wherever the text's
//! pieces end, and the bound on what is read.
//!
//! Must not depend on: `editor`, `window` or `command`, as the module it tests.

use super::super::tests::display;
use super::*;

/// The letter of the part at each line's start and end in `text`: `h`, `s`, `c`, or `y` for SCSS.
fn parts(text: &str) -> String {
    let display = display(text);
    let syntax = Syntax::new(&display, None, Table::Vue);
    let mut kept = Parts::new();
    let mut at = 0;
    text.split_inclusive('\n')
        .map(|line| {
            let of = |offset| match syntax.at(offset, &mut WalkBudget::new()).unwrap().table() {
                Table::Html => 'h',
                Table::Script => 's',
                Table::Css => 'c',
                Table::Scss => 'y',
                other => panic!("{other:?}"),
            };
            let end = at + line.trim_end_matches('\n').len();
            let (first, last) = (of(at), of(end));
            assert_eq!(first, last, "{line:?}");
            // Read in order, with what was read before kept, it is the same.
            let budget = &mut WalkBudget::new();
            let one = syntax.at(at, budget).unwrap().table();
            assert_eq!(syntax.at_with(at, &mut kept).unwrap().table(), one);
            at += line.len();
            first
        })
        .collect()
}

#[test]
fn a_tag_at_a_lines_start_starts_and_ends_a_part() {
    assert_eq!(
        parts(
            "<script setup lang=\"ts\">\na\n\n</script>\n\n<template>\n  b\n  <style>\n</template>\n<style scoped>\nc\n</style>\nd"
        ),
        "hsshhhhhhhchh"
    );
    // Not a part's tag: a name that goes on, another tag, or one that is indented.
    assert_eq!(parts("<script>\n<scripts>\n<div>\n  </script>\na"), "hssss");
    assert_eq!(parts("<script\n  setup\n>\na"), "hsss");
    assert_eq!(parts("a\r\n<style>\r\nb\r\n</style>\r\n"), "hhch");
    assert_eq!(parts(""), "");
}

/// The text's pieces end anywhere: the tag may stand across two of them, or start one.
#[test]
fn a_tag_across_the_texts_pieces_is_found() {
    for before in 0..700 {
        let text = format!("{}\n<style>\na\n</style>\nb", "x".repeat(before));
        assert_eq!(parts(&text), "hhchh", "{before}");
    }
}

#[test]
fn a_part_that_starts_too_far_back_is_not_known() {
    let text = format!("<script>\n{}", "let a = 1;\n".repeat(300_000));
    let display = display(&text);
    let syntax = Syntax::new(&display, None, Table::Vue);
    let at = |offset, budget: &mut WalkBudget| syntax.at(offset, budget).map(|s| s.table());
    assert_eq!(at(1 << 20, &mut WalkBudget::new()), Ok(Table::Script));
    assert_eq!(
        at(text.len(), &mut WalkBudget::new()),
        Err(ScanError::TooFar)
    );
    // Many cursors share one budget.
    let mut budget = WalkBudget::for_cursors(100);
    assert!((0..100).any(|_| at(1 << 20, &mut budget).is_err()));
}

#[test]
fn expressions_are_read_by_the_part_they_are_in() {
    let read = |text: &str, from: &str| {
        let display = display(text);
        let syntax = Syntax::new(&display, None, Table::Vue);
        let found =
            super::super::sexp_at(&syntax, text.find(from).unwrap(), &mut WalkBudget::new());
        text[found.unwrap().unwrap()].to_owned()
    };
    let text = "<template>\n<b a-c>d</b>\n</template>\n<script>\nf(')', $x)\n</script>\n<style>\na-b {}\n</style>";
    assert_eq!(read(text, "<b a"), "<b a-c>");
    assert_eq!(read(text, "(')'"), "(')', $x)");
    assert_eq!(read(text, "$x"), "$x");
    assert_eq!(read(text, "a-b"), "a-b");
}

/// A part that ends on the line it starts on holds nothing after it.
#[test]
fn a_part_on_one_line_ends_there() {
    assert_eq!(
        parts("<script src=\"a>.ts\" />\nb\n<style>c {}</style>\nd\n<style\n/>\ne"),
        "hhhhhcc"
    );
}

proptest::proptest! {
    /// Each line is in the part that `vue::read`, which colours follow, says.
    #[test]
    fn lines_are_in_the_parts_vue_reads(
        lines in proptest::collection::vec(proptest::sample::select(vec![
            "<script>", "<script lang=\"ts\"", "<script src='a' />", "<script>a</script>", "</script>", "<style>",
            "<style>a{}</style> b", "</style>", "<style lang=\"scss\">", "<style lang='scss'", "<template>", "</template>", " <style>", "a", "{{", "}}", "\">", "",
        ]), 0..14)
    ) {
        let text = lines.join("\n");
        let read = crate::vue::read(&text);
        let mut at = 0;
        for (line, part) in text.split_inclusive('\n').zip(parts(&text).chars()) {
            // A tag's own line is the template's, and its other lines are the part's.
            let in_text = read.texts.iter().find(|(range, _)| range.contains(&at));
            if let Some((_, code)) = in_text.filter(|_| !line.starts_with('<')) {
                let read = match code {
                    crate::vue::Code::Html | crate::vue::Code::Other => 'h',
                    crate::vue::Code::Css => 'c',
                    crate::vue::Code::Scss => 'y',
                    _ => 's',
                };
                proptest::prop_assert_eq!(read, part, "{:?} in {:?}", line, text);
            }
            at += line.len();
        }
    }
}

/// The letter of the part of each line of `text`, a literate file: `p` for prose or `h` for Haskell.
fn literate_parts(text: &str) -> String {
    let display = display(text);
    let syntax = Syntax::new(&display, None, Table::Literate);
    let mut kept = Parts::new();
    let mut at = 0;
    text.split_inclusive('\n')
        .map(|line| {
            let table = syntax.at(at, &mut WalkBudget::new()).unwrap().table();
            assert_eq!(syntax.at_with(at, &mut kept).unwrap().table(), table);
            at += line.len();
            match table {
                Table::Fundamental => 'p',
                Table::Haskell => 'h',
                other => panic!("{other:?}"),
            }
        })
        .collect()
}

/// As `crate::literate` reads the file, wherever the text's pieces end (ADR 0375).
#[test]
fn a_literate_files_code_is_haskells() {
    let text =
        "a\n> b\n\n\\begin{code}\nc\n> d\n \\end{code}\n\\end{code}\ne \\begin{code}\n>\nf\n";
    assert_eq!(literate_parts(text), "phpphhhpphp");
    for before in 0..700 {
        let text = format!("{}\n{text}", "x".repeat(before));
        assert_eq!(literate_parts(&text), "pphpphhhpphp", "{before}");
    }
}
