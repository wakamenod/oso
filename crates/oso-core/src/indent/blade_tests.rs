//! Tests of a Blade template's rules (ADR 0372, step 3): what a directive holds, elements that a branch
//! opens or closes alone, the PHP that goes over lines, a project's own directives, and what is being typed.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use proptest::prelude::*;

use super::nesting_tests::{fixed, new_line, row};
use super::{Answer, Budget, Line, Settings, blade, html};
use crate::rope::Rope;
use crate::test_time::costs_its_length;

fn four() -> Settings {
    Settings::default()
}

#[test]
fn a_page_as_it_is_written() {
    fixed(
        blade,
        four(),
        r#"@extends('layouts.app')

@section('title', 'Orders, all of them')

@section('content')
    <div class="page">
        @if (count($orders) === 1)
            <p>One</p>
        @elseif (count($orders) > 1)
            <p>{{ count($orders) }} orders</p>
            <br>
        @else
            <p>None</p>
        @endif

        @forelse ($orders as $order)
            <x-order :order="$order" @class(['on' => $order->paid]) />
            @continue($order->hidden)
        @empty
            <p>Nothing</p>
        @endforelse

        @switch($kind)
            @case(1)
                <b>1</b>
                @break

            @case(2)
            @default
                <b>2</b>
        @endswitch

        @empty($orders)
            <p>Empty</p>
        @endempty
        @include('footer', ['a' => 1])
        {{-- @if ($never) --}}
        @lang('a.b')
        me@if.example @@if (a) @{{ b }}
    </div>
@endsection

@pushOnce('scripts')
    <script>
        const a = {{ $b }}
        const c = @json($d)
        if (a) {
            @if ($e)
                go('{{ route('f') }}');
            @endif
            stop();
        }
    </script>
@endPushOnce

@hasSection('side')
    @yield('side')
@endif
"#,
    );
}

/// A start tag's attributes, and a line that opens and closes.
#[test]
fn directives_in_a_start_tag() {
    fixed(
        blade,
        four(),
        r#"<form>
    <input
        type="checkbox"
        @if ($on)
            checked
        @endif
        @class([
            'a' => $b,
        ])
    >
    <p @if ($on) class="on" @endif>
        @if ($on) on @else off @endif
        after
    </p>
    <{{ $tag }}>
        x
    </{{ $tag }}>
</form>
"#,
    );
}

/// What one branch opens and another place closes moves nothing: not after it, and not to the end.
#[test]
fn an_element_opened_or_closed_in_a_branch_alone() {
    fixed(
        blade,
        four(),
        r#"<div>
    @if ($link)
        <a href="{{ $link }}">
    @endif
    <span>text</span>
    @if ($link)
        </a>
    @endif
    @if ($wide)
        <div class="wide">
    @else
        <div class="narrow">
    @endif
    <p>in it</p>
    </div>
    @foreach ($rows as $row)
        <i>{{ $row }}</i>
        @if ($loop->iteration % 3 === 0)
            </div>
            <div class="row">
        @endif
    @endforeach
    <p>last</p>
</div>
"#,
    );
}

#[test]
fn php_over_several_lines() {
    fixed(
        blade,
        four(),
        r#"<div>
    @php
        $a = [
            'b' => 1,
        ];
        if ($a) {
            $c = "@endif </div>";
        }
    @endphp
    @include('a.b', [
        'c' => $d,
        'e' => [
            1,
        ],
    ])
    @if (
        $a
        && $b
    )
        <p>c</p>
    @endif
    {{
        $a
    }}
    {{ $order
        ->name }}
    {!! f([
        'a',
    ]) !!}
    <x-table
        :rows="[
            ['a' => 1],
        ]"
        name="b"
    />
    <?php
    if ($a) {
        b();
    }
    ?>
    <p>d</p>
</div>
"#,
    );
}

/// A project's own directive holds lines if its end is in the text.
#[test]
fn a_directive_of_the_project() {
    fixed(
        blade,
        four(),
        "@admin\n    <p>a</p>\n@elseadmin('b')\n    c\n@endadmin\n@unlessadmin\n    d\n@endadmin\n\
         @money($a)\n<p>e</p>\n@feature('f')\n    g\n@endfeature\n",
    );
    // Far from where the pass starts, over the ends of a rope's chunks.
    let lines = "<p>a</p>\n".repeat(3_000);
    let far = format!("@far\n    a\n{lines}@endfar\n");
    assert_eq!(row(blade, four(), &far, 1), Answer::Column(4));
}

