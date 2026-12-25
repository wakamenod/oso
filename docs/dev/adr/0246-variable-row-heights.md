# 0246. Variable row heights

- Status: Accepted, amended by 0351 (headings' weights, and level 2 at 1.1 times), 0354 (which lines are scaled) and 0301 (a message's toast is in the scaled font, though it is no buffer's); and by 0300, as amended (so is a header's name)
- Date: 2026-12-07

## Context

- [ADR 0006](0006-display-model.md) supports variable row heights in the architecture
  ("inline images, larger headings, multi-row blocks"); rows are uniform by default. The
  display model (`docs/dev/display-model.md`, "Row heights") plans how: a height index in the
  BlockMap's tree, so that `y → row` stays O(log n).
- Nothing is built yet. Everything that lays out or reads a window's text assumes rows of one
  height, the cell's:
  - the frame's regions and the windows' heights, in rows ([ADR 0035](0035-sumtree-rope-and-cell-grid.md),
    "Cell grid"; [ADR 0052](0052-glyphs-stay-in-their-cells.md));
  - the `window::Screen`, whose rows are indexed from the window's top, and `ViewTop`, a row;
  - scrolling, `scroll-margin`, `recenter` and paging, counted in rows;
  - a click's `y → row`, the cursor's box, the input method's place, labels, and floats and
    popups placed by cells;
  - the renderer's row cache and each row's `y`, its index times the cell's height;
  - the dev socket's and the agent channel's rows, and every e2e flow that reads them.
- [ADR 0231](0231-images-and-pdfs.md) plans the BlockMap's first slice (its step 7): blocks of
  whole rows below a buffer line, which the cursor never enters, "no pixel heights yet". Its
  step 8 draws a transcript's thumbnails over a block's blank cells.
- [ADR 0228](0228-org-mode-showing-org-files-and-tangling.md) draws an Org level-1 heading
  bold "in place of a taller row" (the author), until variable row heights exist.
- The author's Emacs: `org-level-1` and `markdown-header-face-1` are `:height 1.2`; Org's
  level 1 is normal weight, Markdown's bold. Inline images are off at start, as Emacs's
  defaults (`org-startup-with-inline-images` nil), and turned on by command.

## Decision

The author accepted all of it on 2026-12-07, the three uses beyond Org's level-1 headings
included. Its first PR waits for ADR 0231's step 7, the BlockMap's whole-row blocks.

Rows of a text area may be taller than a cell, in two ways, with one height index. The frame
outside text areas stays a grid of cells.

### 1. Two kinds of tall rows

