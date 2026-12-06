# 0229. Folding

- Status: Proposed
- Date: 2026-12-05

## Context

[ADR 0006](0006-display-model.md) put a FoldMap first in the display pipeline, below the
TabMap: buffer → FoldMap → InlayMap → TabMap → WrapMap → BlockMap. Nothing of it is built
(`display-model.md`). [ADR 0228](0228-org-mode-showing-org-files-and-tangling.md) builds it as
Org's step 9 and lists its public items: the display map's `fold(range, placeholder)`,
`unfold`, `folds_in` and `is_folded`, and a buffer's fold set. Org's cycling, its startup
visibility and heading motion are step 10; InlayMap is step 12.

What oso has today:

- A `DisplayPoint`'s row is a logical line, and every reader of the display map relies on it:
  kills, `TAB`, `goto-line`, the agent channel's `text`, the gutter. What draws and scrolls
  reads **view rows** through `window::Rows`: a window's WrapMap's rows, or one a logical line
  when it does not wrap ([ADR 0100](0100-soft-wrap.md),
  [ADR 0103](0103-soft-wrap-in-a-window.md)). A view row is a span of the buffer that starts at
  a cell column of its logical line and draws that line's clusters.
- The TabMap mirrors the rope's chunks and shares their text; a display cluster depends only on
  its chunk (ADR 0053). Below it, a FoldMap would change the TabMap's coordinates, the
  invalid-byte table and the bidi count, and every `DisplayPoint` reader.

The author asked that what the person sees match Emacs as a rule (2026-12-05). Org 9.8.10 in
Emacs 32 (`emacs -Q --batch`, on synthetic text only) folds `* A`'s subtree in
`* A\nbody1\nbody2\n* B\n` by hiding from the end of `* A` to the end of `body2`: the header's
line break is hidden, the subtree's last one is not. The folded row shows `* A...`, and point
has two places on it: before the ellipsis (the end of `* A`) and after it (the end of
`body2`). Drawers and blocks fold the same way, from the end of their first line to the end of
their last. What Emacs does at the edges is listed in 4 and 5.

## Decision

### 1. A fold hides a range; its row joins what is around it

A fold hides a range of the buffer, `start..end`, and shows its placeholder at `start`. Org
passes the end of a heading's line to the end of its subtree's last line, as Emacs does. An
empty range folds nothing.

What shows is what Emacs shows: the text before the fold, the placeholder, and the text after
the fold's end, **on one row**. A line break inside a fold ends no row. A `DisplayPoint`'s row
is a **display line**: a buffer line, with the lines a fold hides, and the rest of the line its
end is on, joined to the row of its start. Its column counts the placeholder's cells, and a tab
after a fold goes to the next stop of the display column, as Emacs's does. Without folds a
display line is a buffer line, as now.

The join is built **above the TabMap**, in the `DisplaySnapshot`:

```
Buffer → (InlayMap) → TabMap → FoldMap → WrapMap → (BlockMap) → view rows
```

This amends ADR 0006's order. The TabMap, its chunks, their checkpoints, the invalid bytes and
the bidi count stay as they are, keyed by buffer offsets. A display line is pieces of buffer
lines, each read from the TabMap from a column the pieces before it give (its clusters and
`column_after` take a starting column), and the placeholders between them. Every reader of a
row, the renderer, the cells of regions and matches, the click, the cursor's box, the preedit
and the WrapMap, reads it through the `DisplaySnapshot`, as now, and so sees the join. A reader
that wants a buffer line's number (the gutter's line numbers, the agent channel's `text`,
`goto-line`) reads the rope's lines instead: step 9b finds them all. It reads them through
`DisplaySnapshot::buffer_point(offset)` and `buffer_point_to_offset(point, bias)`, a buffer
line and its cell column as Emacs's `line-number-at-pos` and `current-column` give them under a
fold (Emacs 32, `emacs -Q`, synthetic text), or through the rope. What counts by buffer lines
then: the modeline's line and column, the gutter's numbers, `move-to-column`, tab stops,
paragraphs, sentences, defuns found by their lines, `transpose-lines` and `transpose-chars` at
a line's end, a review's rows and a pair's map of lines, and the agent channel's and the dev
socket's rows and points. What goes by display lines stays so: `C-n`, `C-p`, `<home>`, `<end>`,
clicks, the current line's band and diagnostics' marks on rows.

