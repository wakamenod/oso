//! Tests of Org markup inside spans of emphasis (ADR 0228, step 13): it keeps its own class
//! and takes the looks of the spans around it, as Emacs adds nested faces; a span's own
//! markers take none of its look.
//!
//! Must not depend on: the worker or the tip crate.

use oso_core::org::{self, Inline};
use oso_core::syntax::Highlight::{self, OrgMeta, OrgNested, Strike, Strong, Underline};
use oso_core::syntax::{OrgClass, OrgLooks};
use proptest::prelude::*;

use super::super::highlight_tests::{assert_runs, highlighted, runs};
use super::super::tests::cases;
use crate::language::Language;

fn org(text: &str) -> Vec<(String, Highlight)> {
    runs(&highlighted(Language::Org, text))
}

/// Looks with those of `marks` on: `*`, `/`, `_` and `+`.
fn looks(marks: &str) -> OrgLooks {
    OrgLooks {
        strong: marks.contains('*'),
        emphasis: marks.contains('/'),
        underline: marks.contains('_'),
        strike: marks.contains('+'),
    }
}

fn nested(class: OrgClass, marks: &str) -> Highlight {
    OrgNested {
        class,
        around: looks(marks),
    }
}

#[test]
fn markup_inside_a_span_takes_its_look_and_the_spans_own_markers_do_not() {
    // As Emacs 32 with Org 9.8 faces each part of the same line, but the own markers.
    let text = "x +a /b/ c+ y *s /i/ t* z _u +k+ v_\n";
    assert_runs(
        &org(text),
        &[
            ("+", OrgMeta),
            ("a ", Strike),
            ("/", nested(OrgClass::Meta, "+")),
            ("b", nested(OrgClass::PlainEmphasis, "+")),
            ("s ", Strong),
            ("i", nested(OrgClass::PlainEmphasis, "*")),
            ("u ", Underline),
            ("k", nested(OrgClass::Strike, "_")),
        ],
    );
}

#[test]
fn links_dates_and_deep_spans_take_every_look_around_them() {
    let text = "x +see [[t][d]] at <2026-12-07 Mon>+ and *a /b _c +d+ c_ b/ a*\n";
    assert_runs(
        &org(text),
        &[
            ("[[t][", nested(OrgClass::Meta, "+")),
            ("d", nested(OrgClass::Link, "+")),
            ("<2026-12-07 Mon>", nested(OrgClass::Date, "+")),
            ("d", nested(OrgClass::Strike, "*/_")),
        ],
    );
}

#[test]
fn spans_nested_deep_in_a_long_line_give_the_innermost_every_look() {
    // 2,000 spans deep, 8 bytes each, past half of a line's 16 KiB: one stack push and pop a
    // span, so the line costs its length.
    let marks = ["*", "/", "_", "+"];
    let depth = 2000;
    let open: String = (0..depth).map(|n| format!("{}w ", marks[n % 4])).collect();
    let close: String = (0..depth)
        .rev()
        .map(|n| format!(" w{}", marks[n % 4]))
        .collect();
    let text = format!("x {open}core{close}\n");
    let document = highlighted(Language::Org, &text);
    let at = text.find("core").unwrap();
    assert_eq!(
        document.highlights().at(at),
        Some(nested(OrgClass::Strike, "*/_"))
    );
}

/// The look of an emphasis span, or none.
fn look(kind: &Inline) -> Option<OrgLooks> {
    Some(match kind {
        Inline::Strong => looks("*"),
        Inline::Emphasis => looks("/"),
        Inline::Underline => looks("_"),
        Inline::Strike => looks("+"),
        _ => return None,
    })
}

proptest! {
    #![proptest_config(cases(64))]

    /// Each byte's looks around it are those of the emphasis spans that hold the innermost span
    /// it is in, from `org::inline`, which also gives where a line's spans are.
    #[test]
    fn the_looks_around_are_the_spans_that_hold_the_innermost(
        body in proptest::collection::vec(
            prop::sample::select(vec!["a", " ", "*", "/", "_", "+", "=", "~"]),
            0..40,
        ),
    ) {
        // A word first, so that the line is a paragraph's, not a heading or an item.
        let line = format!("x {}", body.concat());
        let document = highlighted(Language::Org, &format!("{line}\n"));
        let spans = org::inline(&line);
        for at in 0..line.len() {
            let innermost = spans
                .iter()
                .filter(|(range, _)| range.contains(&at))
                .min_by_key(|(range, _)| range.len());
            let want = innermost.map_or(OrgLooks::default(), |(inner, _)| {
                let mut want = OrgLooks::default();
                for (range, kind) in &spans {
                    let holds = range.start <= inner.start && inner.end <= range.end;
                    if let (true, false, Some(look)) = (holds, range == inner, look(kind)) {
                        want.strong |= look.strong;
                        want.emphasis |= look.emphasis;
                        want.underline |= look.underline;
                        want.strike |= look.strike;
                    }
                }
                want
            });
            let got = match document.highlights().at(at) {
                Some(OrgNested { around, .. }) => around,
                _ => OrgLooks::default(),
            };
            prop_assert_eq!(got, want, "{:?} at {}", line, at);
        }
    }
}
