# 0224. Comment commands, as Emacs's

- Status: Accepted
- Date: 2026-12-04

## Context

oso had no way to comment code out: no `M-;`, no `comment-region`. The author asked, through the
coordinator, for Emacs's commands with Emacs's behaviour: `comment-dwim` on `M-;`,
`comment-line` on `C-x C-;`, `C-u M-;` killing a comment, and `M-x comment-region` and
`uncomment-region` (with `comment-or-uncomment-region`, which `M-;` runs on a region), each at every cursor as one undo step. Neither key was bound. On macOS
Command is Meta, so `M-;` is `Cmd-;`.

Emacs's `newcomment.el` takes its markers from the major mode and comments a region in its
`comment-style`, `indent` by default: each line gets its own markers, at the region's least
indentation, with `comment-padding`, one space, after the start. Blank lines are skipped
(`comment-empty-lines` is nil).

Indentation is [ADR 0115](0115-indentation.md)'s: a mode's rules, the buffer's indent setting
from EditorConfig over the configuration, and a region's lines read in one pass with a bound on
what a command reads. Strings and comments are read as `sexp` reads them
([ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md),
[ADR 0218](0218-brackets-and-quotes-typed-in-pairs.md)): from the buffer's highlights, or with
none, its mode's lexer over one line.

## Decision

The coordinator approved the rules on 2026-12-04.

### The markers

| Markers | Modes |
| --- | --- |
| `//` | Rust, Go, JavaScript, TypeScript, TSX, C, C++, Swift |
| `#` | Ruby, Bash, TOML, YAML |
| `%` | LaTeX |
| `/* */` | CSS |
| `<!-- -->` | HTML, Markdown |

A mode with a line comment uses it. A mode with only a block comment wraps **each line** in it, as
Emacs's default `indent` style does: `/* a */` on one line and `/* b */` on the next, not one
comment around the region. JSON has no comments: every comment command says "No comment syntax is
defined in this mode" and changes nothing. So do Fundamental mode, the text buffers (a commit's,
pull request's and review's message, a brief, a session's composer) and every buffer oso writes.

### A region's lines

`comment-region`, `uncomment-region`, and `M-;` and `C-x C-;` with the region shown take the lines
`indent-region` takes: from the line of the region's start to the last line that starts before
its end, so a region ending at a line's start does not take that line. Emacs's `comment-line`
takes that line too; the author's lines selected with `C-n` would otherwise take one too many.
Several cursors' regions that overlap are decided as one.

- **Commenting** puts the start marker and one space at the least indentation of the lines with
  text, and for a block comment, one space and the end marker after each line's text. A line of
  only spaces and tabs is left as it is. A line already commented is commented again, as
  `comment-region` nests.
- **Uncommenting** removes, on each commented line, the start marker and one space after it, and
  for a block comment one space before the end marker and the marker. A line not commented is
  left as it is.
- **Toggling**, for `M-;` and `C-x C-;`: uncomment if every line with text is commented, comment
  otherwise, as `comment-or-uncomment-region`.
- **Tabs**: the indentation is not rewritten. The marker goes where the line's own indentation
  reaches the least column; a tab that passes that column keeps the marker before it, so the
  line's text stays where it was.

"Commented" is read from the text alone: the start marker right after the indentation, and for a
block comment, the end marker at the end of the text. It does not read strings, so a line in a
multi-line string or a raw string that starts with `//` counts as commented. A Rust doc comment
`/// a` uncommented on its own becomes `/ a`; commented and uncommented again, it comes back.

### `M-;` (`comment-dwim`)

At each cursor:

- **With its region shown and not empty**: toggles the region's lines. The edit hides the region,
  as Emacs deactivates the mark.
- **With none, on a line with code**: if the line has a comment, the cursor goes to the comment's
  text, past the marker and one space. Otherwise a comment is added **one space after the code**
  (`a(); // |`), with the cursor in it, and for a block comment between its markers
  (`a { } /* | */`).
- **With none, on a blank line**: the line is indented to the column its mode's rules give, then a
  comment is started there. In a mode with no rules to reindent by (Markdown, YAML, LaTeX, Swift),
  the line keeps its spaces and tabs.

A line's comment is the first start marker on it that starts a comment as `sexp` reads it, so a
`//` in a string, `$#` in a shell script or `\%` in LaTeX is not one. Markdown's lexer knows no
comments, so there it is the first `<!--` outside inline code.