- **Blocks** (ADR 0231's BlockMap) get a height in pixels, not a whole number of rows. A block
  sits below a buffer line; the cursor never enters it. Images use them.
- **Scaled lines:** a display line drawn at a scale, 1.2 for a heading. Each of its rows is
  `scale` times the cell's height, its glyphs are rasterized at `scale` times the font's size,
  and its cells are `scale` times as wide. Headings use them.

### 2. The height index

- The BlockMap's tree summarizes rows and pixels: `y → row` and `row → y` are O(log n) over
  blocks and scaled lines, as ADR 0006 plans.
- A buffer with no block and no scaled line keeps today's path: a row's `y` is its index times
  the cell's height, and the index costs one test that it is empty.
- Scales come from a mode, as faces do: Org's and Markdown's level-1 headings. A scale is per
  display line, not per span, as Emacs's `:height` on a whole heading line is.

### 3. Columns on a scaled line

- A scaled line's rows fit `floor(columns / scale)` of its cells: the WrapMap wraps it at that
  width, and a line with no wrap shows that many before the window's edge.
- Columns stay counted in the line's own cells for motion and the goal column. `C-n` and `C-p`
  carry the goal as a pixel `x` across lines of different scales, as Emacs's
  `line-move-visual` does, and land on the cell under it.

### 4. Windows, scrolling and clicks

- `ViewTop` stays a row, plus a pixel offset into that row, which is non-zero only for a block
  taller than the window (Emacs's `vscroll`). The rows in view are those whose tops fit the
  window's pixels.
- `scroll-margin`, `recenter` and paging count pixels: a page is the window's height less two
  of the base rows, as today's two rows. (oso has no `scroll-margin` yet; see PR 3, as built.)
- A click maps `y` to a row through the `Screen`'s row tops, and `x` to a cell through that
  row's cell width.
- The cursor's box, the input method's place, labels and floats anchored to a row take its
  pixel top and height. A float stays a grid of cells inside itself.
- The gutter draws each row's number at its row's top, in the base size.

### 5. Text scaling is another mechanism

Emacs's `text-scale-adjust` (`C-x C-+`) scales a buffer's whole text in a window: its rows
stay uniform at another size. It changes a window's cell metrics, not row heights, and is not
part of this ADR; it would come with a decision of its own.

### 6. The uses

1. **Org level-1 headings at 1.2** (and back to normal weight, as the author's face): a scaled
   line. Cost: one more raster size in the glyph atlas for the glyphs headings use, a few
   hundred; a rewrap of a heading's line when its scale comes or goes.
2. **Markdown level-1 headings at 1.2, bold**: the same, from Markdown's highlighting.
3. **Inline images in Org and Markdown**, as `org-display-inline-images` and
   `markdown-display-inline-images`: off at start, one command each turns them on for the
   buffer, as Emacs's `C-c C-x C-v` and `C-c C-x C-i`.
   - A link to a local image file, `[[file:x.png]]` or `![alt](x.png)`, gets a block below its
     line, the picture's height, at most the text column's width and ADR 0231's 400 logical px
     unless a width is given (`#+attr_org: :width`). PR 8 replaced these sizes with the
     author's Emacs settings; see "PR 8, as built".
   - Decoding is ADR 0231's helper's, never in oso's process, with its size caps; a file is read
     only once its block would show. Remote addresses are never fetched. Opening a file still
     reads nothing it names until the command turns images on.
   - Cost: ADR 0231's about 1 ms a picture in the helper, and its texture budget.
4. **A transcript's thumbnails** (ADR 0231, step 8): a block of the thumbnail's pixel height
   instead of whole rows drawn over, so that no blank cells are left below a short picture.
   Cost: nothing past the block.

### 7. Agents and the dev socket

The agent channel's and the dev socket's text stays rows of text; a block is reported as
`{ "block": height }` between them, so an agent reads what the window shows without pixels.
A scaled row is reported as its text.

### PRs

1. The height index in the BlockMap's summary, `y ↔ row`, on ADR 0231's whole-row blocks. No
   visible change. Tests: a proptest of `y ↔ row` with blocks over folds and wrap.
2. `Screen` rows with a top and a height; the renderer places rows by them; clicks by them. The
   uniform path is benchmarked unchanged (the benchmarks are protected; asked first).
3. Scrolling with mixed heights: rows in view by pixels, `scroll-margin`, `recenter`, paging,
   `vscroll` for a block taller than the window.
4. The cursor, the input method, labels, floats and the gutter by row pixels.
5. Blocks in pixels for a transcript's thumbnails (after ADR 0231's step 8).
6. Scaled lines: the atlas's raster size, shaping at a scale, the WrapMap's width per scaled
   line, the goal column by `x`; Org's level 1 at 1.2.
7. Markdown's level-1 headings.
8. Inline images in Org and Markdown, and their commands.

An e2e flow comes with 2, 3, 6 and 8.

### Risks

- **Scrolling:** mixed heights bring off-by-one rows at the window's bottom, a partly shown
  last row, jitter when a tall row enters or leaves, and a block taller than the window. Each
  rule moves from rows to pixels; a proptest of scrolling over random heights keeps point in
  view.
- **Clicks:** `y → row` and `x → cell` on a scaled row; a click on a block opens what it shows
  or moves point to its line.
- **Floats:** the completion popup, the prompt float and labels are placed below or on the
  cursor's row; on a scaled row they take its pixel bottom, so a float can sit off the frame's
  grid.
- **The wrap map:** a scaled line's width differs from the window's; a scale coming or going
  rewraps its line; the preedit on a scaled line shapes at its scale.
- **e2e:** every flow reads rows by index. Uniform rows by default keep them as they are; the
  new flows read tops and heights through the dev socket. Screenshots of scaled text differ by
  font size between machines' scale factors.
- **Speed:** a buffer with no tall row must cost nothing more per frame. A buffer with many
  scaled headings costs the index's O(log n) per row in view.

## PR 1, as built

The plan's six questions were answered as recommended on 2026-12-07.

- **The summary holds no pixels.** A window's WrapMap summary counts rows by kind: rows of
  text, and the blocks' rows (ADR 0250). A prefix's pixels are those counts weighed by the
  window's `RowHeights` while seeking (`wrap_map/heights.rs`). A new font size or scale factor
  then rebuilds no window's rows, and edits, jobs and reports need no metrics. Each later kind
  of height is one more count and one more term: blocks in logical pixels (PR 5), rows at one
  scale (PR 6). (PR 5 reversed the first: blocks are in physical pixels, summed in the summary;
  see "PR 5, as built".) That fits one scale, 1.2 for Org's and Markdown's level 1. A future with many
  distinct scales would need either a count per scale or a stored pixel term.
- **Units:** whole physical pixels, as `CellMetrics` and `PixelGrid` give a cell's height.
  `RowHeights { base }` is passed with each call (at least 1); PR 2 brings it from the frame's
  grid to the `Screen`.
- **The API**, all `pub(crate)`, so the public API does not change: `WrapSnapshot::px_count`,
  `top_of(y)`, `at_px(px) -> (y, offset)` and `height_of(y)`, and the same on a window's `Rows`,
  through the wrap or, with none, row times base. A row's top pixel is its own; a pixel past the
  end is the last row's last. A `y` stays a row as the screen counts them (ADR 0250).
- **The uniform path:** no field in the summary or in a row, so a buffer with no blocks costs
  the one test ADR 0250 already makes, then a multiplication or division. With blocks, a seek
  is O(log n), as `y ↔ row` is.
- **Tests:** a private weight per kind of row lets tests weigh blocks' rows apart from rows of
  text, as production does not yet. A proptest checks every row's top and height, pixels at its
  edges and past the end, against a reference built row by row. It runs over wrap, folds, sets
  of blocks and edits, on rows kept through them and on provisional rows, and the kept rows
  match rows made from scratch. Unit tests cover no blocks, a block's rows, an empty buffer and
  a window's `Rows`.

## PR 2, as built

The plan's eight questions were answered as recommended on 2026-12-07.

- **The cell's height reaches core** through `Editor::set_pixel_grid`, which keeps a cell's
  height in whole physical pixels in the frame's layout, kept through layouts; 1 until the host
  gives it. The host gives it when it tells the editor the frame's size, and when the scale
  factor changes, which can keep the frame's cells and change their pixels. Those are the only
  two places a text system is made: oso has no font configuration and no command that resizes
  the text yet, and whichever comes must give the grid too (`crates/oso/src/text.rs`). The editor's screens
  are placed by `RowHeights::new` of it.
- **The screen's rows:** each `ScreenRow` has a `top` and a `height` in physical pixels, its top
  from the first row's, a `u32` (PR 3's `vscroll` will be an offset on the screen). One pass at
  the end of filling a screen places them: a row of text the heights' text row, a block's row
  their block row, both the base until PR 5 (`window/screen/place.rs`). `Screen::row_at(y)` is the
  row that holds a pixel, by a search over the tops; a row's top pixel is its own.
  `Screen::show_lines` takes the cell's height, for the renderer's samples.
- **The renderer** draws each row of a text pane at its top and height: `Layout::on_row` puts the
  row's cells there whatever its index, for its glyphs, boxes, link and strike lines, and a
  preedit's underlines. What is in the frame's cells, fills, the flash, a server's marks, the
  cursor's box, labels and the gutter, stays there until PR 4; with rows of one height both agree.
  `Layout::rows_px` gives the pixels of a span of a screen's rows, for ADR 0231's step 8 to place
  a block's picture by.
- **Clicks:** `Editor::click_point` takes the pixel down from the text area's top, and still a
  column across (PR 6 decides `x` on a scaled row). The host works the pixel out from the
  pointer and the grid. A click on a block's row puts point at the end of the line above it.
- **The dev socket:** `get-state`'s `text` gives `tops` and `heights`, one for each entry of
  `rows`, a block's entry its first row's top and its rows' heights summed (one row since PR 5);
  and `grid`, the first cell's corner and a cell's size.
- **The uniform path:** a pass of an addition a row in view when a screen is filled, a copy of a
  layout a row drawn, and a search a click. No benchmark changed; main's gated metrics after the
  merge are compared with the run before.
- **Tests:** in core, tops and heights unwrapped and wrapped, with blocks weighed apart from text
  as only tests do, with a preedit's line laid out again and from a top past a block, and a
  proptest of tops as the heights before each row and `row_at` at each row's edges; clicks on a
  row's first and last pixels, on a block's row and below the last row. In the renderer, a row
  placed at its index drawn as before, one placed elsewhere drawn there, and `rows_px`. An e2e
  flow reads tops and heights with a block, clicks in pixels at the edges of rows and of the
  block, from a top past it, and on a wrapped line's second row.

## PR 3, as built

The plan's nine questions were answered on 2026-12-07: the author chose a `vscroll` less than
its unit's pixels, ADR 0250's rule kept for a block that fits, and `C-n` going to the next line
at once.

- **A unit** is a row of text and the block below it, if it is its line's last row: what an
  Emacs image line is here. It is **tall** when it takes more pixels than the window, its rows
  times the base row's. The rules are in `window/vscroll.rs`, `PxRows` over a window's rows and
  their heights; a buffer with no blocks never comes there (`Rows::has_blocks`, O(1)), and
  scrolls by the row rules as before.
- **The view's top** is `scroll.start`, a row of text, and a `vscroll` in pixels into its unit,
  a `Window` field tied to the `scroll.start` it was set at, so that whatever moves the top
  without it drops it. It is non-zero only in a tall unit, and less than its pixels, so that the
  rows after it may show below its end. An edit before the top carries it with the top
  (`follow_change`); a resize that makes the unit fit drops it. Every command makes a pixel the
  window's top should be at, and `PxRows::resolve` makes it a top: in a tall unit exactly there;
  else a unit's top, whole, a block the view would stop in going past when the view moves down
  and to its line when it moves up, as ADR 0250 has it.
- **Counts:** `C-v` and `M-v` page by the window's pixels less two base rows, at least one. `C-u N
  C-v`, `scroll-up-line` and the like count rows as the screen counts them, each its own height.
  Going down, a step whose top would not move is the buffer's end, as the row rules' is: a
  block below the last line that fits the window holds no top and has no row after it.
  The wheel moves by its rows of the base height, and going down stops once the last row's
  bottom is at the window's bottom. `C-l` puts the cursor's row's top a number of base rows
  below the window's top, or its bottom above the window's bottom, snapped toward the row so
  that it shows.
- **The cursor** on the top's row with a `vscroll` into its unit counts as in view, as point
  stays on an Emacs image line scrolled into; its box is not drawn. Elsewhere, following it
  scrolls by the fewest pixels that show its row: `C-n` past a tall block goes to the next line
  at once, which comes in at the window's bottom. A cursor the view leaves goes to the top's row
  above, and below to the last row of text that shows whole.
- **No `scroll-margin`:** oso has none, in rows or in pixels; §4's word for it stays for when
  one comes.
- **The screen's first row** is the first any pixel of which shows, perhaps a block's, and
  `Screen::vscroll` says how many of its pixels are above the window's top. A screen with blocks
  is filled until its rows cover the window's pixels, and rows that end above the top are
  dropped (`window/screen/shown.rs`); `row_at` adds the `vscroll`, so a click counts from the
  window's top. The renderer draws each row at its top less the `vscroll`
  (`Layout::on_screen_row`), and a picture over a block's rows cuts that much more of its top.
- **Until PR 5** every row is the base height, so a `vscroll` is whole rows, and a screen's
  `vscroll` 0: a block taller than the window is paged through a row at a time, from one of its
  rows. The dev socket gives the window's `vscroll` in `scroll`, and the screen's in `text`, from
  the block's entry that shows first.
- **Tests:** in core, the rules over sample rows of mixed heights and a proptest that rows of
  one height scroll as the row rules do and keep the cursor in view; screens from a `vscroll`
  into a block and into a row of text, a preedit's rows, and a proptest that a screen covers
  the window's pixels; the editor's `C-v`, lines, the wheel, `C-l`, following, a click, an edit
  before the top, a resize and another window, with blocks weighed apart from text as only tests
  do. In the renderer, a row and a picture cut at the pane's top. An e2e flow pages through a
  block ten rows taller than the window, wheels and `C-l`s into it, `C-n`s past it and clicks
  below a `vscroll`.

## PR 4, as built

The plan's six questions were answered as recommended on 2026-12-07.

- **One step from cells to pixels.** What is in a window's frame cells, fills, the flash, a
  server's marks, the cursor's box, the other cursors' and labels, keeps its cells: a cell's row
  is a key, the region's row and the index of a screen row. Only the step to pixels changes:
  `Screen::span_px(rows)` gives a span of a screen's rows' top, from the window's top and less
  its `vscroll`, and their pixels to the last's bottom, a row past the last a row of text's
  height below it. The renderer's `Layout::cells_px` takes columns from the grid and rows from
  it. Faded text needs nothing: it colours glyphs, which are on their row since PR 2.
- **Labels** fill their row's pixels, and their keys are drawn at the row's top at the base
  size. **The gutter's** numbers and signs are drawn where the window's screen places each row
  (`PaneRows::Screen`), at the base size, a sign the row's full height; a block's rows show
  none.
- **The input method's place** is worked out after each event, before a frame draws a screen:
  `Window::cursor_px` gives the cursor's row's pixels without one, a seek to its line's first
  row and the screen's, as a line's rows before the cursor's are rows of text, with a preedit
  too. `Editor::cursor_area` and `preedit_layout` take the row's top and height from it, cut to
  the text area. A proptest checks that it is where the screen places the row, over blocks,
  heights, wrap, a `vscroll` and a preedit.
- **Floats at point** (the completion popup and hover) take the row's pixel bottom, or its top
  above it: as many whole cells as fit there, and `FloatRegions::shift`, less than a cell, the
  pixels the float is drawn below its cells. The renderer moves such a pane, its panel, its
  clip and its content, by `PaneRows::Shifted`. On rows of one height the shift is 0 and the
  regions are those of before, which a proptest checks. A float stays a grid of cells inside.
- **A cursor under a `vscroll`:** its row scrolled past gives no box, no place for the input
  method (the OS keeps the last) and no float, as before. A row the window's top cuts, which
  only PR 5 can make, draws the box cut, gives the input method what shows of it, and hangs
  the floats from its pixel bottom.
- **A pane's rows** are `Pane::rows`: `PaneRows::Grid`, `Shifted(px)` or `Screen(&Screen)`. A
  text pane's are always its view's screen's.
- **The dev socket:** `get-state` gives `cursor.px`, the input method's place, and `popup.px`
  and `hover.px`, the floats' panels as drawn, each `[x, y, width, height]`.
- **The uniform path:** two reads of a screen's rows where a rectangle multiplied a row, one
  multiplication for the input method's place, and a division or two for a float at point. Rows
  of one height draw the same rectangles as before. No benchmark changed.
- **Tests:** in core, `span_px` over blocks, past the last row and under a `vscroll`;
  `cursor_px` after a block, under a `vscroll`, cut at the window's top, with a preedit, and the
  proptest; floats off the grid below and above, cut rows, and the proptest of rows of one
  height; the editor's input method's place, popup and hover below a block, with blocks weighed
  apart from text as only tests do. In the renderer, a screen whose rows are 30 px on a grid of
  20: fills, the flash, waves and strikes, the cursor's box, hollow, the others', a label and
  its key, faded text, the gutter's numbers and signs, and a shifted float. An e2e flow reads
  the cursor's and the popup's pixels next to a block, and under a `vscroll`.

## PR 5, as built

The plan's seven questions were answered as recommended on 2026-12-07. PR 5 is two PRs: 5a,
the core, the renderer and the readers, with a transcript's thumbnails still in whole rows, so
nothing changes visibly; and 5b, each thumbnail's block exactly its picture's height.

- **Physical pixels, which reverses PR 1's note.** PR 1 planned blocks in logical pixels,
  weighed by a scale while seeking. They are in physical pixels, as a row of text's base is:
  core has no scale factor to weigh by, a mode that fits a picture fits it in the device's
  pixels (ADR 0231's thumbnails already do), and a frame sums a block's pixels with its rows'
  of text, which are physical. A scale change refits and sets the blocks again, as it does the
  thumbnails; a font change, which changes the base, rebuilds nothing. The summary therefore
  holds pixels after all: the sum of its blocks' heights beside the count of its rows of each
  kind, so that a prefix's pixels are `rows of text × base + blocks' pixels`.
- **A block is one row** of its own height (ADR 0250's amendments): one `y`, one screen row,
  `AtY::Block { row }`. A view row keeps its block's height in a `u16`, its flags packed in a
  byte, so that it stays 8 bytes (a test holds it), and a block is at most 65535 px.
- **A screen with blocks** holds the rows any pixel of which shows, more than the window's cells
  where blocks are short and fewer where they are tall. `Screen::in_view(rows)` gives a reader
  them all then, and at most `rows` of a screen with none, as before. The gutter, the current
  line's band, trailing whitespace, a jump's targets, diagnostics, Org's block bands, the frame's
  cells and the renderer's text, labels, line numbers and signs read through it.
- **What counts rows** of a window: `Window::shown_bytes`, what a frame's highlighting and
  marks read, takes two rows of text more than the window has past its top, which cover its
  pixels whatever its blocks; `realize_view` counts rows of text already, so needs nothing;
  `window::reaches` gave way to `Editor::reaches(window, row)`, the rows any pixel of which a
  window shows by the frame's row heights, which a load's next part asks.
- **Agents and the dev socket:** `{ "block": px }`; the dev socket's `tops` and `heights` give a
  block's row as any other, and `set-blocks` takes `[line, px]`. The agent channel counts a block
  as its height over the base, rounded up, of the window's rows (`FrameLayout::cell_height`).
- **The thumbnails (5a):** a thumbnail's block is the whole rows its picture reaches times the
  cell's height, so it shows as before; its picture is drawn over the block's one row.
- **The thumbnails (5b):** a thumbnail's block is exactly its picture's height as fitted, in
  physical pixels, so no blank band is left under a short picture, and a tall one is scrolled
  into by its `vscroll` as any tall block. `RowPicture` is over one row: it lost `rows` and
  `above`, and a picture whose row the view's top cuts takes the screen's `vscroll` as the part
  of it above. A scale change fits the thumbnails again and sets their blocks anew, as before.
  Tests: the fit's exact heights, down to 1 px; a picture as tall as its row, from its column,
  cut at the pane's edges, and one cut at the view's top by a `vscroll`. The e2e flow checks
  each block's height is its thumbnail's.
- **The uniform path:** a buffer with no blocks takes none of these paths: `in_view` is a
  slice, `shown_bytes` an addition, `reaches` a test of `has_blocks` first. No benchmark changed.
- **Tests:** a block's row as tall as the block through the height index, the screen, `span_px`,
  clicks, the cursor's pixels, scrolling and the proptests, with blocks of any height in place of
  the weights only tests had; the 8-byte row and the 65535 px cap; short blocks that leave room
  for more rows than the window has, `in_view`, `shown_bytes` and `realize_view` over them, and
  `Editor::reaches`; the renderer drawing text past the region's cells' count; the agent
  channel's and the dev socket's `{ "block": px }`. The e2e flows that set blocks set them in
  pixels, three of the grid's rows tall where they were three rows.

## PR 6, as built

The plan's nine questions were answered as recommended on 2026-12-07; the author answered the
visible ones. PR 6 is two PRs: 6a, the core, the renderer and the host's second font, with no
mode turning a scale on, so nothing changes on screen; and 6b, Org's level-1 headings.

- **Which lines (amends §1 and §6):** a display line is scaled when its first buffer line is a
  level-1 heading, read from the heading index (ADR 0237), which counts them in its summary, so
  whether a buffer has any is O(1) and the next from an offset a seek. A folded heading stays
  scaled. The whole display line scales, its prefix and its fold's placeholder too. A mode
  turns it on per buffer (`Editor::set_scaled_lines`, crate-private); every Org buffer does,
  with no setting (6b).
- **Columns (a precision of §3):** a scaled line's row holds `floor(columns × cell width /
  scaled cell width)` of its cells, and wraps at one less, the mark's column aside, as a base
  row does (`floor(columns × cw / scw) - 1`), never below `MIN_COLUMNS - 1`. Cell widths are
  whole pixels, as the grid gives them. A new grid whose widths changed wraps the windows
  again; a new height alone rebuilds nothing.
- **The summary:** a view row's flags byte gains a scaled bit, so a row stays 8 bytes, and the
  summary counts the rows of scaled lines beside the rest, so a prefix's pixels are
  `(rows - scaled) × base + scaled × scaled height + blocks' pixels`. A line whose scale changed
  wraps again from its start; a run of whole lines never holds a scaled one, and provisional
  rows count a scaled line's row at once, as they do a block's. Past a command's budget, while
  any line is scaled, provisional rows start at the start of an edited line whose scale changed,
  and join the old ones only where a line starts before and after the edit, so that no old row
  of a line whose scale changed, or that a fold joined to a heading, is kept.
- **Tall rows:** blocks and scaled lines both make a window's rows tall
  (`Rows::has_tall_rows`): pixel scrolling, the screen's pixel paths and `shown_bytes` take
  them; a buffer with neither keeps the uniform path. A window on a buffer that does not wrap
  holds rows that never wrap while the buffer has scaled lines, as it does with blocks.
- **The screen:** a `ScreenRow` says whether it is `scaled`, its height is a scaled cell's, and
  its columns, origin, lead and mark are in its own cells; `Screen::row_columns(row)` gives the
  cells it holds across the text area.
- **The goal (§3):** a goal taken on a scaled line is `Goal::Scaled(column)`. On a line of the
  other kind a goal lands on the cell under its pixels, `floor(c × cw / scw)` or
  `floor(c × scw / cw)`, as Emacs's `line-move-visual` does; `motion::move_lines` takes the
  two widths, which `Editor::cell_widths` gives. A restart carries the goal as
  `{ "column": c, "scaled": true }`.
- **Clicks (§4):** `Editor::click_point(id, y, x)` takes `x` in physical pixels from the text
  area's left, and the row under `y` finds its cell by its own width.
- **The cursor and floats:** the input method's rectangle is the scaled cell's; a float at
  point starts at the base cell under the cursor's pixels.
- **The line number (amends §4):** the gutter draws a scaled row's number in the base size on
  the row's baseline, not at its top, as the author's Emacs does.
- **The renderer and the host:** the host loads the font a second time at `HEADING_SCALE`
  (1.2) times the scale factor, and gives the renderer both; the renderer shapes and
  rasterizes a scaled row with the second, and the grid it gives carries the scaled cell's
  size. A scaled row's link underline, struck text and preedit underline are as thick as the
  scaled font's lines and on the row's own pixels (6b). The dev socket's `grid` gives it as `scaled`.
- **Org (6b):** an Org buffer turns its level-1 headings' scale on as it opens and off when it
  leaves Org, with no setting; `OrgHeading1` is no longer bold, as the author's face is not
  (an amendment of ADR 0228's bold level 1). The e2e flow `scaled_lines.rs` reads a heading's
  row height, a click on it, a goal across it and the cursor's place through the dev socket.
  A buffer hands its edits' splices to its windows' rows while it wraps or has blocks or
  scaled lines, as those keep rows that do not wrap: an Org buffer's with wrap off, or one
  given blocks by the dev socket's `set-blocks`. Before, such rows missed an edit and the
  next fold's splice read past their end.
- **The uniform path:** a buffer with no scaled line costs the tests that it has none, as with
  blocks. No benchmark changed.
- **Tests:** scaled rows wrap at their width and weigh a scaled row's pixels, kept through
  folds and edits as rows from scratch and a reference made of two uniform wraps say, and
  provisional ones; a window's screen, clicks, the goal across scales and the input method's
  rectangle on a scaled row; a restart's goal.

## PR 7, as built

The plan's questions were answered on 2026-12-08; the author answered the visible ones.

- **Which lines (amends §6, use 2):** Markdown's level-1 headings are read as markdown-mode
  reads them, not from the highlighting, so that they follow each edit as Org's do. A level-1
  heading is a line that starts with `#` and a blank, or a line that starts with other than a
  blank or `-` and whose next line is `=` alone: only that line, not a paragraph over the
  underline. A line in fenced code is none. Three or more backticks or tildes after blanks open
  a block, backticks only if the first word after them holds none; as many or more of the same
  mark, alone, close it. A block that never closes holds no code, as in markdown-mode. A fence
  longer than six counts as six. YAML front matter and HTML blocks are not read.
- **An unclosed fence:** tree-sitter colours the lines after a fence that never closes as
  code, while markdown-mode's rule keeps their headings' scale. It lasts only while a block is
  being typed, until its closing fence.
- **What scales:** the whole display line, the `#` marker too (§2), unlike the author's Emacs,
  which draws the marker at the base size. The `===` line stays at the base size, as Emacs
  draws it.
- **Weights:** headings of levels 1, 5 and 6 are bold, levels 2 to 4 regular, as the author's
  Emacs draws them: levels 2 to 4 at normal weight by its settings, 5 and 6 at markdown-mode's
  default bold. A highlight class, `Highlight::StrongHeading`, has its own face,
  `SyntaxStrongHeading`, in the heading's colours; the highlight query gives it by the marker
  or the underline. A Markdown buffer's rows now read their looks, as Org's and a transcript's
  do; no other Markdown class has one. The weight comes from tree-sitter's parse, which reads CommonMark; the
  scale from the index. They differ only on rare lines: a heading indented by one to three
  blanks, or a paragraph of several lines over `===`.
- **The index:** `MarkdownHeadings`, a sum tree of runs (a level-1 heading's line, a fence's
  line, the gaps between) beside the heading index; a buffer holds one of the two
  (`Headings::Org` or `Headings::Markdown`). Its summary maps each of the nine fence states (out
  of a block, or in one of each mark and length 3 to 6) to the state after the runs, and keeps
  where the block open at the end opened, so whether a heading is in code is a seek, O(log n).
  It counts level-1 headings in code too, so `has_scaled_lines` may be true with none scaled:
  the tall-row paths then cost what they cost with one.
- **Edits:** an edit reads again its lines and the line before them, whose underline it may be.
  The lines whose scale changed outside those that hold its new text are handed to the windows
  in the same edit, each as a splice of its own (`DisplayMap::sync_replaced` returns them), so no frame
  shows an old scale: the line before, the line the edit's end starts, and, where a fence came
  or went, the headings it moved into or out of code. Those are read up to where the fence
  states before and after meet again and, where the block open at the end changed, from where
  it opened. Past 4096 such headings, the rest is one splice.
- **Turning it on:** the hook that gives an Org buffer its look as it opens, reverts or has its
  mode set gives a Markdown buffer its scale, and another mode takes it away. A hover's popup
  and a session's plan never pass through it, so they are not scaled.
- **Cost:** opening a 100 MB Markdown file with one level-1 heading in about 8 KB takes 20 ms
  for the index and 38 ms in all (release build). A crafted 100 MB with two in every 230 bytes,
  900,000 in all, takes 180 ms for the index and 2.2 s in all, most of it the rows that a
  window that does not wrap keeps for each scaled line, as it does for Org's (PR 6).
- **Tests:** the index's lines against a plain reading of markdown-mode's rules, by table and
  by property; through random edits, its runs as a fresh pass gives them, and every line whose
  scale changed either one the edit holds or one it names; a window's rows through edits with
  the named lines' splices, as rows from scratch give them, provisional ones too; a Markdown
  buffer's screen as it opens, after a fence is typed and in another mode; the classes of
  headings by level. The e2e flow `scaled_lines.rs` reads a Markdown file's rows through the
  dev socket.

## PR 8, as built

The plan's questions were answered on 2026-12-08; the author chose the sizes.

- **Sizes (amends §6, use 3):** the 400 logical px cap and `#+attr_org: :width` are replaced by
  the author's Emacs settings: `org-image-actual-width` 500, `markdown-max-image-size`
  `(700 . nil)`, and `org-image-max-width` left at its default.
  - Org: a picture shows 500 logical px wide, its height to scale. A smaller one is enlarged.
    `#+attr_org` is ignored, as it is with a number for `org-image-actual-width`. There is no
    height cap. The `:max-width` Org adds is not applied: Emacs's `:width` takes precedence
    over it.
  - Markdown: a picture shows at its own size, one of its pixels a logical px, at most 700
    logical px wide, never enlarged, with no height cap.
  - The one deviation: both are at most the widest window's text column wide. Emacs cuts a
    picture wider than the window at its edge; oso scales it to the column.
  - A block is at most `MAX_BLOCK_HEIGHT` tall.
  - A transcript's thumbnails keep their fit in physical px (PR 5): a picture's pixel a device
    pixel, never enlarged.
- **Which links:**
  - Org: a bracket link with no description whose target is `file:` or a path starting `/`,
    `./`, `../` or `~/`, and a plain `file:` link. The `::search` part is dropped.
  - Markdown: `![alt](dest)`, its title and `<dest>` forms, outside code spans.
  - The file's extension must be a picture's. A link with a scheme, a `//` or `\\` start or a
    remote `/host:` path is never read.
  - None in Org's src, example or export blocks, in Markdown's fenced code, or in a fold.
  - A line shows its first readable picture only.
- **Paths:** a relative path is read from the buffer's file's directory; with no file, none is
  read. `~/` is read from the home directory; an absolute path, `..` included, as it is. A
  missing file, or one whose size or pixels cannot be read, has no block.
- **Turning it on:** both commands toggle the whole buffer, and are `Person`, as a picture may
  start the view helper. A buffer that may hold secrets refuses, and one that becomes secret
  shows none. An Org buffer past the outline's size limit refuses. A revert keeps them on; a
  change of mode turns them off.
- **Reading:** only lines a window shows ask a picture's size, through the thumbnails' path
  (ADR 0231, step 8), one owner per buffer beside the transcripts'. Lines edited out of view
  are set again from the sizes already read, while the buffer has blocks; with none, only the
  lines in view are read, so turning images on in a large file costs what the view holds. Core
  keeps the edited lines (`image_watch`,
  following edits as the conceals' watch does), and the host sets their blocks before each
  frame. When images go off or the buffer closes, its thumbnails are forgotten, so turning
  them on again reads the files anew.
- **A fix of PR 5 and 6a's kept rows:** an edit that took a buffer's last block or scaled line
  away left a window that does not wrap holding rows it no longer wanted until the next frame;
  a second edit of the same command spliced them and could panic with Org's conceals.
  `commit_views` now drops them at once, an O(1) check per window. A regression test and a
  proptest of a host setting blocks through random edits cover it.
- **Tests:** the scanners by table, positive and negative; the toggle's refusals, folds, code
  blocks, edited lines and modes in oso-core; the sizes and paths in the host. The e2e flow
  `inline_images.rs` checks the blocks' heights, the blue picture drawn exactly 500 logical px
  wide past its `#+attr_org` width, edits, a fold, turning off, and a Markdown picture at its
  own size. The dev socket's `get-state` gives the window's `scale`.

## A picture that fits, as amended

Amended on 2026-12-20, the author's choice. PR 3 kept ADR 0250's rule for a block that fits its
window: it scrolls whole. In a session's transcript that follows its end, a picture then left all at
once. One row more, and a screenshot as tall as the window was gone, with the window nearly empty
under the last lines.

- **In a native session's transcript, the view's top may rest inside any picture's unit,** not only
  in a tall one: `vscroll` is valid there, less than the unit's pixels, and `PxRows::resolve` puts
  the top exactly at the pixel asked for. So a picture leaves by as many pixels as rows come, and the
  wheel, `C-v`, `M-v` and `C-l` move through it as through a tall one.
- **Everywhere else the rule stays:** in an Org file or any other buffer, a block that fits scrolls
  whole, as an Emacs image line does, and so does a heading's taller row, in a transcript too.
- **The cursor** on the label of a picture that goes out of view moves to the line after the picture,
  as from any row the view leaves, so `C-p` back to the label shows the picture whole. Where no line
  after it shows whole, it stays on the label and counts as in view, as in a tall unit.
- **It is the buffer's own,** beside its blocks, so every window that shows the transcript, and a
  preview of it, has it. An edit keeps a view's `vscroll` as it does a tall unit's, and a restart
  does not carry it, as before.
- **Cost:** one test more where a top is made, only in a window whose rows have blocks. Nothing per
  frame.
- **Tests:** rows that come one at a time after a picture that fits move it by one row's pixels each,
  with the newest right above the composer; the wheel goes through it down and up by its rows, and
  `C-p` shows it whole; the same block in a buffer that is no transcript still goes whole; and the
  proptest of every command's top runs with and without the rule.

### Changes to accepted ADRs

- **This ADR's "PR 3, as built":** "ADR 0250's rule kept for a block that fits" and "It is non-zero
  only in a tall unit" hold outside a native session's transcript.
- **ADR 0250, "Motion and scrolling":** "A window's top is never a block's row" and "a block scrolls
  whole" have this exception. A note there points here.

### Alternatives considered

- **Only while the view follows the end:** the first turn of the wheel would jump by what had gone.
- **In every buffer:** Org's pictures would no longer scroll as Emacs's do, which the author chose on
  2026-12-07.

## Consequences

- Org and Markdown can show headings and images as the author's Emacs does, and transcript
  images take only their own height.
- No accepted ADR changes. ADR 0006 already allows rows of other heights. ADR 0035's cell
  grid says how many cells a cluster takes, which holds on every row, counted in a scaled
  row's own cells. ADR 0052's rule, a glyph paints its cells and its row with two bands, holds
  row by row, with a scaled row's cells and bands.
- About eight PRs, each touching layout, scrolling or drawing, after ADR 0231's step 7.

## Alternatives considered

- **Keep level 1 bold and rows uniform** (today): no cost, no larger headings or inline
  images; transcript thumbnails stay over whole blank rows.
- **Taller rows with glyphs at the base size** (padding only): cheaper, no atlas size and no
  column change, but no larger text, which is the point of a heading's height.
- **Pixel heights for blocks only, no scaled lines:** images and thumbnails, no headings;
  half the PRs (1–5, 8).
- **Text scaling per window as the way to larger text:** scales everything, not a heading.
