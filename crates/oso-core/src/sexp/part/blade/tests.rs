//! What places in a Blade template are read as, and moves by expression over its pieces (ADR 0372).
//!
//! Must not depend on: `editor`, `window` or `command`.

use proptest::prelude::*;

use super::*;
use crate::selection::Selection;
use crate::sexp::tests::display;
use crate::sexp::{down_list, sexp_end, up_list};

/// The letter of what each byte of `text` and its end are in: PHP, Blade's HTML, or other text.
fn parts(text: &str) -> String {
    let display = display(text);
    let syntax = Syntax::new(&display, None, Table::Blade);
    let mut kept = Parts::new();
    (0..=text.len())
        .map(|at| {
            let one = syntax.at(at, &mut WalkBudget::new()).unwrap();
            // Read in order, with what was read before kept, it is the same.
            let same = syntax.at_with(at, &mut kept).unwrap();
            assert_eq!(
                (same.table(), same.within),
                (one.table(), one.within),
                "{at}"
            );
            match one.table() {
                Table::Php => 'p',
                Table::BladeHtml => 'h',
                Table::Html => 't',
                other => panic!("{other:?}"),
            }
        })
        .collect()
}

#[test]
fn a_place_is_in_the_piece_around_it() {
    assert_eq!(parts("a{{ b }}c"), "hhhpppphhh");
    assert_eq!(parts("@if(a)@b c"), "hhhhpphhhhh");
    assert_eq!(parts("{{-- a --}}"), "hhhhhhhhhhhh");
    assert_eq!(parts("<x-a :b=\"c\">"), "hhhhhhhhhpphh");
    let text = parts("@verbatim a @endverbatim");
    assert_eq!(text, format!("{}tttt{}", "h".repeat(9), "h".repeat(12)));
}

/// Where the `|` of `marked` goes by `n` expressions, or `None` if it cannot.
fn sexp(marked: &str, n: isize) -> Option<String> {
    walk(marked, |syntax, at, budget| {
        sexp_end(syntax, at, n, budget).ok()
    })
}

fn walk(
    marked: &str,
    to: impl Fn(&Syntax<'_>, usize, &mut WalkBudget) -> Option<usize>,
) -> Option<String> {
    let at = marked.find('|').unwrap();
    let mut text = marked.replace('|', "");
    let display = display(&text);
    let syntax = Syntax::new(&display, None, Table::Blade);
    let to = to(&syntax, at, &mut WalkBudget::new())?;
    text.insert(to, '|');
    Some(text)
}

/// Asserts that an expression goes from the one `|` of `text` to the other, both ways.
fn goes(text: &str) {
    let (a, rest) = text.split_once('|').unwrap();
    let (b, c) = rest.split_once('|').unwrap();
    assert_eq!(
        sexp(&format!("{a}|{b}{c}"), 1).unwrap(),
        format!("{a}{b}|{c}")
    );
    assert_eq!(
        sexp(&format!("{a}{b}|{c}"), -1).unwrap(),
        format!("{a}|{b}{c}")
    );
}

#[test]
fn moves_go_over_a_directive_to_its_end() {
    goes("a |@if ($b > 1) <p> @if (2) @endif @else c @endif| d");
    goes("|@section('a')\n<b>x</b>\n@show| c");
    // One with no end, and each other piece, is one expression.
    goes("a |@csrf| b");
    goes("|@include('a', ['b' => 1])| c");
    goes("a |{{ $b->c(')') }}| d");
    goes("a |@php $b = ')'; @endphp| c");
    goes("a |<x-b :c=\"$d > 1\" e=\"{{ $f }}\">| g");
    goes("a |@verbatim {{ ( }} @endverbatim| c");
    // A comment is none, over lines too.
    assert_eq!(
        sexp("|{{-- @if\n( --}} ab c", 1).unwrap(),
        "{{-- @if\n( --}} ab| c"
    );
    assert_eq!(
        sexp("ab {{-- @if\n( --}} |", -1).unwrap(),
        "|ab {{-- @if\n( --}} "
    );
}

#[test]
fn the_php_of_a_piece_is_read_alone() {
    // The quotes of the attribute around it are none of its.
    goes(
        "<a href=\"{{ |route('a', $b)| }}\">"
            .replace("route", "")
            .as_str(),
    );
    goes("@if (|$a| > ')') b @endif");
    goes("<x-a :b=\"f(|$c|)\">");
    assert_eq!(sexp("{{ $a| }} b", 1), None);
    assert_eq!(sexp("b {{ |$a }}", -1), None);
    assert_eq!(sexp("a {{ $b| ", 1), None);
}

#[test]
fn going_up_leaves_a_piece_and_then_a_directive() {
    let up = |marked: &str, n: isize| {
        walk(marked, |syntax, at, budget| {
            let mut selection = Selection::at(at);
            up_list(syntax, &mut selection, n, budget).ok()?;
            Some(selection.cursor)
        })
    };
    let text = "@if (1) {{ f(a|b) }} c @endif d";
    assert_eq!(up(text, 1).unwrap(), "@if (1) {{ f(ab)| }} c @endif d");
    assert_eq!(up(text, 2).unwrap(), "@if (1) {{ f(ab) }}| c @endif d");
    assert_eq!(up(text, 3).unwrap(), "@if (1) {{ f(ab) }} c @endif| d");
    assert_eq!(up(text, 4), None);
    assert_eq!(up(text, -1).unwrap(), "@if (1) {{ f|(ab) }} c @endif d");
    assert_eq!(up(text, -2).unwrap(), "@if (1) |{{ f(ab) }} c @endif d");
    assert_eq!(up(text, -3).unwrap(), "|@if (1) {{ f(ab) }} c @endif d");
    let down = walk("a| @if (1) b @endif", |syntax, at, budget| {
        let mut selection = Selection::at(at);
        down_list(syntax, &mut selection, 1, budget).ok()?;
        Some(selection.cursor)
    });
    assert_eq!(down.unwrap(), "a @if (1)| b @endif");
}

#[test]
fn a_template_too_long_to_read_is_not_known() {
    let display = display(&"<p>a</p>\n".repeat(300_000));
    let syntax = Syntax::new(&display, None, Table::Blade);
    let at = syntax.at(1, &mut WalkBudget::new()).map(|s| s.table());
    assert_eq!(at, Err(ScanError::TooFar));
}

proptest! {
    /// From any place a move ends, on the side it goes to, and back from an expression's end is no
    /// further than its start.
    #[test]
    fn a_move_goes_its_way(
        parts in proptest::collection::vec(proptest::sample::select(vec![
            "{{ ", " }}", "{{--", "--}}", "@if", "@endif", "@php ", " @endphp", "(", ")", "<p>", "'", "\"",
            "<x-a :b=\"", "\">", "<?php ", "?>", "@verbatim ", "@endverbatim", "é", " ", "\n", "ab", "e\u{301}",
        ]), 0..25),
        place in 0_usize..200,
    ) {
        let text = parts.concat();
        let mut at = place.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        let display = display(&text);
        let at = display.cluster_at(at).0;
        let syntax = Syntax::new(&display, None, Table::Blade);
        if let Ok(to) = sexp_end(&syntax, at, 1, &mut WalkBudget::new()) {
            prop_assert!(at <= to && to <= text.len() && text.is_char_boundary(to));
        }
        if let Ok(to) = sexp_end(&syntax, at, -1, &mut WalkBudget::new()) {
            prop_assert!(to <= at && text.is_char_boundary(to));
        }
    }
}