**One space after the code, not `comment-column`.** Emacs puts a new end-of-line comment at
`comment-column`, 32 by default, or one space after code that passes it, and realigns an
existing comment there. oso always puts it one space after the code and leaves an existing
comment where it is. rustfmt, gofmt for a lone comment and Prettier put one space; a fixed column
would add spaces the formatter takes back, and realigning would undo a file's own alignment.

### `C-u M-;` (`comment-kill`)

With a prefix argument and no region shown, `M-;` kills the comment of the cursor's line, with
the spaces and tabs before it, into the kill ring as `C-k` kills: `C-u` one line, a number N
that many lines, as Emacs's `comment-dwim` passes an integer on. `M-x comment-kill` takes N lines
from the cursor's, a negative N the cursor's line and those before it. A block comment that ends
on the line is killed to its end; a line comment to the line's end. A line with no comment is
left as it is. With the region shown, a prefix argument is ignored and `M-;` toggles it.

### `C-x C-;` (`comment-line`)

With no region at a cursor, it toggles N lines from the cursor's (1 by default), then the cursor
goes to the indentation of the line after them, so repeating it walks down, as Emacs 25's. A
negative N takes the cursor's line and the |N| − 1 before it, and the cursor goes to the line
before them, so repeating it walks up. N = 0 changes nothing. With the region shown, it toggles
the region's lines, and the cursor stays.

### Several cursors and undo

Every change of one command, at every cursor, is one edit: one `C-z` undoes it. Two cursors on a
line comment it once. A cursor whose line another cursor's region holds goes with the region.

### Bounds

What a command reads is bounded as `indent-region`'s is (`REGION_LIMIT`, 6 MiB of lines read),
and what it changes too: at most 30,000 splices, `MAX_CHANGED_LINES`, which is 30,000 lines with
line comments, 15,000 with block comments, and 30,000 comments killed; and at most 4 MiB
inserted. A region with more lines to comment is refused before any line is read for markers.
Past any bound, the command changes nothing and says "Region too large to comment" or "Too much
text to insert".

A line's text is searched for its comment in one pass over it, with no seek per marker found.
Whether a marker starts a comment is read within a key's share of the string budget at every
cursor, as typed pairs do (ADR 0218). Past that budget a comment may go unseen, so `M-;` and
`comment-kill` change nothing and say the region is too large, rather than add a second comment
or skip one. A line whose first and last bytes cannot be a comment's markers is judged with no
read. `comment-line` reads the indentation of each cursor's next line, at most 4 KiB, outside
the bound.

## Consequences

- `oso-core`'s `Editor` gains `comment_dwim`, `comment_region` with `CommentAct`, `comment_line`
  and `comment_kill`, and `CommentError`: new public items, listed in
  `guardrails/public-api/oso-core.txt`. The rules live in
  `oso-core/src/editor/indent/comment.rs` and its `line.rs`, beside the region commands whose
  line reader, region rows and bounds they share.
- `oso`'s `commands/comment.rs` registers six commands with `Reach::Change` (the five above and
  `comment-or-uncomment-region`, which `M-;` runs on a shown region), and
  `bindings/comment.rs` binds `M-;` and `C-x C-;`.
- No new dependency, crate or layer edge.

## Alternatives considered

- **`comment-column`, as Emacs.** See above: formatters disagree with it, and realigning
  existing comments would undo alignment the file chose.
- **One block comment around the whole region** (Emacs's `multi-line` and `box` styles). A
  nested `*/` in the region would end it early, and uncommenting would need to find the pair;
  per-line markers toggle line by line, as the line comments do.
- **Reading strings when deciding whether a line is commented.** It would need a lexer pass over
  every line of the region, or the highlights, which may be stale. A line in a string that starts
  with a comment marker is rare; the toggle may then take its marker out of the string.
- **Taking the markers from `sexp`'s lexer table.** That table says what reads as a comment,
  which is not what to write: JSON's reads `//`, and Markdown's reads none. The two stay apart,
  and a test checks that in every mode with markers, `M-;` finds the comment it added.
- **JSON with `//`.** The JSON highlighter accepts comments, but JSON itself has none, and a
  file with them is not JSON to most readers.
