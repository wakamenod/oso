//! What a Blade template's pieces are read as (ADR 0372).
//!
//! Must not depend on: `buffer` or `editor`.

use std::time::Duration;

use proptest::prelude::*;

use super::*;
use crate::test_time::costs_its_length;

/// The pieces of `text`, each as its kind's letter and what it holds.
fn read(text: &str) -> Vec<String> {
    (pieces(text).into_iter())
        .map(|piece| {
            let kind = match piece.kind {
                Kind::Echo => 'e',
                Kind::Directive => 'd',
                Kind::Php => 'p',
                Kind::Value => 'v',
                Kind::Comment => 'c',
                Kind::Text => 't',
            };
            format!("{kind}{}|{}", &text[piece.name], &text[piece.inner])
        })
        .collect()
}

#[test]
fn echoes_and_comments_hold_what_is_between_their_marks() {
    assert_eq!(
        read("a {{ $a }} {!! $b !!} {{{ $c }}} {{-- {{ $d }}\n@if --}} b"),
        ["e| $a ", "e| $b ", "e| $c ", "c| {{ $d }}\n@if "]
    );
    assert_eq!(
        read("@{{ a }} @{!! b !!} @@if {{ $c }}"),
        ["t| a ", "t| b ", "t|if", "e| $c "]
    );
}

#[test]
fn a_directive_is_any_name_with_its_arguments() {
    assert_eq!(
        read("@if ($a[')'] && f(1)) x @endif"),
        ["dif|$a[')'] && f(1)", "dendif|"]
    );
    assert_eq!(read("@mine::it(\n 'a',\n)"), ["dmine::it|\n 'a',\n"]);
    assert_eq!(read("(@csrf) \"@json($a)\""), ["dcsrf|", "djson|$a"]);
    // Neither an address, nor CSS's rules, nor an `@` alone.
    assert_eq!(read("me@example.org x@endif é@a @ b"), Vec::<String>::new());
    assert_eq!(read("@media (width > 1px) {}"), ["dmedia|"]);
}

#[test]
fn php_and_text_have_blocks() {
    assert_eq!(
        read("@php $a = '@if'; @endphp @php($b)"),
        ["p| $a = '@if'; ", "dphp|$b"]
    );
    assert_eq!(
        read("<?php f(); ?> <?= $a ?> <?xml ?><?PHP g()"),
        ["p| f(); ", "p| $a ", "p| g()"]
    );
    assert_eq!(
        read("@verbatim {{ a }} @if @endverbatim"),
        ["t| {{ a }} @if "]
    );
    assert_eq!(read("@verbatim {{ $a }}"), ["dverbatim|", "e| $a "]);
}

#[test]
fn a_components_bound_attributes_hold_php() {
    assert_eq!(
        read("<x-a.b t=\":c='1'\" :d-e=\"$f > 1\" ::g=\"h\" :$i j=\"{{ $k }}\"/> :l=\"m\""),
        ["v|$f > 1", "e| $k "]
    );
    assert_eq!(read("<x-slot:a :b='1'>"), ["v|1"]);
    // The other tags' are a script's.
    assert_eq!(read("<p :a=\"b\">"), Vec::<String>::new());
}

#[test]
fn what_has_no_end_ends_with_its_line() {
    assert_eq!(read("{{ $a\n{{ $b }}"), ["e| $a", "e| $b "]);
    assert_eq!(
        read("{{-- a\n@if (f(\n@endif"),
        ["c| a", "dif|f(", "dendif|"]
    );
    assert_eq!(read("<x-a :b=\"$c\n@csrf"), ["v|$c", "dcsrf|"]);
}

/// The directives of `text` that hold others, as their names.
fn paired(text: &str) -> Vec<(String, String)> {
    let pieces = pieces(text);
    (pairs(text, &pieces).into_iter())
        .map(|(a, b)| {
            (
                text[pieces[a].range.clone()].into(),
                text[pieces[b].range.clone()].into(),
            )
        })
        .collect()
}

#[test]
fn a_directive_goes_with_its_end() {
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(
        paired("@if(1) @csrf @if(2) @else @endif @endif @endif"),
        [pair("@if(1)", "@endif"), pair("@if(2)", "@endif")]
    );
    assert_eq!(
        paired("@section('a', 'b') @section('c') @mine @endmine @show"),
        [pair("@section('c')", "@show"), pair("@mine", "@endmine")]
    );
    assert_eq!(
        paired(
            "@forelse($a as $b) @empty @endforelse @empty($c) @endempty @hasSection('d') @endif"
        ),
        [
            pair("@forelse($a as $b)", "@endforelse"),
            pair("@empty($c)", "@endempty"),
            pair("@hasSection('d')", "@endif")
        ]
    );
}