The placeholder's characters are display clusters of a new `CellKind::Placeholder`, which the
renderer draws in the `fold-placeholder` face. A fold's start is at the placeholder's first
cell and its end just after it, as a cluster of several cells is: a column on the placeholder
gives its start, or past its first cell its end with `Bias::Right`. An empty placeholder takes
no column, and its column gives the fold's end, but at a display line's column 0, which gives
the line's start, as every line's does. The placeholder's first cluster is at the fold's start
and the others at its end (7). Where the cursor at a fold's end draws is
step 9c's: Emacs in a terminal draws it on the ellipsis's last cell, and 9c draws it as a GUI
frame of Emacs does.

### 2. Folds are the buffer's, and nest

A buffer has one fold set, in its `DisplayMap`; every window on the buffer shows the same
folds, as in Emacs. Folds are not saved, and folding is not undone. A change that replaces the
whole text (a reload, a recovery: `Rewrap::Whole`) drops them all; step 10 sets an Org buffer's
visibility again when it opens.

Folds nest, as Emacs's overlays do:

- Folding a range that holds folds keeps them inside the new one; folding a range inside a fold
  puts it inside that fold. Folding the range of a fold again gives it the new placeholder.
- `unfold(range)` shows the outermost folds that meet `range`. The folds inside them stay, and
  show folded: a folded drawer in a folded subtree is still folded when the subtree shows.
- Folds that touch stay two, and show one placeholder, the first's, as Emacs shows one
  ellipsis for invisible text that runs on.
- A fold that crosses another, holding part of it, takes it in: the new fold hides both.
  Emacs keeps two overlays that show the same until one is shown. Org never folds across a
  fold (its folds are a subtree, a drawer or a block, and these nest), so oso keeps folds a
  tree, whose costs stay bounded.

### 3. The FoldMap

A `SumTree` in the `DisplayMap` of gaps and the outermost folds; each fold holds the folds
inside it as a `FoldMap` of its own, in offsets from its start. The summary counts bytes, folds
and the line breaks they hide, so an offset and a display line convert in O(log f · log n), f
the outermost folds. A snapshot clones it in O(1), with the TabMap.

API (`DisplayMap` and `DisplaySnapshot`, the items ADR 0228 lists):

- `fold(range, placeholder) -> bool`: whether it folded anything.
- `unfold(range) -> bool`: whether it showed anything.
- `folds_in(range) -> impl Iterator<Item = Fold>`, `Fold { range: Range<usize>, placeholder:
  &str }`, the outermost folds that meet `range`, in order.
- `is_folded(offset) -> bool`: whether the character at `offset` is hidden.

The placeholder is at most 16 bytes, one row: a control, a line break or a bidi control in it is
refused (`fold` returns false). Org passes ` ▼` (ADR 0228). It is drawn, never typed: no offset
is inside it.

### 4. Edits, as Emacs's

`DisplayMap::sync` follows each edit in O(log f) plus the folds it touches, as an Org 9.8 fold
(an overlay that does not grow at either end) follows it:

