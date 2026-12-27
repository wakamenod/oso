//! Tests of the code in a Vue template (ADR 0367): how a directive's value is read, what an
//! expression paints, and the limits past which it is not read.
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{self, Comment, Constant, Function, Keyword, Property, String};
use oso_core::syntax::Splice;

use super::highlight_tests::highlighted;
use super::tests::{LONG, apply};
use super::vue_tests::{assert_all, assert_follows};
use super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

/// The coloured runs of `tag`, on an element of a template; the element's text is always plain.
fn directive(tag: &str) -> Vec<(std::string::String, Highlight)> {
    let text = format!("<template>\n<b {tag}>z</b>\n</template>\n");
    let document = highlighted(Language::Vue, &text);
    assert_all(&document, &text, ">z<", None);
    let at = text.find(tag).unwrap();
    let runs = document.highlights().runs(at..at + tag.len());
    runs.filter_map(|(range, class)| Some((text[range].to_owned(), class?)))
        .collect()
}

/// `tag`'s coloured runs are `found`.
#[track_caller]
fn assert_directive(tag: &str, found: &[(&str, Highlight)]) {
    let own: Vec<_> = (found.iter())
        .map(|(text, class)| ((*text).to_owned(), *class))
        .collect();
    assert_eq!(directive(tag), own, "{tag}");
}

const QUOTE: (&str, Highlight) = ("\"", String);

/// A value is an object where Vue reads one, not a block; an event does statements.
#[test]
fn a_directives_value_is_read_as_vue_reads_it() {
    let (on, one, go) = (("on", Property), ("1", Constant), ("go", Function));
    let name = (":c", Property);
    assert_directive(":c=\"{ on: 1 }\"", &[name, QUOTE, on, one, QUOTE]);
    let name = ("@c", Property);
    assert_directive("@c=\"a = 1; go()\"", &[name, QUOTE, one, go, QUOTE]);
    let name = ("v-on:c", Property);
    let found = [name, QUOTE, ("if", Keyword), go, QUOTE];
    assert_directive("v-on:c=\"if (a) go()\"", &found);
    let name = ("v-if", Property);
    let found = [name, QUOTE, ("// 1", Comment), QUOTE];
    assert_directive("v-if=\"!a // 1\"", &found);
}

/// A loop's two halves are read apart, and a slot's names as a function's.
#[test]
fn a_loop_and_a_slot_name_things() {
    let (one, name) = (("1", Constant), ("v-for", Property));
    let (inside, of) = (("in", Keyword), ("of", Keyword));
    let found = [name, QUOTE, inside, ("go", Function), one, QUOTE];
    assert_directive("v-for=\"(a, i) in go(1)\"", &found);
    assert_directive("v-for=\"{ a = 1 } of b\"", &[name, QUOTE, one, of, QUOTE]);
    // Being typed.
    assert_directive("v-for=\"a i\"", &[name, QUOTE, QUOTE]);
    assert_directive("#c=\"{ a = 1 }\"", &[("#c", Property), QUOTE, one, QUOTE]);
}

#[test]
fn what_is_no_directive_is_as_in_html() {
    assert_directive("c=\"1\"", &[("c", Property), ("\"1\"", String)]);
    assert_directive("v-else", &[("v-else", Property)]);
    assert_directive(":c=\"\"", &[(":c", Property), ("\"\"", String)]);
}

/// What an expression leaves open paints nothing past its own end, in a value and in `{{ }}`.
#[test]
fn an_expression_with_an_error_paints_only_itself() {
    for open in [
        "'d", "`d", "/* d", "d ? {", "((", "d // 'e", ")", "}", "d => {",
    ] {
        let found = directive(&format!(":c=\"{open}\" e=\"f\""));
        assert_eq!(found[0], (":c".to_owned(), Property), "{open}");
        let last = [("e".to_owned(), Property), ("\"f\"".to_owned(), String)];
        assert_eq!(found[found.len() - 2..], last, "{open}");
        let text = format!("<template>\n<p>{{{{ {open} }}}} g</p> h {{{{ 1 }}}}\n</template>\n");
        let document = highlighted(Language::Vue, &text);
        for plain in ["}} g</", "> h {{"] {
            assert_all(&document, &text, plain, None);
        }
        assert_all(&document, &text, "1", Some(Constant));
    }
}

