//! Tests of Blade templates (ADR 0372): the colours of the HTML, the PHP and Blade's own marks, the
//! outline, edits against reading anew, and what is past the limits.
//!
//! Must not depend on: the worker; these call a document directly.

use std::cell::RefCell;
use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{Comment, Constant, Function, Keyword, Property, String};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::highlight_tests::{assert_runs, highlighted, highlighted_with, runs};
use super::tests::{LONG, apply, cases};
use super::vue_tests::{assert_all, assert_follows_in, found, splices};
use super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

const BLADE: &str = r#"@extends('layout')
{{-- a <b> note --}}
@section('content')
  @foreach ($users as $user)
    <a href="/u/{{ $user->id }}" @class(['on' => true]) @click="go('x')">{!! f($user < 3) !!}</a>
    <x-card :title="g('t')" class="wide" />
  @endforeach
  @php
    if ($n) { echo 'w'; } // done
  @endphp
@endsection
@verbatim <i>{{ raw }}</i> @endverbatim
<?php function h() { return null; } ?> <?= strlen("v") ?>
"#;

#[test]
fn a_template_has_the_colours_of_its_html_its_php_and_its_marks() {
    let document = highlighted(Language::Blade, BLADE);
    assert_runs(
        &runs(&document),
        &[
            ("@extends", Keyword),
            ("'layout'", String),
            ("{{-- a <b> note --}}", Comment),
            ("@section", Keyword),
            ("@foreach", Keyword),
            ("as", Keyword),
            ("a", Function),
            ("href", Property),
            ("\"/u/", String),
            ("@class", Keyword),
            ("'on'", String),
            ("true", Constant),
            ("\"go('x')\"", String),
            ("f", Function),
            ("3", Constant),
            ("x-card", Function),
            (":title", Property),
            ("g", Function),
            ("'t'", String),
            ("\"wide\"", String),
            ("@endforeach", Keyword),
            ("@php", Keyword),
            ("if", Keyword),
            ("echo", Keyword),
            ("'w'", String),
            ("// done", Comment),
            ("@endphp", Keyword),
            ("@endsection", Keyword),
            ("@verbatim", Keyword),
            ("i", Function),
            ("@endverbatim", Keyword),
            ("<?php", Keyword),
            ("function", Keyword),
            ("h", Function),
            ("null", Constant),
            ("?>", Keyword),
            ("<?=", Keyword),
            ("strlen", Function),
            ("\"v\"", String),
        ],
    );
    assert_all(&document, BLADE, "{{ raw }}", None);
    assert_all(&document, BLADE, "{{ $user->", None);
}

/// `</x-slot>` ends an `<x-slot:name>`, and the tags after it are still tags.
#[test]
fn a_named_slot_and_its_end_are_tags() {
    for end in ["x-slot", "x-slot:a"] {
        let text = format!("<x-b>\n<x-slot:a c=\"d\">{{{{ 1 }}}}</{end}>\n</x-b><i>x-slot:e</i>");
        let document = highlighted(Language::Blade, &text);
        let tags = (runs(&document).into_iter())
            .filter(|(_, class)| *class == Function)
            .map(|(tag, _)| tag);
        assert_eq!(
            tags.collect::<Vec<_>>(),
            ["x-b", "x-slot:a", end, "x-b", "i", "i"]
        );
        assert_all(&document, &text, "\"d\"", Some(String));
    }
}

/// A component's value is PHP, so a slot's tag in it is no tag, and what follows keeps its colours.
#[test]
fn a_slot_in_a_value_is_what_the_php_says() {
    for tag in ["<x-slot:a>", "</x-slot:a>"] {
        let text = format!("<x-b :c=\"f('{tag}')\" d=\"e\"/>\n<x-slot:g>\n<i>@if(1)");
        let document = highlighted(Language::Blade, &text);
        assert_all(&document, &text, &format!("'{tag}'"), Some(String));
        assert_all(&document, &text, "\"e\"", Some(String));
        assert_all(&document, &text, "x-slot:g", Some(Function));
        assert_all(&document, &text, "@if", Some(Keyword));
        // With no PHP to read, it is the HTML's string.
        let long = format!("<x-b :c=\"'{tag}{}'\"/>\n<i>", "h".repeat(5 << 10));
        let document = highlighted(Language::Blade, &long);
        assert_all(&document, &long, tag, Some(String));
        assert_all(&document, &long, "i", Some(Function));
    }
}

fn names(document: &Document) -> Vec<std::string::String> {
    let text = document.text.to_string();
    (document.defuns().iter())
        .map(|defun| text[defun.name.clone()].to_owned())
        .collect()
}

#[test]
fn the_outline_has_the_sections_and_slots() {
    let text = "@section('a')\n<x-slot:b>\n</x-slot>\n@endsection\n@push('c')\n@endpush\n";
    let document = highlighted(Language::Blade, text);
    assert_eq!(names(&document), ["a", "b", "c"]);
    assert_eq!(
        document.defuns().around(20).map(|d| d.range.clone()),
        Some(14..34)
    );
}