| Edit | The fold |
|---|---|
| inserting inside it, a line break among others | grows: the text is hidden |
| inserting at its start (typing at the end of a folded heading) | moves: the text shows before the placeholder |
| inserting at its end (typing after the placeholder) | stays: the text shows after the placeholder, on its row |
| deleting inside it, or replacing inside it | shrinks or changes, still hidden |
| a replacement by query-replace or its `!` of all its text, or of text at its start or end | keeps the new text hidden, as Emacs's `replace-match` (`adjust_markers_for_replace`) |
| a replacement by query-replace across its start | takes its start back to the replacement's: the new text is hidden |
| deleting all its text | is gone |
| deleting across its start (the header's line break, or from the header into it) | keeps what is left hidden, now from the middle of the header's line: `* Abody1` shows `* A ▼` |
| deleting across its end, or the line break after it | keeps what is left; the next line joins its row after the placeholder |
| undoing an edit inside it | hidden again, as the undo is an edit inside it |
| undoing a deletion of all its text | the text comes back shown: the fold went with it |

An edit before a fold shifts it; an edit after it leaves it. A fold inside another follows the
same rules. These are Emacs's own primitives: an edit is a deletion and then an insertion, as
typing over a region and undo make, and query-replace's are replacements, as `replace-match`
makes them, in which a position inside the replaced text goes to its start and one at its end
shifts; a replacement of nothing is an insertion (Emacs 32, `emacs -Q --batch`, synthetic text).
An agent's `change` runs a command, which edits as that command does.
Org's commands add a check of their own, `org-fold-catch-invisible-edits` (`smart` by default):
typing or deleting at a folded heading's end shows the fold first, and an edit that would change
hidden text is refused and the fold shown. That is Org's, and step 10 takes it.

### 5. Point, as Emacs's

- A folded row has two places for point: the fold's start, drawn on the placeholder's first
  cell, and its end, drawn as Emacs draws it (1). No cursor stays inside a fold.
- `C-f` from the start goes to the end, `C-f` again past the line break; `C-b` back the same.
  Word motion that would land inside goes to the end going forward and to the start going back,
  as Emacs's point adjustment does.
- `C-n` and `C-p` move by display lines: from a folded heading to the next visible line, from
  the line after a fold to its row. The goal column counts the placeholder's cells: a column on
  them goes to the fold's start, its last one to its end, one past them into the text after.
- `<end>` goes to the end of the row, the fold's end; `<home>` to its start.
- `C-e` and `C-a` go as mwim does: it reads the line through the mode's line functions, then
  Emacs's point adjustment takes point out of a fold (Emacs 32, Org 9.8.10, `emacs -Q --batch`,
  synthetic text). Outside Org, `end-of-line` and `beginning-of-line` read buffer lines, hidden
  text and all: `C-e` on a folded heading goes to the fold's start, and again stays there;
  from the fold's end it goes to the end of the code after it, then the line's end. `C-a` from
  the fold's end goes into the fold's first line, so to the fold's start, then the heading's
  start; from text after the fold, to the fold's end. In Org, `org-end-of-line` on a folded
  heading goes to the fold's start from anywhere on its row, and `org-beginning-of-line` to the
  heading's start, for every `org-special-ctrl-a/e`; the special keys' heading and tag stops are
  step 10's. Which lines mwim reads is the mode's (`MwimLines`).
- `kill-line` at a fold's start kills to the end of the row, the hidden text with it.
- After each command, a cursor that any other command left inside a fold, a jump such as
  `goto-line`, xref, `M-g n` or a diagnostic, shows that fold for good, as Org's
  `org-fold-show-context` does, and every fold over it. A mark inside a fold shows nothing.
  Which folds show is the mode's (`Mode`): every mode shows every fold over the cursor, as
  Emacs's `isearch-open-invisible` on plain overlays does, but Org, which shows its own
  context, as Org's defaults do (ADR 0228, step 10e; below).
- A fold made over a cursor takes it to the fold's end, as Emacs's point adjustment
  (`adjust_point_for_property`, Emacs 32) takes point that was already in the range, so the
  next command does not show it.
- `mc/edit-lines` (`C-x SPC`) puts a cursor on each display line, not on the lines a fold
  hides: multiple-cursors steps with `next-logical-line`, which goes over them (Emacs 32,
  `emacs -Q --batch`, synthetic text; multiple-cursors itself was not at hand).
- A click on the placeholder's first cell puts point at the fold's start, on its other cells
  at its end.

### 6. Search, copy and the agent channel

- isearch, regexp isearch and query-replace search the buffer's text, hidden text included, as
  Emacs (`search-invisible` is `open`). A match inside a fold opens it, and every fold over it,
  while the match is current; moving to another match closes those the new one does not meet,
  and `C-g` closes them all. The folds that hold point when the search ends stay open, one
  whose end is point among them (start < point <= end, as `isearch-open-necessary-overlays`).
  query-replace does the same for each match it asks about, and its `C-g` keeps point and so
  its fold, as Emacs's does. The buffer keeps the folds it opened for now, which follow edits as
  folds do; one whose text a replacement took all of folds nothing again, as Emacs's emptied
  overlay hides nothing.
