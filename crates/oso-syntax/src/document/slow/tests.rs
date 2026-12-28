//! Tests of blocks too slow for a slice: the rest of the document keeps its colours, and a listed
//! block is known through edits, tried once more, and forgotten when it goes (ADR 0111).
//!
//! Must not depend on: the worker; these call a document directly.
//!
//! - Most list a block by hand, and run on a clock that stands still, so that no clock decides
//!   them. The crafted text needs two seconds or more on any machine, and time counts only once
//!   nothing else is left to highlight, so that a thread the system holds back fails no other text.

use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::Comment;
use oso_core::syntax::Splice;

use super::Document;
use crate::document::highlight_tests::highlighted;
use crate::document::tests::LONG;
use crate::document::{Failure, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

/// Code in `language`'s blocks: the one before, the listed one, and the one after.
fn text(language: Language) -> String {
    let block = |code: &str| match language {
        Language::Org => format!("#+begin_src rust\n{code}\n#+end_src\n"),
        Language::Html => format!("<script>\n{code}\n</script>\n"),
        _ => format!("```rust\n{code}\n```\n"),
    };
    ["// one", "// two", "// three"].map(block).join("\n")
}

/// A thread that never runs, by its own clock: no text is too slow on it.
fn still() -> Option<Duration> {
    Some(Duration::ZERO)
}

fn finish(document: &mut Document) {
    let mut queries = Queries::new();
    let done = (0..100)
        .map(|_| document.highlight(&mut queries, &[], LONG, still))
        .find(|done| *done != Highlighted::Paused);
    assert_eq!(done, Some(Highlighted::Done));
}

/// Replaces the first `old` of the text with `new`, and highlights it.
fn replace(document: &mut Document, old: &str, new: &str) {
    let before = document.text.to_string();
    let start = before.find(old).unwrap();
    let splice = Splice {
        start,
        old_len: old.len(),
        new_len: new.len(),
    };
    document.edit(
        &[splice],
        &Rope::from(before.replacen(old, new, 1).as_str()),
    );
}

/// Whether each of the three comments is coloured.
fn coloured(document: &Document) -> [bool; 3] {
    let text = document.text.to_string();
    ["one", "two", "three"].map(|word| {
        let at = text.find(word).unwrap();
        document.highlights().at(at) == Some(Comment)
    })
}

/// Lists the block that holds "two" as too slow, as a piece that failed does.
fn list(document: &mut Document) {
    let two = document.text.to_string().find("two").unwrap();
    let blocks = document.code_blocks.ranges().to_vec();
    let block = blocks.into_iter().find(|block| block.contains(&two));
    let block = block.unwrap();
    document.slow.blocks.add([block.clone()]);
    document.pending.add([block]);
}

#[test]
fn a_slow_block_alone_stays_plain() {
    for language in [Language::Markdown, Language::Html, Language::Org] {
        let mut document = highlighted(language, &text(language));
        assert_eq!(coloured(&document), [true; 3], "{language:?}");
        list(&mut document);
        finish(&mut document);
        assert_eq!(coloured(&document), [true, false, true], "{language:?}");
        // Edits elsewhere move it, and do not try it again.
        replace(&mut document, "one", "one, and one");
        finish(&mut document);
        assert_eq!(coloured(&document), [true, false, true], "{language:?}");
        assert_eq!(document.slow.blocks.ranges().len(), 1, "{language:?}");
    }
}

#[test]
fn an_edit_inside_a_slow_block_has_it_tried_once_more() {
    let mut document = highlighted(Language::Markdown, &text(Language::Markdown));
    list(&mut document);
    finish(&mut document);
    // Slow again: later edits inside it leave it plain.
    replace(&mut document, "two", "xtwo");
    assert!(document.slow.blocks.ranges().is_empty(), "to be tried");
    let two = document.slow.retried.ranges().to_vec();
    document.slow.blocks.add(two);
    finish(&mut document);
    replace(&mut document, "xtwo", "two");
    finish(&mut document);
    assert_eq!(coloured(&document), [true, false, true]);

    // In time: coloured, and the next time it is slow it has another try.
    let mut document = highlighted(Language::Markdown, &text(Language::Markdown));
    list(&mut document);
    finish(&mut document);
    replace(&mut document, "two", "xtwo");
    finish(&mut document);
    assert_eq!(coloured(&document), [true; 3]);
    assert!(document.slow.retried.ranges().is_empty());
}

#[test]
fn a_slow_block_that_goes_is_forgotten() {
    // Its opening line goes and comes back, or its language does.
    for (old, new) in [
        ("```rust\n// two", "// two"),
        ("rust\n// two", "text\n// two"),
    ] {
        let mut document = highlighted(Language::Markdown, &text(Language::Markdown));
        list(&mut document);
        finish(&mut document);
        replace(&mut document, old, new);
        finish(&mut document);
        assert!(document.slow.blocks.ranges().is_empty(), "{new:?}");
        assert!(document.slow.retried.ranges().is_empty(), "{new:?}");
        replace(&mut document, new, old);
        finish(&mut document);
        assert_eq!(coloured(&document), [true; 3], "{new:?}");
    }
}

/// The block that ran most of the piece's own time is listed, however long the piece waited; with
/// none, or in a language whose code is not in blocks of its own, the document stops.
#[test]
fn the_block_that_took_most_is_to_blame() {
    let ms = Duration::from_millis;
    let stopped = Some(Highlighted::Failed(Failure::TooSlow));
    for (language, ran, said) in [
        (Language::Markdown, Some(ms(6)), None),
        (Language::Markdown, Some(ms(4)), stopped),
        (Language::Markdown, None, stopped),
        (Language::Make, Some(ms(6)), stopped),
    ] {
        let mut document = Document::new(language, Rope::from("a\n"));
        document.slow.longest = ran.map(|ran| (ran, 0..1));
        assert_eq!(document.too_slow(ms(10)), said, "{language:?} {ran:?}");
        assert_eq!(
            document.slow.holds(0),
            said.is_none(),
            "{language:?} {ran:?}"
        );
    }
}

/// A slice ten times the worker's, so that the thread is seldom held back for one.
const SLICE: Duration = Duration::from_millis(200);

/// Highlights `document`, whose block that holds "two" is crafted. Time counts only while that
/// block is all there is to do and is not listed yet: a wait then makes it no less slow, and at
/// any other time fails nothing.
fn run(document: &mut Document, queries: &mut Queries) -> Option<Highlighted> {
    let text = document.text.to_string();
    let [one, three] = ["// one", "// three"].map(|word| text.find(word).unwrap());
    (0..100)
        .map(|_| {
            let pending = document.pending.ranges();
            let is_left = |at: usize| pending.iter().any(|range| range.contains(&at));
            // Nothing is pending until the text is read.
            let alone = !pending.is_empty() && !is_left(one) && !is_left(three);
            let counts = alone && document.slow.blocks.ranges().is_empty();
            // The last block goes first, as the crafted one would keep it waiting.
            let first = three..three + 1;
            let clock = if counts { wall } else { still };
            document.highlight(queries, &[first], SLICE, clock)
        })
        .find(|done| *done != Highlighted::Paused)
}

/// A text of Kotlin's that takes its parser over ten slices: what stops it is that no piece of it
/// fits one, not the limits on the time in all.
#[test]
fn a_crafted_block_leaves_the_rest_its_colours() {
    let slow = "+;".repeat(4 << 10);
    for language in [Language::Markdown, Language::Org] {
        let code = format!("kotlin\n{slow}\n// two");
        let text = text(language).replacen("rust\n// two", &code, 1);
        let mut document = Document::new(language, Rope::from(text.as_str()));
        document.limits = (LONG, LONG, LONG);
        let mut queries = Queries::new();
        let done = run(&mut document, &mut queries);
        assert_eq!(done, Some(Highlighted::Done), "{language:?}");
        assert_eq!(coloured(&document), [true, false, true], "{language:?}");
        // A key elsewhere does not try it again.
        replace(&mut document, "one", "one one");
        let done = run(&mut document, &mut queries);
        assert_eq!(done, Some(Highlighted::Done), "{language:?}");
        assert_eq!(document.slow.blocks.ranges().len(), 1, "{language:?}");
    }
}