/// An end far from a section says how far it goes, and the section's own lines are not edited.
#[test]
fn a_section_follows_an_edit_of_its_end() {
    let text = "@section('a')\nb\nc\nd\n@endsection\ne\n@show\n";
    assert_follows_in(Language::Blade, text, "@endsection", "f", "b", [None, None]);
}

/// What closes a comment, a block or an echo changes the lines before it, and no tree says so.
#[test]
fn a_piece_follows_an_edit_some_lines_away() {
    for (text, old, new, word, colours) in [
        ("{{-- a\nb\nc\n", "c", "--}}", "b", [None, Some(Comment)]),
        (
            "{{-- a\nb\nc --}}\n",
            "--}}",
            "d",
            "b",
            [Some(Comment), None],
        ),
        (
            "@php\nif (1) {}\n\nz\n",
            "z",
            "@endphp",
            "if",
            [None, Some(Keyword)],
        ),
        (
            "{{ f('a\nnull') }}\n",
            "')",
            "",
            "null",
            [Some(String), None],
        ),
        (
            "@if(1,\nnull,\n2)\n",
            "2)",
            "'",
            "null",
            [Some(Constant), None],
        ),
    ] {
        assert_follows_in(Language::Blade, text, old, new, word, colours);
    }
}

#[test]
fn what_is_past_a_limit_is_plain() {
    let text = "{{ 1 }}<b>".repeat(1_100) + "\n@if(2) <u>";
    let document = highlighted(Language::Blade, &text);
    assert_all(&document, &text, "b", Some(Function));
    assert_all(&document, &text, "@if", Some(Keyword));
    assert_all(&document, &text, "2", Some(Constant));
    assert_all(&document, &text, "u", None);
    let text = format!("@props([{}3])\n<a>", "'x', ".repeat(1_000));
    let document = highlighted(Language::Blade, &text);
    assert_all(&document, &text, "@props", Some(Keyword));
    assert_all(&document, &text, "'x'", None);
    assert_all(&document, &text, "3", None);
    assert_all(&document, &text, "a", Some(Function));
}

/// The trees of `document`, or none if one holds an error or is not there.
pub(super) fn clean(document: &Document) -> bool {
    (document.parts.as_ref()).is_some_and(|trees| {
        (trees.trees()).all(|(_, tree)| tree.is_some_and(|tree| !tree.root_node().has_error()))
    })
}

/// A comment of HTML's that is not closed takes the rest, also where an edit ends an echo further on.
#[test]
fn an_open_comment_goes_on_into_html_that_an_edit_adds() {
    let text = "<!-- a\n{{ $b\nd\n}}";
    let colours = [None, Some(Comment)];
    assert_follows_in(Language::Blade, text, "$b\n", "$b }}\n", "d", colours);
}

const PIECES: [&str; 34] = [
    "",
    "",
    "\n",
    " a",
    "\"",
    "'",
    "<p>b</p>",
    "{{ $a < 3 }}",
    "{{",
    "}}",
    "{!!",
    "!!}",
    "{{--",
    "--}}",
    "@",
    "(",
    ")",
    "@if($b)\n",
    "\n@endif\n",
    "\n@php\n$c = 1;\n@endphp\n",
    "@php\n",
    "\n@endphp",
    "@verbatim",
    "@endverbatim\n",
    "<?php d();",
    "?>",
    "@section('e')\n",
    "\n@endsection\n",
    "<x-f :g=\"h(1,\n 2)\"/>",
    "<x-slot:i>",
    "</x-slot>",
    "\u{e9}",
    "{{ [1,\n 'j'] }}",
    " :",
];

const EDITED: &str = "@section('a')\n  <p\n    k=\"l {{ $m }}\"\n    @class(['n' => true,\n    ])>\n    o {{ $p\n      ?: 'q' }}\n  \
     </p>\n  {{-- r\n  s --}}\n@endsection\n@php\n  function t() {\n    return 2;\n  }\n  $u = 'v';\n@endphp\n<x-w :x=\"[1,\n  null]\"\n  \
     y=\"z\"/>\n@push('b')\n<i>c</i>\n@endpush\n@verbatim\n<b>{{ d }}</b>\n@endverbatim\n<?php e(); ?>\n<u>f</u>\n";

/// Edited and painted after each batch, or in slices with edits between, a template has the colours
/// and the outline that reading it anew gives, wherever no tree holds an error.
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
        let mut document = highlighted_with(&mut queries, Language::Blade, EDITED);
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
            let fresh = highlighted_with(&mut queries, Language::Blade, &text.to_string());
            // The outline is no tree's.
            prop_assert_eq!(found(&document).1, found(&fresh).1, "{}", text);
            if clean(&document) && clean(&fresh) {
                prop_assert_eq!(found(&document), found(&fresh), "{}", text);
            }
        }
    });
}