- Copy, kills and yank read the buffer's text: a region over a fold copies the hidden text, as in
  Emacs. Yank does not fold what it inserts; Org's `org-yank` folds yanked subtrees, which is
  Org's and not in scope.
- The agent channel's `text` reads buffer lines, hidden ones included. The `state` tool's `text`,
  what a window shows, follows display lines: hidden text is left out and a fold's row shows its
  placeholder. The channel gets no fold tool here; step 10's commands are `Look`.
- A fold hides nothing from the secret rules: a buffer that may hold secrets withholds its text
  folded or not.

### 7. Windows and drawing

- A window reads its rows through the `DisplaySnapshot`, wrapped or not, and so shows display
  lines (1).
- A window that wraps breaks a row in the placeholder as in text: after its space, so that when
  only its last cell is past the edge, the rest goes on the next row, as Emacs splits its
  ellipsis. Its space never hangs in the mark's column (ADR 0104): when the space itself does not
  fit, the row breaks before the word before it, as Emacs does (Emacs 32, a terminal frame 24
  columns wide, synthetic text). The hidden bytes go with the placeholder's first cluster, so
  point at the fold's start stays on the first row and point at its end goes with the rest:
  the placeholder's other clusters are at the fold's end, and a row that starts among them
  starts at that offset, on the cell where it broke. Such a row keeps how many cells it starts
  before its offset's column; no rewrap starts there or joins old rows there, but at the row
  before it, as its column is not its offset's.
  Without wrap, a placeholder past the window's edge is cut, as a truncated line is in Emacs.
- A change of the fold set reaches each window on the buffer as a splice over the changed range,
  as an edit does, with no byte changed: the window rewraps it within the command's budget and
  leaves the rest provisional for a wrap job (ADR 0102). The changed range is the one asked
  for and every fold it met before or meets after. Once the budget is spent, a further change
  costs O(log n) a window, as a spent edit does, so no count of changes is needed.
- The renderer draws `CellKind::Placeholder` clusters in the `fold-placeholder` face, dim, as
  Org's `org-ellipsis` face. `ScreenRow` needs no new field.
- The gutter's line numbers, diagnostics' signs and the current-line highlight follow view rows,
  so a hidden line shows none of them; a display line's number is its first buffer line's. A
  diagnostic inside a fold shows on no row; `M-g n` to it shows the fold (5).

### 8. Cost bounds

- The FoldMap: an offset and a display line convert in O(log f · log n) plus the folds on that
  line; an edit is O(log f) plus the folds it meets, at each level of nesting it reaches; `fold`
  and `unfold` are O(log f) plus the folds they take in or bring out. About 64 bytes a fold, the
  placeholder shared. f is at most the buffer's bytes, and a fold of every other byte is one of
  the crafted inputs.
- A display line's columns past a fold: one `column_after` (O(log n)) a fold on the line; a
  column back to an offset, the same, and a search of O(log n) steps past a tab.
- A wrapped window: a fold change rewraps its range within the command budget.
- Motion: O(log f · log n) a step.
- isearch: the folds over the current match are opened, and closed again in O(log f) each.
- Benchmarks: a 100,000-heading buffer folded to its headings, then scrolled, moved through with
  `C-n`, edited and unfolded, wrapped and not, with thresholds in `perf/compare.rs`.

## Changes to accepted ADRs

- **[ADR 0006](0006-display-model.md)**, "buffer → FoldMap → InlayMap → TabMap → WrapMap →
  BlockMap → display rows": the FoldMap now goes between the TabMap and the WrapMap. A display
  row is a display line (1). The rest of the pipeline holds.
