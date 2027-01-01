# 0218. Brackets and quotes typed in pairs

- Status: Accepted, amended by 0379 and 0384 (`"` in CSV mode); "Backticks in messages, as amended" (2026-12-03). A Blade template adds `SPC` in an empty echo
  ([ADR 0372](0372-blade.md)), and OCaml `*` in an empty `()` ([ADR 0378](0378-ocaml.md))
- Date: 2026-12-03

## Context

Typing `(` in oso inserts `(` alone. The author uses smartparens in Emacs, in programming and
text modes, and asked, through the coordinator, for brackets and quotes typed in pairs, as
Emacs's `electric-pair-mode` and smartparens do, and as VS Code, Zed and Helix do by default.

[ADR 0115](0115-indentation.md) already opens a line between brackets on `RET` (its Q4, "as
`electric-pair-mode` does") and reindents a typed closer first on its line (Q5). Strings and
comments are read for expressions by `sexp` ([ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)):
from the buffer's highlights, or with none, its mode's lexer over one line.

## Decision

The coordinator approved the rules and the setting on 2026-12-03.

### The setting

```toml
[editing]
auto-pair = true   # the default; false types brackets and quotes alone
```

`M-x electric-pair-mode` turns it off and on for the session, as `electric-indent-mode` does: no
argument toggles, a positive one turns it on, zero or a negative one off, and a menu's `[x]` reads
it. The restart handoff carries it, as it carries `electric-indent-mode`; a changed `auto-pair`
applies at once, unless a handoff's value came in at start. It is global, not per buffer.

### Where it applies

- **Modes:** the languages (Rust, TOML, CSS, JSON, HTML, JavaScript, TypeScript, TSX, Go, C, C++,
  Ruby, Bash, YAML, Swift) and the text the person writes (Fundamental, Markdown and a plan,
  LaTeX, a brief, a native session's composer and its answer, a commit message, a pull request's
  message and a review's message).
- **Never** in a terminal, in a buffer oso writes (the lists, a review, a transcript, a page's
  text and the like), in a read-only buffer, or in a prompt's answer, where a pair would get in
  the way of a file name, a regexp or a command's name.
- **One typed character, once.** A count (`C-u 3 (`), a key or a paste that types several
  characters, and an input method's commit of anything but one of these ASCII characters type as
  ever. An input method's marked text is never in the buffer, so it is not touched; a commit of
  `（` or `「` is no pair.

### What pairs

`(`, `[` and `{` in every mode above. Quotes by mode:

| Quote | Modes |
| --- | --- |
| `"` | all the modes above but LaTeX, whose quotes are ``` `` ``` and `''` |
| `'` | TOML, CSS, HTML, YAML, C, C++, Go, JavaScript, TypeScript, TSX, Ruby, Bash; never Rust or Swift (lifetimes, characters), JSON, or the text modes, where it is an apostrophe |
| `` ` `` | Markdown, Go, JavaScript, TypeScript, TSX, Ruby, Bash |

At each cursor, an opener brings its closer, the cursor between, unless:

- the next character is a word's (a letter or digit of any script, or `_`), as
  `electric-pair-mode`'s default: `(` before `foo` is the start of a call wrapped by hand;
- the character before is `\`, which escapes it.

A quote also does not pair:

- after or before the same quote: the third quote of `"""` or of a Markdown fence, and the end
  of a string whose closer the person typed;
- inside a string, where it is the string's end or one of its characters;
- for `'` and `` ` ``, after a word's character, where `'` is an apostrophe (`don't`) and `` ` ``
  ends inline code;
- for `'`, inside a comment, which is prose. `"` still pairs there.

Brackets pair inside strings and comments, as `electric-pair-mode` and smartparens do.

"Inside a string or a comment" is read as `sexp` reads it: the buffer's highlights, or with none,
the mode's lexer over the cursor's line. A comment, or a highlighted string with no closing quote,
that ends at the cursor holds it, as what is typed there goes on in it. The lexer reads a quote
with no closer on its line as no string's, so in an unparsed buffer, or before the highlights
catch up, a quote typed in such a string may pair. This is kept simple on purpose: the rules read
one line a cursor, within the key's share of a command's budget at several cursors (ADR 0101),
and past it the cursor counts as in code. A line longer than the lexer reads is charged for what
was read before it gave up, so that a thousand cursors on a minified file's line stop at the
budget too; this also bounds the motions by expressions on such lines.

### Stepping over a closer

A closer (`)`, `]`, `}`, or a quote the mode pairs) typed right before the same closer **that an
opener brought** steps over it instead of inserting, as VS Code's `autoClosingOvertype: auto`.
A closer the person typed, or one that came from a yank or a file, is not stepped over.
As amended by [ADR 0379](0379-snippets-in-completion.md) (2026-12-30): the one after the last argument that a
completion put in is, also with `electric-pair-mode` off.

The editor keeps where the closers it brought are, in one buffer at a time, at most 4,096; they
follow the buffer's edits as marks do. One goes when an edit takes it or a closer steps over it;
all go when the buffer is undone or redone, read again or recovered from an emergency copy, or
another buffer brings one. Adding, taking and following them are each one pass over the list.

### `DEL`

`DEL` (`delete-backward-char`, not `C-d` with a negative count) with no count, or a count of 1,
and no region, between an opener and its closer (`()`,
`[]`, `{}`, and the quotes the mode pairs) deletes both, as `electric-pair-delete-adjacent-pairs`,
whether typing brought the closer or not. In Rust, `''` is not a pair, so `DEL` deletes one.

### A region

With the region shown, an opener (a quote the mode pairs included) wraps each cursor's region in
the opener and its closer, as `electric-pair-mode` and smartparens do. The cursor stays at its end
of the region: after the closer if it was at the region's end, after the opener if at its start.
The region is no longer shown, as after any edit, and as after a closer stepped over while an
empty region showed. As amended by [ADR 0379](0379-snippets-in-completion.md) (2026-12-30): an
argument's name that a completion put in and selected is replaced, not wrapped.

- **Several cursors** (`C->`, `C-c C-<`): each wraps its own region.
- **`C-x SPC`** (`edit-lines`) puts a cursor on each line with no region, so each cursor pairs
  as without one. oso has no rectangle mark; a rectangle would wrap each row's piece, as each is
  a cursor's region.
- A cursor whose region is empty, while others' show, pairs as without one.
- A closer, or a quote the mode does not pair, replaces the region, as typing does.

### Several cursors and undo

Each cursor decides for itself: one may pair, one step over a closer and one type plainly, in the
same key. Every cursor ends where a cursor can be: one whose closer, or a wrapped region's, a
combining mark joined goes past the mark, as after typing. All of it is one edit, and one key is
one undo step, joined with the typing before and
after it as a typed character is (up to 20 in a row, ADR 0030). A closer stepped over changes no
text; the typing before it still joins what comes after, so `f("a");` typed in a row undoes as
one step.

### `RET` and typed closers

Unchanged. `RET` between `{` and the `}` it brought opens a line (ADR 0115, Q4). A `}` typed first
on a line still reindents it (Q5); one stepped over is already in place.

## Consequences

- The typing command asks `Editor::type_paired` first and types as before where it says
  nothing changes; `DEL` asks `Editor::empty_pair_at` per cursor. Both, and
  `electric_pair`/`set_electric_pair`, are new public functions of `oso-core`'s `Editor`. The
  rules live in `oso-core/src/editor/auto_pair.rs`; `sexp` gains a crate-private `literal_at`.
- The undo group gains a way for a command that only moved the cursors over a closer to keep the
  typing joinable.
- No new dependency, crate or layer edge.
- Typing in a buffer oso writes, a terminal or a prompt does not change.
- A person who does not want it sets `[editing] auto-pair = false` or runs
  `M-x electric-pair-mode`.

## Alternatives considered

- **Off by default, as Emacs.** The author wants it on, and the editors most people come from
  have it on.
- **Stepping over any closer, as Helix and Zed, or over a balanced one, as
  `electric-pair-mode`.** Simpler, with no positions to keep, but a `)` typed to close a call
  written by hand is eaten. VS Code's default steps over only what it brought, which is what
  the coordinator asked for.
- **Pairing `'` everywhere but after a word.** Wrong in Rust, where `'a` is a lifetime, and in
  prose, where an apostrophe can start a word (`'tis`, `'90s`).
- **Asking the syntax worker whether the cursor is in a string.** The highlights already say so
  when they are fresh; waiting for the worker at a key would block typing.
- **Pairing in the minibuffer.** Emacs's `electric-pair-mode` does, but a prompt's answer is a
  file name, a regexp or a command's name more than code.
- **Waiting with the region's wrap.** It costs little next to pairing, and both `electric-pair-mode`
  and smartparens do it.

## Backticks in messages, as amended

Amended on 2026-12-03, by the author's choice, put through the coordinator. As first decided,
`` ` `` paired only in Markdown and the languages that quote with it. But a commit's message, a
pull request's, a review's message to a session, a native session's composer and a worktree
session's brief are read as Markdown by GitHub or Claude, and code in them is quoted with
backticks. Typed there, a backtick went in alone.

Now `` ` `` also pairs in those modes: Git Commit, the pull request's message, the review's
message, the composer and the brief. The other rules stay: not after or before a word's
character, nor after the same backtick, so `` see`foo` `` and a fence's three backticks type as
before. `'` still never pairs there, and Fundamental and a native session's answer still pair
`"` and the brackets only.