#[test]
fn an_attribute_of_a_script_is_no_directive() {
    assert_eq!(
        read("<a @click=\"b\" @keydown.window.escape='c' @update:d=e @if($f) @checked($g)>"),
        ["dif|$f", "dchecked|$g"]
    );
}

#[test]
fn sections_and_slots_have_names() {
    let text = "@section('a', 'b') @section(\"c\") <x-slot:d>@push('e')\n@endpush</x-slot> @show @section($f) @endsection \
                <x-slot name=\"g\" class=\"{{ $h }}\"></x-slot:g> @slot('i$') @fragment('j') @if('k') @endif <x-slot></x-slot>";
    let found: Vec<_> = (named(text, &pieces(text)).into_iter())
        .map(|(range, name)| (&text[name], &text[range]))
        .collect();
    assert_eq!(
        found,
        [
            ("a", "@section('a', 'b')"),
            (
                "c",
                "@section(\"c\") <x-slot:d>@push('e')\n@endpush</x-slot> @show"
            ),
            ("d", "<x-slot:d>@push('e')\n@endpush</x-slot>"),
            ("e", "@push('e')\n@endpush"),
            ("g", "<x-slot name=\"g\" class=\"{{ $h }}\"></x-slot:g>"),
            ("j", "@fragment('j')"),
        ]
    );
}

/// A template made to be slow costs what its length does.
#[test]
fn what_never_ends_is_read_once() {
    let quotes = "@a('".to_owned() + &"\\'".repeat(4 << 10) + "\n";
    let parts = [
        "{{",
        "{{ ",
        "{!!",
        "{{{",
        "{{--",
        "{{--\n",
        "@a(",
        "@a('",
        "@php",
        "@verbatim",
        "<?",
        "<x-a :b=\"",
        "<x-a :b=\" ' ",
        "@",
        "@@",
        "@{{",
        "@if ",
        "@endif ",
        "@if(1) ",
        "@section @show ",
        "@section('a') ",
        "<x-slot",
        "<x-slot:a",
        "</x-slot",
        "<x-slot></x-slot ",
        "(",
        "\"",
        "{{\n{!!\n",
        "@a(\n",
        &quotes,
    ];
    for part in parts {
        for end in ["", "@endif", "}}", "\n"] {
            let text = |by: usize| part.repeat((512 << 10) / part.len() / by) + end;
            let case = (&part[..part.len().min(12)], end);
            costs_its_length(Duration::from_millis(500), case, text, |text| {
                named(text, &pieces(text)).len()
            });
        }
    }
}

proptest! {
    /// Any text is read, its pieces in order and apart, each with what it holds inside it.
    #[test]
    fn pieces_are_in_order_and_apart(parts in proptest::collection::vec(
        proptest::sample::select(vec![
            "{{", "}}", "{!!", "!!}", "{{--", "--}}", "{{{", "@", "@if", "@endif", "@php", "@endphp", "(", ")", ",",
            "'", "\"", "\\", "<x-a", " :b=", ">", "<?php", "?>", "@verbatim", "@endverbatim", "é", " ", "\n", "::", "a",
        ]), 0..40,
    )) {
        let text = parts.concat();
        let pieces = pieces(&text);
        let mut last = 0;
        for piece in &pieces {
            prop_assert!(last <= piece.range.start && piece.range.start < piece.range.end);
            prop_assert!(piece.range.start <= piece.inner.start && piece.inner.end <= piece.range.end);
            // Each is a place between characters.
            let _ = (&text[piece.range.clone()], &text[piece.inner.clone()], &text[piece.name.clone()]);
            last = piece.range.end;
        }
        prop_assert!(last <= text.len());
        for (a, b) in pairs(&text, &pieces) {
            prop_assert!(a < b);
        }
    }
}

/// Laravel's own ends differ from their openers in case: `@pushOnce` and `@endPushOnce`.
#[test]
fn an_end_goes_to_its_opener_whatever_the_case() {
    let text = "@pushOnce('a') @If(b) @endif @endPushOnce @pushIf(c, 'd') @endPushIf";
    let pieces = pieces(text);
    assert_eq!(pairs(text, &pieces), [(0, 3), (1, 2), (4, 5)]);
}