- **[ADR 0228](0228-org-mode-showing-org-files-and-tangling.md)**, "Public items": the fold API
  is as 3 gives it, with `display_map::Fold`, `CellKind::Placeholder`, `Editor::fold`,
  `Editor::unfold` and the `fold-placeholder` face (approved by the author, 2026-12-05;
  `CellKind::Placeholder` in place of the `ScreenRow::folded` first proposed, once text after a
  fold joined its row). Step 9b adds `DisplaySnapshot::buffer_point`,
  `buffer_point_to_offset` and `fold_revision`, and the face is `Face::FoldPlaceholder`
  (approved 2026-12-06). A fold changes `fold_revision` and not the buffer's revision, which
  syntax, servers and completion key on.

## Consequences

- Without folds nothing changes. With them, a `DisplayPoint`'s row is a display line, and what
  read it as a buffer line's number reads the rope's lines instead.
- InlayMap, when it comes, goes below the TabMap as ADR 0006 says; the FoldMap's offsets stay
  the buffer's, as the WrapMap's are until then.
- Folds that cross are joined into one (2), where Emacs keeps two overlays.
- The two windows of a buffer cannot show different folds.
- An agent's edit inside a fold stays hidden, as an edit by any Lisp does in Emacs.

## Alternatives considered

- **FoldMap below the TabMap, as ADR 0006 placed it:** the same display lines, but the TabMap's
  items would mirror fold chunks rather than share the rope's, the invalid bytes and the bidi
  count would move, and the WrapMap and every edit would go through a second set of offsets.
- **Text after a fold on a row of its own** (an earlier draft): every reader of a row stays one
  buffer line's, but Emacs shows it on the fold's row; the author chose Emacs's (2026-12-05).
- **Whole-line folds** (the first draft): one place for point on a folded row where Emacs
  has two, and edits at the edges that differ from Emacs's.
- **An edit that touches a fold shows it** (the first draft): the author chose Emacs's rule.
- **Folds per window:** Emacs's are per buffer.
- **Folds that do not nest** (an earlier draft): a folded drawer in a folded subtree would show
  when the subtree does; the author chose Emacs's (2026-12-05).

## As built

### Step 9b-1: folds in windows, buffer lines and drawing

- `DisplaySnapshot::buffer_point`, `buffer_point_to_offset` and `fold_revision` were added to
  what 3 lists (approved 2026-12-06), and the face is `Face::FoldPlaceholder` in `oso-render`.
- A fold change rewrapped each window from its view in 9b-1; 9b-2 made it a splice (7).

### Step 9b-2: placeholders in wrapped rows

- **No count of fold changes.** 7 first said that past 256 fold changes in one command a
  window's wrap starts over. It does not: once the command's budget is spent, a further change
  is a spent splice, which costs O(log n) a window (provisional rows over the changed range and
  a stale range for the wrap job), so many changes cost no more than starting over would, and
  the view's rows stay exact where the budget reached.
- **A row inside a placeholder** keeps `back`, the cells it starts before its offset's column,
  in the WrapMap's row item, which stays 8 bytes. A rewrap, a realize near the view, a spent
  edit and the preedit's layout step back to the row before such a row; a rewrap never resyncs
  with old rows there, and an old boundary is never one.
- **An empty placeholder at a display line's start**: column 0 gives the line's start, not the
  fold's end, so that the line's start is where its first row's bytes start.

### Step 9c-1: point, search and lines under folds

- The check after each command is in `Editor::end_command`; it needs no list of jumps, as a
  landing's `cluster_start` leaves an offset inside a fold where it is.
- Emacs's `replace-match` keeps a fold over text that replaced its edge or all of it
  (`adjust_markers_for_replace`), where a deletion and then an insertion does not.
  Replacements follow Emacs's rule in the next PR; typing over a region and undo stay a
  deletion and an insertion, as in Emacs.

### Replacements, after 9c-1

- An edit carries its kind, `EditKind::Spliced` or `EditKind::Replaced`, from
  `Editor::apply_replacements` through the staging to `FoldMap::edit` and the folds shown for
  now. query-replace's answers and its `!` replace; every other edit, an undo's among them, is
  spliced. An agent's `change` runs a command and so edits as it does: it has no replacement of
  its own.
- The test of 9b-2 that edited under folds passed the rope's rebuilt chunks to the folds as the
  replaced range, so no fold lived through its edit; it now passes the replaced range, as a
  buffer's edit does.

### Motion over placeholders, after the replacements

