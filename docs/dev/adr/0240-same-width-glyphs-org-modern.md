# 0240. Same-width glyphs: Org's stars and bullets as org-modern draws them

- Status: Accepted
- Date: 2026-12-06

## Context

[ADR 0228](0228-org-mode-showing-org-files-and-tangling.md) step 11 plans "same-width
replacements": the author's Emacs draws an Org file's heading stars and list bullets as other
characters through the org-modern package, with no layout change. Its section 4 lists them as
"the last star as the level bullet and leading stars as blanks; `-` and `+` bullets as `◦` and
`*` as `•`; table rules in box drawing". In oso, Org's stars and bullets are drawn as typed.

The author's Emacs was read for this ADR: its `init.el` settings, org-modern's option defaults
and font-lock rules, and `emacs -Q --batch` probes on synthetic files (Org 9.8.10, org-modern
of 2026-11-16, the author's options). None of it is copied (ADR 0020). It gives:

- **The heading's last star is the level's bullet.** `org-modern-star` `replace` draws it as
  `◉ ○ ◈ ◇ ✳` for levels 1 to 5 (`org-modern-replace-stars`), and levels past 5 take the last,
  `✳`. Its face is org-modern's symbol face over the heading's own, so it is drawn in the
  level's colour.
- **The leading stars stay as typed under `org-indent-mode`.** The author sets
  `org-modern-hide-stars` to `" "`, but org-modern turns that off whenever `org-indent-mode` is
  on, and the author's `org-startup-indented` turns it on before org-modern starts. Their
  `org-indent-mode-turns-on-hiding-stars` nil keeps Org's own hiding off too. So `** Two` shows
  as `*○ Two`. With `org-indent-mode` off, the leading stars are blanks.
- **Bullets go by their character, not their depth.** `org-modern-list` draws `-` and `+` as
  `◦` and `*` as `•`. A bullet is the line's first character past any spaces and tabs, then a
  space or a tab; a `*` bullet must be indented, and a bullet with nothing after it on its
  line stays. Numbered bullets stay.
  Nested items show `◦` in the author's files only because their
  `org-list-demote-modify-bullet` turns demoted bullets into `-`.
- **Not in src, export or example blocks.** Org fontifies these blocks (`org-protecting-blocks`)
  as their own text and takes the display properties off them, from the begin line to the end
  line, so no glyph is drawn there. Comment, verse, quote and center blocks and drawers keep
  theirs. Org reads a block as its fontification does, which is not the way `org-indent-mode`
  reads lesser blocks (ADR 0237):
  - a block opens at `#+begin_NAME`, NAME being its letters, in any case, whatever follows;
  - it runs to the first later line that is a heading, or stars and other whitespace (a tab,
    the line's end, U+00A0), or `#+end_NAME` with no letter or digit after NAME;
  - a heading that ends a src, export or example block keeps no glyph, as the display
    properties are taken off up to the end of the line that ends the block;
  - blocks do not nest: a `#+begin_` line inside a block is its text;
  - a `#+begin_` line with no end and no heading after it opens nothing, and Org's matcher then
    reads no block past it in the stretch it fontifies.
- **Tables** (`org-modern-table-vertical` 1): a table's `|` is drawn as a 1-pixel line, and a
  separator row's `-` and `+` as a thin overlined space, so a table is narrower than its text.
  A rule of 5 or more dashes is drawn as a struck-through line.
- **Not same-width:** checkboxes and priorities are drawn as Nerd-font icons (ADR 0228 already
  leaves them undrawn), TODO keywords as boxes with padding (the author's files have none), and
  the hidden `#+` of keywords and emphasis markers are concealment, ADR 0228 step 12.
- **On the cursor's line too:** org-modern's glyphs are display properties, which Emacs draws
  wherever the cursor is.

## Decision

### 1. Glyphs, drawn in place of the buffer's characters

A glyph is a character drawn in the cells of the buffer's character, which keeps its column and
width: no row, wrap, cursor cell, click or region moves, and copy, search, motion and the
agent channel read the text as typed. `display_map::row_clusters`, the clusters a frame draws,
is the only place that gives one: a cluster that has a glyph comes as
`CellKind::Glyph { faced_at }`, with the glyph as its text, no whitespace mark, and the buffer
offset whose face it is drawn in. `DisplaySnapshot::clusters` and its other readers never see
a glyph.

### 2. Org's glyphs

While they are on in an Org buffer, as org-modern draws them with the author's options:

- **A heading,** stars and a space at the line's start: its last star is `◉ ○ ◈ ◇ ✳` by level,
  `✳` past level 5, in the face of its title (the offset after its stars), so in the level's
  colour (the author, Q4). Its other stars are blanks while the buffer has no line prefixes, and
  stay as typed, dim, while `org-indent-mode` is on (the author, Q1).
- **A bullet,** `-` or `+` after any blanks, or `*` after one blank at least, then a space or a
  tab: `◦` for `-` and `+`, `•` for `*`, in the bullet's face.
- **Neither** in a src, export or example block as Org's fontification reads it (above), nor on
  a heading that ends one.

Tables and rules come in a second pull request of this step. They are drawn in box drawing,
`│` for a table's bar, `─`, `┼`, `├` and `┤` in its separator rows, and `─` for a rule, so a
table keeps its width. This differs from Emacs's thin lines, and the author accepted it.

### 3. When glyphs are on

- **`[org] modern`** (bool) in the configuration, off by default as in Emacs without org-modern,
  turns them on for every Org buffer that opens, as the author's `global-org-modern-mode`
  (the author, Q2). No `#+STARTUP` keyword, as org-modern has none.
- **`M-x org-modern-mode`** toggles them for the buffer. It is a view setting that changes no
  text, so it has `Look` reach. As `org-indent-mode` (ADR 0237), oso refuses it outside Org
  mode, and a buffer that leaves Org mode loses its glyphs.
- They are drawn on the cursor's line too, as in Emacs. ADR 0228 step 12's reveal on the
  cursor's line is for concealment only.

### 4. Where they come from, and cost

- ADR 0237's `LinePrefixes` index holds the headings and block lines while a buffer has line
  prefixes or glyphs, and its block lines carry both readings of the line, `org-indent-mode`'s
  and Org's fontification's (a hash of the block's name). Lines of stars and other whitespace
  are runs of their own, which `org-indent-mode`'s rules read as any other line.
- A line's glyphs are read from its first clusters, and whether it is in a block from the index:
  O(log n) plus the block lines of its section, at most 4096 runs. The renderer asks once a row
  it shapes, and its cache of shaped rows keeps the result until an edit, or until glyphs or
  line prefixes are turned on or off, which change the fold revision it checks.
- Turning glyphs on builds the index if line prefixes have not: O(n), once per open or toggle,
  as ADR 0237 measured.

## Changes to accepted ADRs

- **ADR 0228**, section 4, step 3: "the last star as the level bullet and leading stars as
  blanks" now holds only while `org-indent-mode` is off. While it is on, as in the author's
  Emacs, the leading stars show as typed. Section 1's "the last star drawn as a level bullet and
  leading stars as blanks (org-modern)" reads the same way. Its step 11 is this ADR.
- **ADR 0237**, section 3: "Hiding leading stars, and drawing them as the author's `org-modern`
  does, is ADR 0228's step 11" is this ADR. With `org-indent-mode` on, the stars before a
  heading's last one keep showing as typed.

## Consequences

- An Org file looks as it does in the author's Emacs, with no layout change and no new layer
  of coordinates.
- `CellKind` gains a variant that only the drawing path sees. Every exhaustive match on it
  takes it as text or as nothing.
- The glyphs need fonts that have them. oso's monospace font, or its fallback, draws each in
  one cell, as their East Asian width is ambiguous or neutral.
- Org's fontification of blocks is followed as it is, including what reads as a quirk: a
  heading that ends an unclosed src block keeps its stars.

## Alternatives considered

- **Replacing the text in `DisplaySnapshot::clusters`:** every reader of the clusters would
  see the glyphs, among them word motion, wrapping's hanging spaces and whitespace marks. One
  draw-only path is smaller.
- **Highlight classes from the Org highlighter:** it already marks stars and bullets, but in
  its worker, after the text arrives, and capped for large files; glyphs from the index are
  there with the first frame. The level bullet's face still comes from the highlights.
- **`org-indent-mode`'s lesser blocks for where no glyph goes:** they disagree with Emacs in
  comment and verse blocks, in blocks a heading cuts, and in unclosed ones.
- **Hiding leading stars under `org-indent-mode` as well**, as the author's
  `org-modern-hide-stars` asks: their Emacs does not, and the author chose what it shows (Q1).

## The author's answers (2026-12-06)

- Q1: leading stars as typed, dim, under `org-indent-mode`, as their Emacs shows them; blanks
  without it, as org-modern draws them.
- Q2: `[org] modern` off by default; the author turns it on in their configuration.
- Q4: the level bullet in the heading's level colour.
- Tables and rules in box drawing, a cell a character, accepted as a divergence.

## As built (2026-12-06)

- **Corpus:** `display_map/glyphs/corpus.el` prints, from `emacs -Q --batch` with org-modern
  loaded from a path its environment names, every star and bullet glyph of 406 documents, with
  `org-indent-mode` on and off. oso's glyphs equal every record. Runs of 3,006 and 20,006
  documents matched as well, before the corpus was kept at 406.
- **Tests:** glyphs take the cells of what they stand for (property); after random edits, they
  equal a fresh pass's (property); the level bullet's face offset; no whitespace mark on a
  hidden star; the renderer shapes the glyphs in their cells with the title's face for the
  level bullet; the dispatcher's setting, toggle and refusal outside Org, and the leading stars
  under `org-indent-mode`; an e2e flow over the dev socket, whose state gives each row as
  drawn as `text.glyphs` where a row has a glyph.
- **Cost** (`text_perf -- org-indent`, release build, UI thread): turning glyphs on is 10.7 ms
  for one heading over a million lines, 18.4 ms for a 100 MB document and 50.2 ms for a crafted
  million headings, the index's build. Reading a frame's 60 rows as drawn takes 49 to 74 µs
  with glyphs, against 25 to 36 µs without, and only for rows the renderer shapes again.
- **Org's fontification in batch reads the whole buffer**, while on Emacs's screen it reads
  stretches of it. After a `#+begin_` line that ends nowhere, which can only be in the last
  section, oso reads no block to the buffer's end, as the batch does; on the screen, a later
  block in another stretch may be read.

#### Settings that come after a file opened (2026-12-06)

The configuration is read off the UI thread, so the file named at launch, or one a restart
carries, may open before `[org]`'s settings are applied, and opened without them, for
`startup-indented` (ADR 0237) as for `modern`. The Org buffers that open before the first
settings are now kept with what their `#+STARTUP` said of indenting, and when the settings come
(`Editor::settle_org_startup`), each that is still in Org mode and was not toggled since takes
the look it would have opened with. Later settings are for the buffers that open after them, as
Emacs's startup options are.

### Tables and rules, as built (2026-12-06)

The author's answers: a separator that is a table's last line is a plain line (`─`, Q1); one
that is its first line has `├`, `┼` and `┤` as any other (Q2); a rule's leading blanks stay
blank (Q3).

- **What org-modern does,** read from its code and probed in `emacs -Q --batch`: a bar is a `|`
  with the line's start, a space or a dash before it and its end, a space or a dash after it,
  or a `+` between dashes, found one after another from where the last match ended. So in
  `| |` and `|-|` the second `|` is no bar, nor the first in `|a |`, while in `| -+- |` the
  `+` is one. A separator's line covers its leading blanks too, from the line's start to its
  last `|`. A rule needs a newline after its dashes, and no blank after them.
- **Rules,** `display_map/glyphs/tables.rs`: a bar is `│`; in a separator row a line that starts
  with a `|` past its blanks follows, `├` at the row's first `|`, `┤` at its last and `┼`
  between; in one that is its table's last line, `─`, as Emacs draws no vertical line there.
  Every other character of a separator row up to its last `|`, but a `|` or `+` that is no bar,
  is `─`; a rule's dashes are `─`.
- **Corpus:** `display_map/glyphs/tables.el` prints what org-modern draws on each character of
  407 documents' table rows and rules: a bar, a bar of a last separator, a separator's line, a
  rule's. oso's glyphs, read back to those, equal every record. Runs of 3,007 and 20,007
  documents matched as well.
- **Divergences:** a tab before a separator row, or in it, stays a tab, where Emacs draws a
  narrower line in its place, and the corpus writes separators after spaces only. A line longer
  than 16 KiB is drawn as typed, as its bars are found from the line's start for each row.
- **Cost** (`text_perf -- org-indent`): reading a frame's rows of a million-row table as drawn
  takes 67 µs, against 28 µs without glyphs. A crafted 16 KiB table row wrapped over the whole
  window takes 0.94 ms (p99 1.06 ms) against 50 µs, as each row reads the line again, and only
  for rows the renderer shapes again.

### Left
- A setting for the glyphs themselves, if anyone asks; they are the author's.
