# 0237. Line prefixes: Org's virtual indentation

- Status: Accepted, amended by 0240
- Date: 2026-12-06

## Context

[ADR 0228](0228-org-mode-showing-org-files-and-tangling.md) puts `org-indent-mode`'s virtual
indentation in its step 12, with InlayMap and concealment. The author opens every Org file
indented (`org-startup-indented`), with 2 columns a level (`org-indent-indentation-per-level`)
and the heading's own stars shown (`org-indent-mode-turns-on-hiding-stars` nil). In oso, every
line of an Org file is drawn from the window's left edge, so this is the difference the author
sees most.

`org-indent-mode` changes no text. It gives each line two display properties: `line-prefix`,
drawn before the line's first row, and `wrap-prefix`, drawn before each row the line continues
on. Org 9.8.10 in Emacs 32 (`emacs -Q --batch`, synthetic text only), with the author's
settings, gives:

- **The latest heading decides.** A heading of level `n` (n stars, then a space) gets a line
  prefix of `n - 1` cells. Every other line after it, up to the next heading, gets `2n` cells.
  Lines before the first heading get none. Only the latest heading's level counts: `***` right
  after `*` gives 2 and 6 cells, not more.
- **A heading is a line of stars and a space, wherever it is.** `* x` inside a src block is a
  heading for `org-indent-mode` too. `*bold*`, `**` and `*` alone are not.
- **The wrap prefix lines up under the text.** For a heading, it is the line prefix plus
  `n + 1` cells, past the stars and their space. For an item's first line, it is the line
  prefix plus the item's body column: past the bullet and its space (`1. one` is 3 cells), not
  past a checkbox (`- [ ] box` is 2). For any other line, it is the line prefix plus the
  columns of its own leading blanks, a tab counted to the next multiple of 8. A blank line
  gets the same prefixes as text would.
- **Org's own refresh after an edit is not always right.** In 11 of 500 random edits, the
  prefixes it left differ from a fresh pass over the edited text: joining a heading's line onto
  the line before keeps the old level's prefixes below, until the file is opened again. oso
  gives what a fresh pass gives.
- **What the prefix shows:** a heading's line prefix is stars in the `org-indent` face, whose
  foreground is the background, and every other prefix is spaces in that face. Both are drawn
  blank.

