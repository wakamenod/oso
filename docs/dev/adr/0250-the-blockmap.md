# 0250. The BlockMap: whole rows below a buffer's lines

- Status: Accepted (the author, 2026-12-07)
- Date: 2026-12-07

## Context

- [ADR 0006](0006-display-model.md) puts a BlockMap above the WrapMap: blocks between rows,
  possibly taller than one, with a height index so that `y → row` stays O(log n).
  [ADR 0100](0100-soft-wrap.md) left open whose it is: "the buffer's or the window's, is decided
  when it comes".
- [ADR 0231](0231-images-and-pdfs.md)'s step 7 builds its first slice: blocks of whole rows
  below a buffer line, which the cursor never enters, "no pixel heights yet". Its step 8 draws a
  transcript's thumbnails over them.
- [ADR 0246](0246-variable-row-heights.md)'s eight PRs build on it: its first puts the height
  index in the BlockMap's summary, its third scrolls by pixels with `vscroll` for a block taller
  than the window, its fifth gives blocks pixel heights.
- A window's rows are its WrapMap's: a `SumTree` of view rows in bounded items, kept in step with
  edits, fold changes, the rows realized near the view, jobs and their reports, and width
  changes ([ADR 0100](0100-soft-wrap.md), [ADR 0103](0103-soft-wrap-in-a-window.md),
  [ADR 0229](0229-folding.md), 7). A window that does not wrap holds none, and counts one row a
  display line.

## Decision

The author approved the plan on 2026-12-07, its six questions as recommended.

### 1. Whose it is (Q1)

- **The blocks are the buffer's**, in its `DisplayMap` beside the folds and conceals: every
  window on it shows the same ones, as folds are. They are not saved and not undone.
- **Their rows are each window's**, in its WrapMap's tree: a line with a block ends an item of
  rows, its last row carries the block's rows, and the summary counts them. A `y`, a row as the
  screen counts them, and a view row convert both ways in one seek, O(log n). ADR 0246's pixels go
  in the same summary.
- **A window on a buffer that does not wrap** holds rows that never wrap while the buffer has
  blocks: one a display line, and the blocks' after them, built as a wrap's first provisional
  rows are, with O(log n) more a block, and exact at once, with no job. With no blocks, it holds
  none, as before.
- Every path that makes rows reads the blocks from the display snapshot where a line ends, so
  rows kept through edits, fold changes, realizing and reports count them as rows made from
  scratch do, provisional ones too.

### 2. A block and its anchor (Q3)

- `Block { line, rows, key }`: `rows` whole rows below buffer line `line`, at most
  `MAX_BLOCK_ROWS` (255, so that a row's count stays in the byte a view row has free), and the
  mode's `key`, by which it knows what to draw over them.
- **The anchor** is the end of the line: the offset of the line break that ends it, or the
  buffer's end on the last line. At most one block sits below a line; of several, the last wins.
- **Edits:** text inserted at the anchor goes before it, so the block stays below its line; an
  edit that deletes or replaces the line break drops the block. A mode sets its blocks again, as
  it does its conceals ([ADR 0244](0244-org-concealment.md)).
- **Folds:** a block whose line break a fold hides shows nowhere; one at the end of a display
  line's last buffer line shows below that display line. A search that opens the fold shows it.
- **Setting:** `Editor::set_blocks(buffer, lines, blocks)` puts a span of lines' blocks anew. It
  changes no byte and no revision of the buffer; the windows follow in the same call, as a splice
  over the lines, as a fold change does (ADR 0229, 7). `DisplaySnapshot::block_revision` counts
  the changes, for a cache of rows.

### 3. Motion and scrolling (Q2)

- A block's rows hold no text and no offset: no cursor is ever in one. `C-n` and `C-p` move by
  display lines, so from the line above a block they reach the line after it.
- The rows scrolling counts are the screen's, a block's among them: `C-v`, `M-v`, the wheel,
  following the cursor, `recenter` and paging count them as rows.
- **A window's top is never a block's row.** Its top stays an offset, the start of a row of
  text. A top that would fall in a block goes to the row of text after it when the view moves
  down, and to the block's line when it moves up: a block scrolls whole, as an Emacs image line
  does without pixel scrolling. A block taller than the window shows its top rows until ADR 0246
  brings `vscroll`. (ADR 0246's PR 3 built it: a block that fits still scrolls whole, by this
  rule; a top in one taller than the window stays at its line with a `vscroll` into it.)
- A cursor the view leaves behind goes to the nearest row in view, and from a block's row to the
  block's line, which is in view too.

### 4. Drawing, agents and the dev socket (Q4, Q5)

- The frame's `Screen` gives a block's rows as rows that hold no text, with the block's key and
  which of its rows each is; they get no line number, and the region, isearch, diagnostics and
  the other marks paint nothing on them. The renderer draws them blank; ADR 0231's step 8 draws
  a picture over them.
- The agent channel's and the dev socket's visible rows give a block once, `{ "block": rows }`,
  between the rows of text, ADR 0246's form, in rows until rows have heights.
- A dev-only control request, `set-blocks`, puts blocks on a buffer for an e2e flow.

### 5. Steps

1. **7a:** the buffer's blocks, their rows in the windows' rows, the window's rows that never
   wrap, scrolling, and `Editor::set_blocks`, with no caller yet. No visible change.
2. **7b:** the `Screen`'s block rows and every reader of them, the renderer, agents and the dev
   socket, `set-blocks` and an e2e flow.

## Consequences

- ADR 0231's step 8 and ADR 0246's PRs have rows to build on; ADR 0246's first PR adds pixels to
  the same summary.
- A buffer with no blocks costs what it did: one test that it has none where a line's last row
  is made, and none where a window's rows are counted. A view row stays 8 bytes.
- A window on a buffer that does not wrap holds a tree of rows while the buffer has blocks:
  about one item a 256 lines and two a block, built on the UI thread as a wrap's first
  provisional rows are, when the blocks come or the window shows the buffer.
- At most 255 rows a block until ADR 0246 gives blocks pixel heights.
- A window's top cannot rest inside a block until `vscroll`; a block taller than the window
  scrolls past whole. (ADR 0246's PR 3 built `vscroll`.)

## Alternatives considered

- **A BlockMap of the window's, its own tree of runs of rows and blocks over the wrap's rows**
  (Zed's shape): two trees, and every path that changes a window's rows, edits, realizing, jobs,
  reports, width and folds, would have to bring the second along too.
- **A list of each window's blocks, built again on any change:** O(b log n) an edit, too slow
  with many blocks or, after ADR 0246, many scaled headings.
- **The blocks in each window:** a mode's blocks are the buffer's, as its folds are, and every
  window on it would need them set.
- **A top inside a block now** (`Scroll` holding a row into it): left to ADR 0246's `vscroll`,
  which scrolls by pixels.
- **Dropping a block on any edit of its line:** typing on a link's line would make its picture
  flicker until the mode set it again.
