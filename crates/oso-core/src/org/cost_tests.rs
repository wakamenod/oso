//! Tests that reading Org costs the length of the text, on crafted and random text: the work
//! is counted, not timed, so a loaded machine cannot fail them.
//!
//! Must not depend on: the clock.

use proptest::prelude::*;

use super::markup::spans;
use super::parse::Parse;
use super::{Element, Inline, Outline, inline, lines};
use crate::rope::Rope;

/// The work of reading `text`'s lines, its outline, and each line's markup.
fn work(text: &str) -> (usize, usize) {
    let rope = Rope::from(text);
    let mut parse = Parse::new(&rope, 0, rope.len());
    while parse.next().is_some() {}
    let lines_work = parse.work();
    let (_, outline_work) = Outline::counted(&rope);
    let markup_work: usize = text.split('\n').map(|line| spans(line).1).sum();
    (lines_work.max(outline_work), markup_work)
}

/// Asserts the work stays within a few readings of the text: each line is read by the parser
/// and at most once by the search for ends, and the markup cursors read each byte at most
/// once each.
fn assert_linear(text: &str) {
    let (lines_work, markup_work) = work(text);
    let len = text.len() + 1;
    assert!(lines_work <= 4 * len, "lines: {lines_work} for {len} bytes");
    assert!(
        markup_work <= 12 * len,
        "markup: {markup_work} for {len} bytes"
    );
}

#[test]
fn a_ten_megabyte_line_costs_its_length() {
    let ten = 10 * 1024 * 1024;
    // Its markup, for each marker and bracket that starts a search.
    for unit in ["a", "*a ", "[[", "=x ", "x* ", "[[a][", "https://", "/a_"] {
        let line = unit.repeat(ten / unit.len());
        let (_, work) = spans(&line);
        assert!(work <= 12 * line.len(), "{unit:?}: {work}");
    }
    // Its kind: a heading read for its tags, a block's name and a drawer's.
    let line = "a :b".repeat(ten / 4);
    for text in [
        format!("* {line}:"),
        format!(
            "#+begin_{line}
x
"
        ),
        format!(
            ":{line}:
x
"
        ),
    ] {
        let rope = Rope::from(text.as_str());
        let mut parse = Parse::new(&rope, 0, rope.len());
        while parse.next().is_some() {}
        assert!(parse.work() <= 4 * text.len(), "{}", parse.work());
    }
}

#[test]
fn a_hundred_thousand_stars_cost_their_length() {
    let stars = "*".repeat(100_000);
    assert_linear(&format!("{stars} x :a:\n"));
    assert_linear(&format!("{stars}\n").repeat(10));
    assert_linear(&"* x\n".repeat(100_000));
}

#[test]
fn unclosed_blocks_and_drawers_cost_their_length() {
    let n = 100_000;
    assert_linear(&"#+begin_src\n".repeat(n));
    assert_linear(&":LOGBOOK:\n".repeat(n));
    assert_linear(&":END:\n".repeat(n));
    let names: String = (0..n).map(|i| format!("#+begin_n{i}\n")).collect();
    assert_linear(&names);
    // Ends of other names after every begin.
    let mixed: String = (0..n)
        .map(|i| format!("#+begin_a{i}\n#+end_b{i}\n"))
        .collect();
    assert_linear(&mixed);
    // Nested greater blocks, each closed.
    let depth = 50_000;
    let nested = format!(
        "{}{}",
        "#+begin_quote\n:A:\n".repeat(depth),
        "#+end_quote\n".repeat(depth)
    );
    assert_linear(&nested);
    let quotes = format!("{}{}", "#+begin_q\n".repeat(depth), "#+end_q\n");
    assert_linear(&quotes);
}

#[test]
fn a_million_bullets_cost_their_length() {
    let text = "- a\n".repeat(1_000_000);
    assert_linear(&text);
    let rope = Rope::from(text.as_str());
    assert_eq!(
        lines(&rope, 0..rope.len())
            .filter(|(_, e)| *e == Element::ListItem)
            .count(),
        1_000_000
    );
}