/// An expression past the limit has the colours it has without this step: a value HTML's string.
#[test]
fn an_expression_too_long_is_not_read() {
    let long = |len: usize| format!("[{}]", "1,".repeat(len / 2 - 1));
    let most = super::expressions::MOST;
    for (len, found) in [(most - 4, Some(Constant)), (most + 2, None)] {
        let text = format!("<template>\n{{{{{}}}}}\n</template>\n", long(len));
        let document = highlighted(Language::Vue, &text);
        assert_eq!(document.highlights().at(text.rfind("1,").unwrap()), found);
        let text = format!("<template>\n<p :a=\"{}\"/>\n</template>\n", long(len));
        let document = highlighted(Language::Vue, &text);
        let found = found.or(Some(String));
        assert_eq!(document.highlights().at(text.rfind("1,").unwrap()), found);
    }
}

/// A value that a part's tag comes to cut in two is HTML's again, on its lines above that too.
#[test]
fn a_value_cut_in_two_is_no_code() {
    let text = "<template>\n<p :a=\"{ word: 1,\n\n b: 2 }\"/>\n</template>\n";
    let colours = [Some(Property), Some(String)];
    assert_follows(text, "1,\n\n", "1,\n</style>\n", "word", colours);
}

/// A value that grows past the limit, or shrinks to it, is painted again in all its lines.
#[test]
fn a_value_that_passes_the_limit_follows() {
    let most = super::expressions::MOST;
    let long = |len: usize| "2,\n".repeat(len / 3);
    let text = |len: usize| {
        let list = long(len);
        format!("<template>\n<p :a=\"[word(),\n{list}3]\"/>\n</template>\n")
    };
    let (under, more) = (text(most - 60), format!("{}3]", long(90)));
    assert_follows(&under, "3]", &more, "word", [Some(Function), Some(String)]);
    // On one long line, which a piece does not hold whole.
    let line = format!(
        "<template>\n<p :a=\"[word(),{}3]\"/>\n</template>\n",
        "2,".repeat(2_000)
    );
    let more_there = format!("{}3]", "2,".repeat(90));
    let colours = [Some(Function), Some(String)];
    assert_follows(&line, "3]", &more_there, "word", colours);
    let over = under.replacen("3]", &more, 1);
    assert_follows(&over, &more, "3]", "word", [Some(String), Some(Function)]);
}

/// Once highlighting took half of its limit, the code is left as HTML has it, and all else has its
/// colours. An edit after that is read as ever.
#[test]
fn many_expressions_leave_the_rest_its_colours() {
    let text = "<template>\n<p :a=\"b(1)\">{{ 2 }}</p>\n<i/>\n</template>\n";
    let mut document = Document::new(Language::Vue, Rope::from(text));
    let watch = super::Stopwatch::start(wall);
    std::thread::sleep(Duration::from_millis(1));
    document.spent.add(&watch);
    let limit = std::mem::replace(&mut document.limits.2, Duration::ZERO);
    let mut queries = Queries::new();
    let done = document.highlight(&mut queries, &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    assert_all(&document, text, "\"b(1)\"", Some(String));
    assert_all(&document, text, "{{ 2 }}", None);
    assert_all(&document, text, "i", Some(Function));
    document.limits.2 = limit;
    let splice = Splice {
        start: text.find("b(1)").unwrap(),
        old_len: 0,
        new_len: 1,
    };
    let now = apply(&Rope::from(text), &[(splice, "c".to_owned())]);
    document.edit(&[splice], &now);
    let done = document.highlight(&mut queries, &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    assert_all(&document, &now.to_string(), "cb", Some(Function));
}

/// The code in a template is in the scripts' language, and follows it when that changes.
#[test]
fn a_templates_code_is_in_the_scripts_language() {
    let text = "<script>\n</script>\n<template>\n<p>\n{{ a as Word }}</p>\n</template>\n";
    assert_follows(
        text,
        "<script",
        "<script lang=\"ts\"",
        "as",
        [None, Some(Keyword)],
    );
}
