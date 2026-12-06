# 0242. Org src blocks: their code indented by its language

- Status: Accepted
- Date: 2026-12-06

## Context

[ADR 0228](0228-org-mode-showing-org-files-and-tangling.md) part B gives Org's `TAB` and `RET`
Org's own `org-indent-line` rule, but a src block's code lines keep their indentation: Org
indents them by the block's language, which oso did not do. The author's Emacs has
`org-src-tab-acts-natively` at its default, on, `org-src-preserve-indentation` off,
`org-edit-src-content-indentation` 0 (Org's default is 2) and `indent-tabs-mode` off; their
babel languages are shell, C, Go, Python, PlantUML, Graphviz and gnuplot, and most of their
config files' src blocks are Emacs Lisp.

What Org 9.8 does was read from its behaviour and probed in `emacs -Q --batch` on synthetic
files; none of it is copied (ADR 0020):

- **`TAB` on a code line,** a line strictly between `#+begin_src` and the block's closing line:
  1. The block's base is the indentation of its first line, its first affiliated keyword's
     (`#+name:`) if it has one, plus `org-src-content-indentation`. Org first puts the line at
     the base.
  2. Org copies the code into an edit buffer, without the indentation all its lines with text
     share: none if one of them has none, and a blank line with less loses its blanks. Org's
     search for the least starts at the edit buffer's end, so it never takes more than the
     code's characters and one, and takes that many when no line has text: every blank line
     then loses its blanks.
  3. The language's major mode indents the line there.
  4. Every line that is not empty is written back with the base in front, in the Org buffer's
     style, and the block replaced if it changed. So one `TAB` may move every line of the
     block, and a block at column 2 in a list item with content indentation 0 has its code at
     2, wherever it was.
  5. A line left empty goes to the base.
- **`-i`** on the `#+begin_src` line, among the switches after the language, keeps the code
  where it is: no base is added or taken, and the language indents the line as it stands.
- **`RET`** is `newline` with `electric-indent-mode`: the blanks before the break go and the new
  line is indented as `TAB` would. In a list item, with text after the cursor, Org takes that
  text away, makes and indents an empty new line, then puts the text back after the cursor.
- **A language without a mode** opens the edit buffer in Fundamental mode, whose
  `indent-according-to-mode` gives the line before's indentation, or none if it is blank.
- **`C-M-\`** gives a block's opening and closing lines Org's column, as before. If the region
  reaches the block's first code line, from before the block or from inside it, Org then indents
  all of its code in the edit buffer, by steps 2 to 4 for every line but an empty one, each line
  on the text the one before left. A region that starts inside a block leaves the block's
  opening line as it is.

## Decision

### 1. `TAB` and `RET` on src code lines, as Org's

In an Org buffer of the person's, `TAB` on a src code line and `RET` making one do steps 1 to
5 above, in `indent::org_src` (crate-private), checked against Emacs. Only the blanks lines
start with change; Org's escaping commas stay, and the language reads the lines without them,
as Org's edit buffer has them. Other lines keep Org's rule (ADR 0228). With several cursors,
Org's other lines go first, then each code line in turn on the text the one before left, all
one undo step.

### 2. The language's rules are oso's for that language

The language word names a mode as the block's highlighting does (ADR 0228 step 4: `sh`,
`shell`, `bash` and `zsh` are Bash, `c++` and `cpp` C++, `js` JavaScript, and so on, any ASCII
case), and the line is indented by that mode's rules ([ADR 0115](0115-indentation.md), ADR 0164,
ADR 0215) and that mode's setting in the person's configuration: a Go block's code with tabs, a
shell block's with two spaces. Code in an Org file is indented as the same code in its own file
in oso, as Org's is as in Emacs. A word that names no mode in oso, Python's among them, and a
block with no word take Fundamental mode's rule, which is Emacs's for it.

### 3. `[org] src-content-indentation`

The base's columns past the block's first line, 0 to 8, 2 unless set, as Org's
`org-src-content-indentation`. `Editor::set_org_src_content_indentation` takes it. Neither
`org-src-tab-acts-natively` nor `org-src-preserve-indentation` has a setting: both stay at
Org's defaults, which the author has.

### 4. Cost

A line reads its section, as Org's rule does (ADR 0228), and copies the block's code once,
within the command's read budget (1 MiB); past it the line keeps its indentation. The
language's rules read the copy within the same budget, as over a buffer of its own.

### 5. `C-M-\` over src blocks

In an Org buffer of the person's, `C-M-\` takes Org's own columns as before (ADR 0228), then
indents the whole code of every block the region reaches, as above, by the rules and setting of
section 2. Both are one command's edits, one undo step, within `indent-region`'s budget and
limits. Org does not reindent a saved buffer, so Org stays out of `[save] indent` (ADR 0216).

## Changes to accepted ADRs

- ADR 0228, part B: a src block's code lines no longer keep their indentation on `TAB`, `RET`
  and `C-M-\`; this ADR indents them.

## Consequences

- One `TAB` in a block whose code is not at its base moves the whole block there, as in Org.
  With the default 2, the author's blocks, written at content indentation 0, move 2 columns
  right on their first `TAB` until their configuration says 0.
- Code in a language without an oso mode is indented as its line before, so Python's blocks
  get no help past keeping their level.

## Alternatives considered

- **The language's own Emacs rules:** oso has no Emacs Lisp interpreter, and its modes'
  rules are the ones the person already uses for those languages.
- **Leaving lines of languages without a mode as they are:** Fundamental mode's rule is what
  Emacs does there, and keeps the base step working.

## As built (2026-12-06)

- **What it does,** `indent/org_src.rs`: a code line is found in the section's element tree
  (`org::element`); its base from the element's first line; the switches as Org reads them,
  after the language: `-i`, `-k`, `-r`, `-l` with a quoted format, or `-n` or `+n` with an
  optional number, `-i` among them keeping the code. Each change to a line's blanks is Emacs's
  `indent-line-to`: a line already at the column is left as it is, one going right keeps its
  blanks, without its last spaces if a tab fits from the tab stop before, and one going left is
  cut at the column, a tab across it split into spaces. Org's columns count a tab to the next
  multiple of 8, the language's to its tab width.
- **The editor,** `editor/indent/org_src.rs`: `TAB` splits its cursors' lines into code lines
  and the others, which take Org's rule first; `RET` makes its breaks, then on each new code
  line takes the blanks at the end of the line before and indents it, in a list item a line
  with text as if it were empty, the cursor staying before that text.
- **Matched against Emacs:** `indent/org_src/corpus.el` defines a toy language that indents
  two columns for each `(` still open, one level less before a `)`, in spaces and in tabs, and
  prints what Org's `TAB` and `RET` do to its blocks in 409 documents (9 written, 400 from a
  fixed seed: blocks at several columns, in items and after headings, with `#+name:` lines,
  `-i`, tabs, blank and whitespace-only lines, an unknown language word, one or two `TAB` or
  `RET` in a row), with content indentation 0 and 2. The test plugs the same toy rule, and
  Fundamental mode's, into oso's transform: every one of the 818 texts and points matches.
  Runs of 3,009 and 20,009 documents, 6,018 and 40,018 texts, matched as well.