proptest! {
    #[test]
    fn random_text_never_panics_and_costs_its_length(bytes in proptest::collection::vec(any::<u8>(), 0..400)) {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        assert_linear(&text);
        let rope = Rope::from(text.as_str());
        for (range, _) in lines(&rope, 0..rope.len()) {
            prop_assert!(range.start <= range.end && range.end <= rope.len());
            let line = &text[range];
            for (span, _) in inline(line) {
                prop_assert!(span.end <= line.len() && line.is_char_boundary(span.start));
            }
        }
        let _ = Outline::new(&rope);
    }

    /// Org pieces with characters of more than one byte, in names, tags and markup.
    #[test]
    fn every_range_is_on_character_boundaries(
        pieces in proptest::collection::vec(
            prop::sample::select(vec![
                "* é :é:日:\n", "** TODO 日\u{3000}:a:\n", "#+begin_é x\n", "#+end_é\n",
                "#+begin_src 日本\n", "#+end_src\r\n", ":日:\n", ":END:\n", ":PROPERTIES:\n",
                ":é: v\n", "- é\n", "\t| 日\n", "#+é: v\n", "日 *é* /語/\u{200B}=x=\n",
                "[[é][日]] https://é.jp/日.\n", "é", "*", "=", "[[", "\r\n", "\t",
            ]),
            0..40,
        ),
    ) {
        let text: String = pieces.concat();
        let rope = Rope::from(text.as_str());
        let on = |r: &std::ops::Range<usize>, within: &str| {
            r.start <= r.end
                && r.end <= within.len()
                && within.is_char_boundary(r.start)
                && within.is_char_boundary(r.end)
        };
        for (range, element) in lines(&rope, 0..rope.len()) {
            prop_assert!(on(&range, &text));
            if let Element::Heading { todo, tags, .. } = &element {
                for part in todo.iter().chain(tags) {
                    prop_assert!(on(part, &text));
                }
            }
            let line = &text[range];
            for (span, kind) in inline(line) {
                prop_assert!(on(&span, line));
                if let Inline::Link { target, description } = &kind {
                    prop_assert!(on(target, line));
                    if let Some(part) = description {
                        prop_assert!(on(part, line));
                    }
                }
            }
        }
        let outline = Outline::new(&rope);
        for block in &outline.src_blocks {
            prop_assert!(on(&block.range, &text) && on(&block.body, &text));
            if let Some(language) = &block.language {
                prop_assert!(on(language, &text));
            }
        }
        for heading in &outline.headings {
            prop_assert!(on(&heading.line, &text));
        }
        for container in outline.drawers.iter().chain(&outline.blocks) {
            prop_assert!(on(&container.range, &text) && on(&container.fold(), &text));
        }
    }

    /// Org-like text, from pieces that make every kind of line.
    #[test]
    fn a_lines_kind_does_not_depend_on_the_range_from_a_heading(
        pieces in proptest::collection::vec(
            prop::sample::select(vec![
                "* h\n", "** h :t:\n", "#+begin_src x\n", "#+end_src\n", "#+begin_quote\n",
                "#+end_quote\n", ":PROPERTIES:\n", ":A:\n", ":END:\n", ":K: v\n", "- i\n",
                "| t\n", "# c\n", "#+k: v\n", "text *b*\n", "\n",
            ]),
            0..60,
        ),
        cut in 0usize..60,
    ) {
        let text: String = pieces.concat();
        let rope = Rope::from(text.as_str());
        let all: Vec<_> = lines(&rope, 0..rope.len()).collect();
        // From each heading, the kinds are the same as from the start.
        let headings: Vec<usize> = all
            .iter()
            .filter(|(_, e)| matches!(e, Element::Heading { .. }))
            .map(|(r, _)| r.start)
            .collect();
        if let Some(&from) = headings.get(cut % headings.len().max(1)) {
            let tail: Vec<_> = lines(&rope, from..rope.len()).collect();
            let expected: Vec<_> = all.iter().filter(|(r, _)| r.start >= from).cloned().collect();
            prop_assert_eq!(tail, expected);
        }
        // A range that stops early gives the same kinds as far as it goes.
        let end = (cut * 7).min(rope.len());
        let short: Vec<_> = lines(&rope, 0..end).collect();
        prop_assert_eq!(&short[..], &all[..short.len()]);
        // Every block and drawer that opens closes, and they nest.
        let mut depth = 0i64;
        for (_, element) in &all {
            match element {
                Element::BlockBegin | Element::DrawerBegin => depth += 1,
                Element::BlockEnd | Element::DrawerEnd => depth -= 1,
                Element::Heading { .. } => prop_assert_eq!(depth, 0),
                _ => {}
            }
            prop_assert!(depth >= 0);
        }
        prop_assert_eq!(depth, 0);
    }
}

#[test]
fn a_range_does_not_read_the_long_line_after_it() {
    let text = format!("a\n{}", "b".repeat(1_000_000));
    let rope = Rope::from(text.as_str());
    let mut parse = Parse::new(&rope, 0, 1);
    assert_eq!(parse.next().map(|(range, _)| range), Some(0..1));
    assert_eq!(parse.next(), None);
    assert_eq!(parse.next(), None);
    assert!(parse.work() < 100, "{}", parse.work());
}