#[test]
fn a_verbatim_holds_text_and_a_comment_keeps_its_lines() {
    fixed(
        blade,
        four(),
        "@verbatim\n    <div>\n        {{ a }} @if (b)\n        <p>c</p>\n    </div>\n@endverbatim\n<p>d</p>\n",
    );
    let text = "<div>\n    {{-- a\n  @if (b)\n       <p> --}}\n    <pre>\n @if (c)\nd\n @endif\n</pre>\n    e\n</div>\n";
    for kept in [2, 3, 5, 6, 7] {
        assert_eq!(row(blade, four(), text, kept), Answer::Keep, "{kept}");
    }
    fixed(blade, four(), text);
}

/// A directive in a `<pre>` holds nothing past it, wherever its line's end tag is.
#[test]
fn a_directive_in_a_pre_holds_nothing() {
    for text in ["<pre>@if ($a)</pre>\nb", "<pre>\n    @if ($a)</pre>\nb"] {
        let last = text.matches('\n').count();
        assert_eq!(row(blade, four(), text, last), Answer::Column(0), "{text}");
    }
}

/// What has no end yet ends before the next tag, echo or directive.
#[test]
fn what_is_being_typed_moves_nothing_after_it() {
    for open in [
        "{{ $a",
        "{{",
        "{!! f(",
        "@include('a'",
        "@json([",
        "{{ 'a' }",
    ] {
        for next in ["<p>b</p>", "{{ $c }}", "@if ($d) e @endif", "</p><p>"] {
            let text = format!(
                "<div>\n    <p>\n        {open}\n        {next}\n        f\n    </p>\n</div>\n"
            );
            if next != "</p><p>" {
                fixed(blade, four(), &text);
            }
        }
    }
    fixed(
        blade,
        four(),
        "<div>\n    @if ($a\n        <p>b</p>\n    @endif\n</div>\n",
    );
    fixed(
        blade,
        four(),
        "<div>\n    @if ($a\n    @endif\n    <p>\n    </p>\n</div>\n",
    );
}

#[test]
fn a_new_line_after_each_piece() {
    for (text, column) in [
        ("@if ($a)", 4),
        ("@if ($a) b @endif", 0),
        ("@if ($a)\n    b\n@else", 4),
        ("@section('a')", 4),
        ("@section('a', 'b')", 0),
        ("@section('a', [\n    1])", 0),
        ("@section(\n    'a')", 4),
        ("@include('a')", 0),
        ("@include('a', [", 4),
        ("@foreach ($a as $b) <li>", 4),
        ("@switch($a)", 4),
        ("@switch($a)\n    @case(1)", 8),
        ("@php", 4),
        ("@php($a = 1)", 0),
        ("@php\n    if ($a) {", 8),
        ("{{", 4),
        ("{{ $a }}", 0),
        ("<div>\n    @auth", 8),
        ("<div>\n    <a @click.prevent=\"b\">", 8),
        ("<x-a :b=\"[", 4),
        ("<x-a ::b=\"c\">", 4),
        ("@endif", 0),
        ("@else", 0),
        ("@own", 0),
    ] {
        assert_eq!(
            new_line(blade, four(), text, text.len()),
            Answer::Column(column),
            "{text}"
        );
    }
}

/// Past the budget the line before tells what it holds, and the line itself what it closes.
#[test]
fn past_the_budget_a_line_goes_by_the_one_before() {
    for (text, column) in [
        ("    @if ($a)|b", 8),
        ("    @if ($a) c @endif|b", 4),
        ("    @else|b", 8),
        ("    <p>|b", 8),
        ("    b|@endif", 0),
        ("    @if ($a)|@endif", 4),
        ("    @include('a')|b", 4),
    ] {
        let at = text.find('|').unwrap();
        let rope = Rope::from(text.replace('|', "").as_str());
        let mut budget = Budget::with_limit(0);
        let answer = blade(&rope, four(), &[Line::New(at)], &mut budget);
        assert_eq!(answer, [Answer::Column(column)], "{text}");
    }
}

