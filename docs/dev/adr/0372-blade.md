# 0372. Blade

- Status: Accepted (the author, 2026-12-28), with the answers below. Being built, step by step.
- Date: 2026-12-28

## Context

A Blade template, `.blade.php`, is HTML with Laravel's directives (`@if`), echoes (`{{ $x }}`) and PHP in it. [ADR 0366](0366-php.md) opened it in PHP mode and
promised it a mode of its own once PHP was done (its Q6). In PHP mode an `@if` is text, `M-;` writes a `<!-- -->` that the page's visitors can read, and nothing is indented.

What is said below was read in Laravel 13's public guide and compiler, and in the documents of the servers and grammars, on 2026-12-28.

- A `{{-- --}}` may go over lines, ends at the first `--}}`, and never reaches the page. The PHP in it does not run; in a `<!-- -->` it does.
- A directive is an `@` with no word character before it, a name, which may hold one `::`, then blanks and an optional `( … )`, which may go over lines. A project can add its own.
- Laravel sets `@verbatim` and `@php` blocks aside before it takes the comments out.

## Decision

- **`Mode::Blade`** for `.blade.php`, `Blade` in the modeline, `[modes.blade]`, and `blade-mode` by hand.
- **A reader of oso's own,** `oso_core::blade`, says what the pieces of a template are. No grammar for Blade is taken in.

| Text | Read as |
|---|---|
| `{{ … }}`, `{!! … !!}`, `{{{ … }}}` | PHP |
| `@name`, `@name( … )` | a directive, with PHP in its brackets |
| `@php … @endphp`, `<?php … ?>` | PHP |
| the value of a `:name` in an `<x-…>`'s start tag | PHP |
| `{{-- … --}}` | a comment |
| `@{{ … }}`, `@@name`, `@verbatim … @endverbatim` | text |
| all else | HTML |

- **Any `@name` is a directive,** but for one before an `=`, as `@click="…"`: an attribute that a script reads. One holds what is up to its end only if the end is there: `@endname`, or for `@section` also `@show`, `@stop`, `@append` and `@overwrite`.
  A `@section` with two arguments has no end.
- **What has no end yet ends with its line,** so that what is being typed changes nothing after it. A `<?php` goes on to the file's end, as in PHP.
- **Comments** are `{{-- --}}` in the HTML and `//` in the PHP.
- **An `@verbatim`** takes HTML's comments, as Blade reads none in it.
- **Commenting a region** goes by each line, as in PHP (ADR 0366). A line that a piece of PHP starts or ends on, as `@php` alone, stays as it is.
- **Moves by expression** go over a directive to its end, and over any other piece whole. Inside one, they stay in its PHP.
- **Colours:** those of HTML and PHP, each in its own place. A directive's name, `@php`, `@verbatim` and `<?php` are keywords, and a `{{-- --}}` is a comment.
  The braces of an echo and an `@{{ … }}` are plain.
  - The HTML is one text around the pieces, so `<a href="{{ $url }}">` is one tag. The blocks of PHP are another. The PHP of an echo, a directive or a component's
    `:name` is read alone, and one longer than 4 KiB stays plain.
- **The outline** has what gives a name in quotes to what it holds: `@section`, `@push`, `@pushOnce`, `@prepend`, `@prependOnce`, `@fragment`, `@slot`, and `<x-slot>`.
- **Indentation:** HTML's rules, and one level of four columns for what a directive holds.
  - An `@else` and its kin, a `@forelse`'s `@empty` and the end go to the directive's column. A `@case` goes one level in from its `@switch`, and its lines one more.
  - An `@section`, `@push`, `@prepend` or `@slot` with a second argument holds nothing. A project's own directive holds lines if an `@end` of its name is in the 256 KiB
    after where the reading starts.
  - The PHP that goes on past its line, in an echo, a `( … )`, a component's `:name` or an `@php`, goes by PHP's rules (ADR 0366), from the line it starts on.
  - An element that a branch opens and does not close, as in `@if ($link) <a> @endif`, moves nothing after the branch, and an end tag in a branch closes nothing from before it.
  - `RET` after an end, an `@else` or a `@case` puts that line in its place first, as in Ruby (ADR 0215).
- **`phpantom_lsp` serves it,** as it does PHP, after a try. Only in a trusted project, as every server.
- **The icon is PHP's** for now.

### Steps

1. The mode, the reader, comments, pairs and moves.
2. Colours and the outline.
3. Indentation.
4. The server, after a try with a project written for it.

## Answers

All by the author, 2026-12-28.

- **The grammar:** oso's own reader, not a third-party grammar in `patches/`.
- **Comments in the HTML:** `{{-- --}}`, not `<!-- -->`.
- **What a directive holds:** one level in, of four columns.
- **The server:** `phpantom_lsp`, after a try.
- **The icon:** PHP's for now.
- **The braces of an echo:** plain, as in a Vue template (step 2).
- **An element that one branch opens and does not close:** the lines after the `@endif` do not move (step 3).

## Consequences

- A comment that starts before an `@verbatim` or an `@php` and ends in it is read as one comment, where Laravel sets the block aside first.
- `@media`, `@supports` and `@container` take no PHP, as they are CSS's in a `<style>`. Another at-rule with a `( … )` right after its name is read as a directive.
- A `( … )` of more than 8 KiB is read as one with no end.
- Until step 4 a template has no language server. In PHP mode it had PHP's.
- A line in an `@verbatim` goes by HTML's rules. The lines of a `{{-- --}}` keep their indentation, and so do those of a `<pre>`, directives among them.
- A directive with no end yet holds what follows it, so an `indent-region` over a template that is half written moves the lines after it.
- The first 1,000 pieces of HTML and the first 1,000 blocks of PHP are read, as in PHP files. Those after them are plain; Blade's marks and the short PHP keep their colours.
- Once highlighting has taken half of its time limit, the short PHP that is left stays plain, as in a Vue component (ADR 0367), and the rest keeps its colours. That takes
  some 2 MiB of nothing but short directives.
- A `<script>` or a `<style>` in a template is plain, as in PHP files, and so is a fence tagged `blade` in Markdown.
- A line that holds a `{{-- --}}` is commented out whole all the same, and comes back by the same key. As for Blade the outer comment ends at the inner one's end,
  what follows that shows on the page. It is the same with `<!-- -->` in HTML.
- A template is read from its start for each key that asks what a place is in: a typed bracket or quote, a comment and a move. It took 0.5 ms at the end of one of 256 KiB, and 4 ms at 2 MiB; a move over the HTML reads it twice.
- A template of more than 2 MiB has no comments or moves: the command says it is too much.
- `Mode::Blade`, `sexp::Table::Blade`, `sexp::Table::BladeHtml`, `indent::blade` and the module `oso_core::blade` join the public API.

## Alternatives considered

- **A third-party Blade grammar:** more C code to read, repair and keep, with its own copy of HTML's rules.
- **Laravel's own language server:** it knows views, routes and components, but runs the project's PHP to index it.
- **`<!-- -->`:** the page's visitors can read it, and the PHP in it runs.
