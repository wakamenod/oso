//! Tests of the comment commands in a Blade template (ADR 0372): `{{-- --}}` in its HTML, `//` in its PHP.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use proptest::prelude::*;

use super::super::tests::LIMIT;
use super::CommentAct;
use super::tests::{marked, shown_in, text};
use crate::buffer::Mode;

/// A region is commented to `after`, and comes back by the same key.
#[test]
fn each_line_of_a_region_goes_by_its_part() {
    for (before, after) in [
        (
            "@if ($a)\n  <b>{{ $c }}</b>\n@endif",
            "{{-- @if ($a) --}}\n{{--   <b>{{ $c }}</b> --}}\n{{-- @endif --}}",
        ),
        // The lines a piece starts and ends on stay.
        (
            "<b/>\n@php\n  $a = 1;\n@endphp\n<b/>",
            "{{-- <b/> --}}\n@php\n//   $a = 1;\n@endphp\n{{-- <b/> --}}",
        ),
        (
            "@if (\n  $a &&\n  $b\n)\n",
            "@if (\n  // $a &&\n  // $b\n)\n",
        ),
        ("@php f(); @endphp", "{{-- @php f(); @endphp --}}"),
        // One that ends a piece and starts another.
        (
            "{{ a(\n1) }} {{ b(\n2) }}\n<b/>",
            "{{ a(\n1) }} {{ b(\n2) }}\n{{-- <b/> --}}",
        ),
        // An `@verbatim` holds no comment of Blade's.
        (
            "@verbatim\n<b/>\n@endverbatim",
            "@verbatim\n<!-- <b/> -->\n@endverbatim",
        ),
    ] {
        let all = format!("[{before}|");
        let (mut editor, id) = shown_in(Mode::Blade, &all, true);
        editor.comment_dwim(LIMIT).unwrap();
        assert_eq!(text(&editor, id), after);
        editor.comment_region(CommentAct::Toggle, LIMIT).unwrap();
        assert_eq!(text(&editor, id), before);
    }
}

/// `M-;` on a line adds the comment of the part its end is in, or goes to the one there.
#[test]
fn a_comment_after_the_code_goes_by_the_lines_end() {
    for (before, after) in [
        ("<p>|a</p>", "<p>a</p> {{-- | --}}"),
        ("@php\n$a| = 1;\n@endphp", "@php\n$a = 1; // |\n@endphp"),
        ("|<p>a</p> {{-- b --}}", "<p>a</p> {{-- |b --}}"),
        (
            "@php\n|f('//'); // b\n@endphp",
            "@php\nf('//'); // |b\n@endphp",
        ),
    ] {
        let (mut editor, id) = shown_in(Mode::Blade, before, false);
        editor.comment_dwim(LIMIT).unwrap();
        assert_eq!(marked(&editor, id), after);
    }
    let (mut editor, id) = shown_in(Mode::Blade, "|<p>a</p> {{-- b --}}\n", false);
    editor.comment_kill(1).unwrap();
    assert_eq!(text(&editor, id), "<p>a</p>\n");
}

/// A line with a comment of Blade's is wrapped whole, as HTML's are, and comes back by the same key: the
/// outer comment ends at the inner one's end, for Blade and for a browser alike.
#[test]
fn a_line_that_holds_a_comment_is_wrapped_as_in_html() {
    for (mode, open, close) in [(Mode::Blade, "{{--", "--}}"), (Mode::Html, "<!--", "-->")] {
        for line in [
            format!("<p>a</p> {open} b {close}"),
            format!("{open} a {close} <p>b</p>"),
        ] {
            let (mut editor, id) = shown_in(mode, &format!("[{line}|"), true);
            editor.comment_dwim(LIMIT).unwrap();
            assert_eq!(text(&editor, id), format!("{open} {line} {close}"));
            editor.comment_region(CommentAct::Toggle, LIMIT).unwrap();
            assert_eq!(text(&editor, id), line);
        }
    }
}

proptest! {
    /// Any lines with no comment of their own come back as they were.
    #[test]
    fn a_region_comes_back_as_it_was(lines in proptest::collection::vec(
        proptest::sample::select(vec![
            "<p>a</p>", "\t<b>", "  @if ($a)", "@endif", "@php", "@endphp", "  f();", "{{ $a }}", "{{", "}}",
            "@include('a', f(", "))", "@verbatim", "@endverbatim", "<?php", "?>", "<x-a :b=\"f(", ")\">", "",
        ]), 1..14,
    )) {
        let before = lines.join("\n");
        let (mut editor, id) = shown_in(Mode::Blade, &format!("[{before}|"), true);
        editor.comment_region(CommentAct::Comment, LIMIT).unwrap();
        editor.comment_region(CommentAct::Uncomment, LIMIT).unwrap();
        prop_assert_eq!(text(&editor, id), before);
    }
}