/// A line costs its length, whatever is open in it.
#[test]
fn crafted_lines_cost_their_length() {
    let deep = "<a>@if(a)".repeat(120);
    for piece in [
        "{{",
        "{{ a }}",
        "@a(",
        "@a(\"",
        "@if(a)",
        "@endif",
        "@if",
        "@else",
        "@b",
        "@",
        "{{--",
        "@if(a)<b>@endif",
        "</b>",
        "@verbatim",
        "@php ",
        "<x-a :b=\"",
        ":b='",
        "{!!",
        "@endb ",
        "<?",
        "@if\n",
        "<b>@endif\n",
        "@if(\n",
        // As the three before, which each start a pass anew: these are read whole.
        " @if\n",
        " <b>@endif\n",
        " @if(\n",
    ] {
        let text = |part| {
            let line = piece.repeat(40_000 / piece.len() / part);
            Rope::from(format!("<div>{deep}{line}\n").as_str())
        };
        let answers = costs_its_length(Duration::from_millis(250), piece, text, |rope| {
            blade(rope, four(), &[Line::New(rope.len())], &mut Budget::new())
        });
        assert_eq!(answers.len(), 1);
    }
}

/// `text` with every line where the rules put it.
fn reindented(text: &str) -> String {
    let rope = Rope::from(text);
    let rows: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let answers = blade(&rope, four(), &rows, &mut Budget::new());
    let lines = text
        .split('\n')
        .zip(answers)
        .map(|(line, answer)| match answer {
            Answer::Column(_) if line.trim().is_empty() => String::new(),
            Answer::Column(column) => " ".repeat(column) + line.trim_start_matches([' ', '\t']),
            Answer::Keep => line.to_owned(),
        });
    lines.collect::<Vec<_>>().join("\n")
}

const PIECES: [&str; 40] = [
    "\n",
    "\n",
    "\n",
    "    ",
    "@if ($a)",
    "@if (",
    "@else",
    "@endif",
    "@foreach ($a as $b)",
    "@endforeach",
    "@switch(1)",
    "@case(1)",
    "@endswitch",
    "@section('a')",
    "@show",
    "@php\n",
    "@endphp",
    "@verbatim",
    "@endverbatim",
    "{{",
    "}}",
    "{!!",
    "!!}",
    "{{--",
    "--}}",
    "<?php ",
    "?>",
    "<div>",
    "</div>",
    "<x-a :b=\"",
    "\"",
    "'",
    "<script>",
    "</script>",
    "<pre>",
    "</pre>",
    "(",
    ")",
    "@own",
    "@endown",
];

proptest! {
    /// Every line gets an answer, whatever is cut short, and reindenting what was reindented changes nothing.
    #[test]
    fn cut_templates_never_panic(pieces in prop::collection::vec(prop::sample::select(&PIECES[..]), 0..60)) {
        let text = pieces.concat();
        let rope = Rope::from(text.as_str());
        let rows: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
        prop_assert_eq!(blade(&rope, four(), &rows, &mut Budget::new()).len(), rows.len());
        let ends: Vec<_> = (0..rope.line_count()).map(|row| Line::New(rope.line_end(row))).collect();
        prop_assert_eq!(blade(&rope, four(), &ends, &mut Budget::new()).len(), ends.len());
    }

    /// Reindenting a template twice is reindenting it once.
    #[test]
    fn a_second_run_changes_nothing(pieces in prop::collection::vec(prop::sample::select(&PIECES[..]), 0..60)) {
        let once = reindented(&pieces.concat());
        prop_assert_eq!(reindented(&once), once);
    }

    /// HTML with no Blade in it goes as in an HTML file.
    #[test]
    fn html_goes_as_in_html(pieces in prop::collection::vec(prop::sample::select(&HTML[..]), 0..40)) {
        let text = pieces.concat();
        let rope = Rope::from(text.as_str());
        let rows: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
        prop_assert_eq!(
            blade(&rope, four(), &rows, &mut Budget::new()),
            html(&rope, four(), &rows, &mut Budget::new())
        );
    }
}

const HTML: [&str; 18] = [
    "\n",
    "\n",
    "\n",
    "  ",
    "<div>",
    "</div>",
    "<p",
    ">",
    "a=\"b\"",
    "<br>",
    "<script>",
    "</script>",
    "if (a) {",
    "}",
    "<!-- ",
    "-->",
    "<pre>",
    "</pre>",
];
