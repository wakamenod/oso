//! Tests that each call to a document takes one step at least, however late it starts (ADR 0111): one that gets on with
//! every slice over before it began still gets to the end.
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Splice;

use super::highlight_tests::{highlighted, highlighted_with};
use super::tests::apply;
use super::vue_tests::found;
use super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

/// A text of each way a document is read: by a grammar, by lines, by a table and in parts.
fn texts() -> [(Language, String); 9] {
    let script = "let a = 1;\n".repeat(300);
    let code = "> a = 1 -- b\n".repeat(200);
    [
        (
            Language::Rust,
            "fn a(b: u8) -> u8 { b + 1 } // c\n".repeat(600),
        ),
        (Language::Sql, "CREATE TABLE a (b INT); -- c\n".repeat(600)),
        (
            Language::Org,
            "* a\n#+begin_src rust\nfn a() {}\n#+end_src\nb *c*\n".repeat(100),
        ),
        (
            Language::Diff,
            "--- a\n+++ b\n@@ -1 +1 @@\n-a\n+b\n".repeat(200),
        ),
        (
            Language::Vue,
            format!("<template><p>{{{{ a + 1 }}}}</p></template>\n<script>\n{script}</script>\n"),
        ),
        (
            Language::Blade,
            "<p>{{ $a + 1 }}</p>\n@if ($b) c @endif\n".repeat(50),
        ),
        (
            Language::Php,
            "<p>a</p>\n<?php $a = 1; // b\n?>\n".repeat(50),
        ),
        (Language::Literate, format!("a\n\n{code}\n")),
        (
            Language::Markdown,
            "# a\n\nb *c*\n\n```rust\nfn a() {}\n```\n\n".repeat(50),
        ),
    ]
}

/// Calls `document` with a slice of nothing until it is done, within as many calls as its text has bytes.
fn steps(document: &mut Document, queries: &mut Queries, case: &str) {
    let most = document.text.len();
    for _ in 0..most {
        match document.highlight(queries, &[], Duration::ZERO, wall) {
            Highlighted::Paused => {}
            end => return assert_eq!(end, Highlighted::Done, "{case}"),
        }
    }
    panic!("{case}: not done after {most} calls");
}

/// From nothing, its queries not compiled yet, and after an edit.
#[test]
fn every_reader_gets_on_with_slices_that_are_over_before_they_begin() {
    for (language, text) in texts() {
        let mut queries = Queries::new();
        let mut document = Document::with_long_lines(language, Rope::from(text.as_str()));
        steps(&mut document, &mut queries, &format!("{language:?}"));
        assert_eq!(found(&document), found(&highlighted(language, &text)));
        let splice = Splice {
            start: text.len(),
            old_len: 0,
            new_len: text.len(),
        };
        let after = apply(&Rope::from(text.as_str()), &[(splice, text.clone())]);
        document.edit(&[splice], &after);
        steps(
            &mut document,
            &mut queries,
            &format!("{language:?}, edited"),
        );
        assert_eq!(
            found(&document),
            found(&highlighted_with(
                &mut queries,
                language,
                &after.to_string()
            )),
            "{language:?}"
        );
    }
}

/// A call that compiled a query took its step: the next parses, and the one after that paints.
#[test]
fn a_call_that_only_compiled_a_query_is_followed_by_ones_that_get_on() {
    let text = "a = 1\n";
    let mut document = Document::new(Language::Toml, Rope::from(text));
    let mut queries = Queries::new();
    let mut call = || document.highlight(&mut queries, &[], Duration::ZERO, wall);
    assert_eq!(call(), Highlighted::Paused);
    let calls = (0..10)
        .map(|_| call())
        .position(|end| end == Highlighted::Done);
    assert!(calls.is_some(), "not done after 10 calls");
    assert_eq!(found(&document), found(&highlighted(Language::Toml, text)));
}