- **Divergences:** a language word in another case than Org's own (`SH`) takes its mode, as
  the block's highlighting does, where Emacs finds none and uses Fundamental mode.

- **`C-M-\`,** the second part: `indent::region_blocks` finds the blocks a run of rows reaches,
  from its first line with text, and `Native::region` indents a block's whole code. The editor
  works out Org's own columns first, then the code's from the text with them made, and applies
  the two as one command's edits. `corpus.el` prints what Org's `C-M-\` does in 409 more
  documents (9 written, 400 from a seed of their own, some after a `TAB`), each with content
  indentation 0 and 2. The test runs oso's Org pass, then the native one: every one of the
  818 texts matches, 1,636 with `TAB`'s and `RET`'s.
- **Divergence, from ADR 0228:** Org's pass may move lines outside the region: a plain list
  that starts before it moves as a whole. Emacs changes them; oso's `C-M-\` changes only the
  region's lines, as it did before this ADR. The test applies every line Org's pass changes; with
  only the region's, 12 of the 1,636 texts differ, each in such a list's lines before the
  region. The code's columns do not, as they follow the block's opening line.

### Left

- Lines outside the region that Org's pass moves (above).
- Python's own rules, which need a Python mode.
- Settings for `org-src-tab-acts-natively` and `org-src-preserve-indentation`.