What oso has: since [ADR 0165](0165-native-claude-sessions-the-route.md), the WrapMap can
indent the rows a line continues on (`wrap_map/indent.rs`, a native transcript's lines). Each
`window::ScreenRow` carries that indent, and drawing, the cursor's x, mouse hits and the wrap's
width already respect it. A line's first row is never indented. FoldMap ([ADR 0229](0229-folding.md))
changes no column. InlayMap, which would insert text below the TabMap, is not built.

## Decision

### 1. Line prefixes, a display property of logical lines

- **Each logical line has a first prefix and a rest prefix, in cells.** Its first view row is
  drawn after `first` blank cells, and each row it continues on after `rest` blank cells. A
  row holds that many cells fewer, so the WrapMap wraps the first row at `width - first` and
  the rest at `width - rest`.
- **Columns do not change.** A `DisplayPoint`'s column, `current-column`, `C-a`, `C-e`,
  `goto-line`, the modeline's column, `TAB` and the indentation commands, kills and the agent
  channel's `text` all read the buffer as before, as in Emacs, where a prefix is no text. Only
  where a cell is drawn, and which buffer position a mouse hit at an x means, move.
- **Prefixes are drawn blank,** in the window's background. The region, `hl-line` and
  search matches do not cover them, as in Emacs, where a prefix takes no face of the text it
  stands before. A click in a prefix goes to the line's or row's first character.
- **ADR 0165's transcript indent becomes a rest prefix** with a first prefix of 0, computed as
  it is now. One mechanism serves both, and nothing a transcript shows changes: the same rows,
  breaks and indents. A transcript grid snapshot test is kept unchanged as the proof.

### 2. Where prefixes come from

- **A `LinePrefixes` index in `display_map`** (crate-private), owned by the `DisplayMap` and shared by every
  window on the buffer, kept in step with each edit like the other layers. It is a
  [`SumTree`](../../../crates/oso-core/src/sum_tree.rs) over the buffer's lines whose summary
  holds the lines and bytes it covers and the level of the last heading in it, so the level in
  force at any line is found in O(log n). An edit reads again only the lines it touched.
- **The rule is the display map's own,** chosen by the buffer's mode: `None` for every mode
  but Org, `Org { per_level }` for Org. It reads a line's start only: stars and a space for a
  heading, a bullet for an item's first line (`-`, `+`, `*` when indented, `N.` or `N)`), and
  leading blanks. It needs nothing of `org` (the layer rules keep `display_map` and `org` apart),
  and nothing of the element tree: Emacs's prefixes, as above, need no more.
- **A window's WrapMap reads it** through the snapshot it wraps from, as it reads the
  TabMap's clusters now, on the UI thread for rows near the view and in its job off it
  ([ADR 0102](0102-soft-wrap-what-building-it-changed.md)).

### 3. When Org buffers are indented

- **As `#+STARTUP` says, then the configuration:** `indent` turns it on and `noindent` off, as
  in Org. With neither, a new `[org] startup-indented` setting decides, off by default as in
  Emacs (the author, Q1); the author turns it on in their own configuration.
- **`org-indent-mode`** toggles it for the buffer, as in Emacs. It is a buffer's view
  setting that changes no text, so it has `Look` reach and the agent channel may run it. Unlike
  Emacs, which turns it on in any buffer, oso refuses it outside Org mode, where its prefixes
  would mean nothing; a buffer that leaves Org mode loses them, as a major mode change kills
  Emacs's buffer-local minor modes.
- **2 cells a level,** Org's default and the author's, fixed, with no setting (the author, Q2).
- **The heading's own stars show as typed.** Hiding leading stars, and drawing them as the
  author's `org-modern` does, is ADR 0228's step 11 (same-width replacements).

### 4. Edits and cost

- **Typing in a body line** changes its own prefixes only if its leading blanks or bullet
  change: the WrapMap rewraps that line, as now.
- **Adding, removing or changing a heading's stars** changes the first prefix of every line up
  to the next heading: those lines' rows have a new width. The WrapMap rewraps them as for a
  new width, within the command's budget, and past it in its job (ADR 0102); rows not yet
  rewrapped are provisional, as after a resize. Without wrapping, nothing is rewrapped: only
  the drawing moves.
- **Bounds:** the index costs one item a line of text read, O(log n) a query, and O(lines
  touched + log n) an edit. A crafted file of a million headings, or of one heading over a
  million lines whose stars change, stays within the WrapMap's existing budgets, measured in
  `text_perf` before the step is done.
- **A narrow window:** a prefix never takes more than half the window's width, as ADR 0165's
  indent does, so text keeps room.

## Changes to accepted ADRs

- **ADR 0228:** step 12's "virtual indentation" moves to a step of its own, step 12a, built by
  this ADR before step 11 (the other steps keep their numbers). Step 12 keeps InlayMap and
  concealment.
- **ADR 0165:** the transcript's indent of continuing rows is a rest prefix (1). Its rule and
  numbers do not change, and neither does anything a transcript shows.
- **ADR 0006 / `display-model.md`:** the pipeline gains `LinePrefixes` beside the WrapMap: it
  maps no coordinates, and it says how far each line's rows are drawn in.

## Consequences

- Org files look as the author's Emacs shows them, before any text is hidden.
- Changing a heading's level in a large section rewraps the section; past the budget, rows are
  provisional until the job ends, as after a resize.
- The prefix is a second source of a row's x besides its columns: drawing, the cursor's
  rectangle, mouse hits, the input method's position and the browser area's edge must all read
  the row's prefix. They read `ScreenRow`'s, as for ADR 0165's indent now.
- Markdown or another mode could use the same index later with a rule of its own.

## Alternatives considered

- **Inside InlayMap, as ADR 0228 planned:** a prefix is no inline text. It never splits a
  line, never moves a column and is never copied, and InlayMap is the largest step left. Tying
  the two would keep the most visible difference until the last.
- **Real spaces in the buffer:** what `org-adapt-indentation` does. It changes the file.
- **Org's element tree for each line:** `org-indent-mode` reads only a line's start and the
  latest heading, so the tree would cost more and match no better.
- **Scanning up for the latest heading on each query:** O(lines) under one long section, on
  every view row read; the index makes it O(log n).
- **The prefix in `org`:** `display_map` and `org` sit on one layer and may not use each
  other; and the WrapMap's job, off the UI thread, needs the prefixes with its snapshot.

## The author's answers (2026-12-06)

- **Q1:** `[org] startup-indented` is off by default, as in Emacs; `#+STARTUP: indent` and
  `noindent` win over it.
- **Q2:** 2 cells a level, fixed, with no setting now.

## As built (2026-12-06)

- **Code:** the index is `display_map/line_prefixes.rs`, crate-private: runs of gap lines,
  heading lines with their level, and the begin and end lines of the lesser blocks (comment,
  example, export, src, verse), in a `SumTree`. An edit reads again the lines it touched. The
  prefixes of a display line are `display_map/prefixed.rs`: the first one from the index alone,
  the rest one also from the line's leading blanks and bullet, at most 1,024 columns of it. The
  WrapMap's `Fit::prefix` gives either a transcript's indent or a line's prefixes, each at most
  half a row; its fast path for a line that fits reads the first prefix only. A rewrap stops
  only where a row starts with the prefixes it had, at a line's start too, and the line after
  it kept its own, as an edit that makes a heading leaves its own line's prefixes but changes
  the lines after (a property-test seed of 2026-12-06), and an edit within
  half a row of a line's start lays the line out again from its start. A `ScreenRow`'s indent is
  its first prefix on a line's first row; `Screen::lead` gives the blank cells before its origin,
  and `Screen::shown_end` the column past the text area. `editor/org_indent.rs` sets the rule and
  splices every window on the buffer over all of it.
- **New public items:** `Editor::org_indented`, `Editor::set_org_indented`,
  `Editor::set_org_startup_indented`, `Screen::lead` and `Screen::shown_end`.
- **The dev socket** reports `text.leads`, the blank cells before each row, only when a row has
  some, so other buffers' state is as it was.
- **Tests:** the corpus (17,365 rows, and after 500 random edits a fresh pass's runs); a
  property test of edits against a fresh index; the WrapMap's rows after their prefixes, at most
  half a row, and after random edits equal to a fresh wrap; the cursor's place against its
  screen row in Org windows, wrapped and not; the dispatcher's `#+STARTUP`, the setting, the
  toggle, the cursor's cell, a click in a prefix and every row's columns; an e2e flow over the
  dev socket. The dispatcher's text-grid snapshot of a transcript is unchanged. The e2e flow and
  the app check found two overflows a first row's lead brought, in a row's cell count and in the
  cursor's place for the input method, windmove and hover; `Window::cursor_place` now gives the
  row's lead with its origin.
- **Measured** (`text_perf -- org-indent`, release, on the UI thread): turning the mode on takes
  10.6 ms in one heading over a million lines, 18.9 ms in a 100 MB document and 47.5 ms in a
  crafted file of a million headings, then one wrap job; a frame's rows take 27 to 76 µs at
  p50. A command that changes the stars of a heading over a million lines takes 2.9 ms at p50
  (10 µs with the mode off). Before the index's block check stopped building strings for each
  line, turning it on took 0.4 to 0.7 s.

### Left

- **Building the index off the UI thread** for files over 1 MiB, in the outline worker that
  already reads their outline at open (ADR 0228, step 10). Turning the mode on is once an open
  or a toggle, so this PR keeps it on the UI thread.
- **A toggle across a restart:** a restart opens each file again, so the mode is as
  `#+STARTUP` and the setting say, as Org's folds are.