- A placeholder's first cluster stands for the hidden run it shows, folds that touch joined, and
  its later clusters for nothing: they sit at the run's end. `C-f`, `C-b`, a count of them, and
  the code's end that `C-e` finds take a placeholder as one step, through `motion::hidden`, so
  no stop is inside a fold, whatever the placeholder's clusters. Before, `C-f` and `C-e` from a
  fold's start landed inside it, and `C-b` from its end stayed there.
- A trailing blank hidden at the end of a fold's text is not read for `C-e`'s code end: the
  code ends at the fold's edge where Emacs's would end before the blank and be adjusted out.

### Step 9c-2: the dev socket and the benchmark

- The dev socket's `fold` and `unfold` fold the selected window's buffer as an Org command
  will, and `get-state`'s `folds` lists the outermost folds in view, at most 256, for the
  end-to-end flows. `fold` takes up to 65,536 ranges in one request, so that the benchmark
  folds its 100,000 headings in five. A buffer that may hold secrets gets no fold from there
  and shows none, as whether a range hides anything tells its length. The agent channel is
  unchanged (6).
- The benchmark's keys and typing over the folded buffer, wrapped or not, are held to the 8 ms
  budget of every key; their thresholds against the baseline wait for six runs on `main`, and
  until then they are reported only, as folding and unfolding the whole buffer are.
- Fold-all over 100,000 wrapped headings took about 9 s against 0.7 s unwrapped, about 90 µs
  a fold, as each fold rewraps its row: step 10's `S-TAB` must apply its folds as one batch.
  Typing over the wrapped folded buffer reached a p99 of 7 ms against the 8 ms budget.
- That cost is the folds', not the file's: on the same 9 MB file, a key took 4.2 ms at p50
  folded against 1.5 ms unfolded (macOS, the app's own key-to-present times). Folding's own work
  on an edit is about 0.1 ms; the rest is finding where display lines start, O(log² f) rope
  and tree reads per drawn row, several times a frame. A follow-up keeps each gap's line breaks
  in the fold tree's summary, so that a display line's start is one seek.

### Display lines in one seek, after 9c-2

- The text that shows between folds counts its line breaks in the fold tree, as each fold counts
  those it hides, so a display line's start is one seek: after the line breaks that show before
  it, past those the folds before it hide. Before, a search over the folds read the rope at each
  step, O(log² f) reads for each drawn row. With 100,000 folds a display line's start took
  0.27 µs against 4.3 µs (in-process, release build).
- The counts come from the TabMap where a stretch of the tree is put back: one line read at
  each edge of a fold, as the folds' own counts took before.

### A batch refold, for step 10

Org's `S-TAB` changes a fold for each heading, which one at a time would cost a take, a put and
a rewrap each (9c-2). `DisplayMap::refold(range, keep, folds, placeholder)` changes them all in
one take and one put: every fold inside `range` at any depth goes unless `keep` keeps it, and
`folds` come, nested with those that stay, as `fold` would put them in one after another (a
property test holds it to that). `Editor::refold` brings the windows along in one splice. The
`keep` is how Org keeps its drawers' and blocks' folds while it changes its outline's (ADR
0228, step 10a); FoldMap still has no kinds of folds.

### Org's context, step 10e

The choice section 5 left to step 10: in an Org buffer, a cursor a command leaves inside a
fold shows Org's `ancestors` context, the entry around it and the lines of the headings above,
not every fold over it; and a search or query-replace that ends with point in a fold it opened
folds them all again and shows Org's `lineage` context around point, as Org's
`org-fold--isearch-reveal` does. Emacs itself reveals nothing after a plain `goto-line` into a
fold; oso keeps its rule that no cursor stays hidden, and takes the detail Org's
`org-fold-show-context` uses for any other jump. Typing, `RET`, `DEL` and `C-d` at a fold check
first, as section 4 says, with Org's `smart`. What each shows, and its corpora, are ADR 0228's
"Step 10e as built". `Mode::reveal` gives `Reveal::Context` for Org; an Org buffer larger than
`ORG_OUTLINE_LIMIT`, whose outline is not read on the UI thread, shows every fold over the
cursor as other modes do.
