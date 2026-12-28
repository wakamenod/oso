# Display model

The display model maps buffer positions to what the screen shows. Buffer
content and screen content differ in many ways:

- Folded ranges are hidden.
- Virtual text appears that is not in the file, such as inlay hints.
- Markup is concealed; an org link shows only its description.
- Tabs expand, and long lines may wrap.
- Blocks such as images or diagnostic details sit between lines.

Cursor motion, scrolling, hit testing and rendering all depend on converting
between buffer and display coordinates correctly and quickly. The decision
record is [ADR 0006](adr/0006-display-model.md).

## Transform pipeline

```
Buffer (rope, file content)
  ↓ TabMap      expand tabs to cell columns
  ↓ FoldMap     hide ranges and show a placeholder (" ▼") on a joined display line, and
                conceal ranges inside a line, shown as nothing (Org's markup, ADR 0244);
                inlay hints show text that is in no buffer, in the drawn view alone (ADR 0369)
  ↓ WrapMap     soft wrap at the window width (off by default)
  ↓ BlockMap    insert blocks between rows, each a row of its height in pixels (ADR 0250)
Display rows
```

[ADR 0229](adr/0229-folding.md) moved the FoldMap above the TabMap: the TabMap stays keyed by
buffer offsets and lines, and the `DisplaySnapshot` joins its pieces of lines and the
placeholders into display lines.

Beside them, `LinePrefixes` says how far each line's rows are drawn in, Org's virtual
indentation ([ADR 0237](adr/0237-line-prefixes-org-indent-mode.md)). It maps no coordinates:
a line's first row is drawn after its first prefix and each row it goes on in after its rest
prefix, blank cells no column counts. It is a `SumTree` of runs of lines, headings and block
lines among them, following edits as the other layers do. The WrapMap gives each row the width
left after its prefix, at most half a row, and the `window::Screen`'s rows carry it as a lead
before their first cell, which drawing, the cursor, clicks and the input method read.

The same index says where Org's stars and bullets are drawn as glyphs
([ADR 0240](adr/0240-same-width-glyphs-org-modern.md)): a character in the cells of the one it
stands for, which moves nothing. Only `row_clusters`, the clusters a frame draws, gives them, as
`CellKind::Glyph` with the offset whose face each takes; every other reader of the clusters
sees the buffer's text.

- Each layer converts positions in both directions in O(log n), using
  summarized trees in the style of Zed's `SumTree`. oso implements its own
  `SumTree` in `oso-core`, and the buffer's rope is built on it too
  ([ADR 0022](adr/0022-text-buffer-and-file-loading.md),
  [ADR 0035](adr/0035-sumtree-rope-and-cell-grid.md)).
- Layers update incrementally. An edit invalidates only the affected range:
  the rope reports the chunks an edit replaced (`RopeEdit`), and each layer
  replaces its items for them. The buffer does this on clones and swaps them in
  together ([ADR 0053](adr/0053-edit-core.md)), so the layers never disagree.
- Only visible rows are laid out and rendered.
- The whole pipeline lives in `oso-core`. It has no GPU dependency and is
  unit- and property-tested.

### What exists today

M1-4 built only what the viewer needs (`oso_core::display_map`):

- **TabMap.** A `SumTree` whose items mirror the rope's chunks and share
  their text. Each item's summary holds its line breaks, its bidi controls and
  the column function of its last line, so the column of any offset is found in
  O(log n) plus a scan of one chunk, even on a 10 MB line full of tabs, and
  whether a buffer holds a bidi control in O(1). The tab width is a parameter;
  changing it rebuilds only the TabMap. A chunk read often keeps checkpoints in its
  lines longer than 128 bytes, cluster starts every 128 bytes where a scan can begin
  in the state a scan from the chunk's start has there, so a scan in a long line reads
  at most a stride and a cluster, plus what the segmenter looks back over
  ([ADR 0099](adr/0099-checkpoints-in-long-lines.md)).
- **`DisplayMap` and `DisplaySnapshot`.** The API callers use: offset ↔
  `DisplayPoint` (row, cell column) with a `Bias` for positions inside wide
  clusters, row widths, and the clusters of a row from any column, for
  rendering. A snapshot is O(1) to take and can go to another thread. Word
  motion reads clusters by offset instead, forward and back with no columns, and
  `column_after` gives an offset's column once an earlier one on its line moved,
  from the summaries between, for `TAB` at several cursors
  ([ADR 0101](adr/0101-word-checks-by-offset-and-reading-shared-by-cursors.md)).
- **`DisplayCluster::for_each_run`** says what a cluster puts on the grid. The
  renderer and the text-grid snapshots both draw through it
  ([ADR 0045](adr/0045-text-grid-snapshots.md)).
- **A `DisplayPoint`'s row is a logical line**, a buffer line or, with folds, a display line
  (below), and its column a cell column in it. Soft wrap does not change that: what a window
  shows is in **view rows**, rows on the screen, which the window's WrapMap
  gives ([ADR 0100](adr/0100-soft-wrap.md)). Unwrapped, a logical line is
  one view row. What wants a buffer line and its column, as Emacs's `line-number-at-pos` and
  `current-column` give them, reads `DisplaySnapshot::buffer_point` and
  `buffer_point_to_offset`, or the rope's lines, never a `DisplayPoint`'s row
  ([ADR 0229](adr/0229-folding.md)).
- **Invalid bytes.** The TabMap holds the buffer's invalid-byte table
  (`oso_core::decode::InvalidBytes`), its only copy: the buffer reads it
  from the display map. The U+FFFD of an invalid byte is a
  display cluster of its own, `\xNN` in 4 cells, even where a grapheme
  cluster would join it to a neighbor
  ([ADR 0040](adr/0040-buffers-loading-motion-and-scrolling.md)).
- **Cursor stops** are display clusters (`oso_core::motion`), so motion,
  hit testing and drawing agree on every cluster. An edit can move those
  boundaries, for example a combining mark joining the letter before it, so the
  cursors and marks in the chunks an edit rebuilt are clipped to a cluster start
  after it ([ADR 0053](adr/0053-edit-core.md), [ADR 0091](adr/0091-multiple-cursor-keys-and-m-y.md)).
  Clipping no others is sound because **a display cluster depends only on the text of
  its rope chunk and where that chunk starts**: the rope rebuilds the chunks around an
  edit out to grapheme boundaries, and the clusters of every other chunk stay as they
  were. The FoldMap must keep this, or say what an edit changed beyond its
  chunks.
- **FoldMap** ([ADR 0229](adr/0229-folding.md)): a buffer's folds, in its `DisplayMap`, a
  `SumTree` of gaps and the outermost folds, each holding the folds inside it, kept in step with
  each edit as an Emacs overlay that grows at neither end: text inserted inside a fold is
  hidden, at either end it shows, and a fold whose text is all deleted is gone.
  `DisplayMap::fold(range, placeholder)` hides a range and keeps the folds inside it;
  `unfold` shows the outermost folds it meets and leaves those inside them folded; `folds_in`
  and `is_folded` go with them. With folds, a `DisplayPoint`'s row is a **display line**: a
  buffer line with each run of hidden text that starts on it, and the rest of the line the run
  ends on, joined to it, the run shown as its placeholder's `CellKind::Placeholder` clusters.
  Columns count the placeholder's cells, and a tab after it goes to the next stop of the display
  column, as in Emacs. Without folds, a display line is a buffer line. `Editor::fold` and
  `unfold` change a buffer's folds and take every window on it to them in the same call; a
  fold changes no byte and not the buffer's revision, which syntax and servers key on, but
  `DisplaySnapshot::fold_revision`, which the renderer's row cache keys on too. The renderer
  draws placeholder clusters in `Face::FoldPlaceholder`, with no highlight or style of the
  buffer's.
- **Conceals** ([ADR 0244](adr/0244-org-concealment.md)): ranges inside one buffer line that
  show nothing, in the buffer's `DisplayMap` beside its folds, a `SumTree` of gaps and
  conceals. The fold layer reads them as runs with no placeholder: they join no lines, and a
  tab after one goes to the next stop of the display column, as after a fold. They are no
  folds to the rest: `fold`, `unfold`, `folds_in`, `is_folded` and `hidden_run` see none, and
  copy, search and every reader of the text see it as typed. A mode derives them from the
  text: `Editor::conceal` sets a span of lines' conceals anew and takes the windows along as a
  fold does; an edit drops those whose text it changes, text inserted at a conceal's edge
  showing. While a mode conceals, the map also notes what to read again after each command:
  the ranges edits made, the section around a block's line or a heading that came or went, and
  the lines shown as typed for the cursors. A change counts in the snapshot's
  `conceal_revision`, for which a renderer reads its rows again and shapes only those whose
  text to show changed.
- **Inlay hints** ([ADR 0369](adr/0369-inlay-hints.md)): text shown at an offset that is not in
  the buffer, in its `DisplayMap` beside the folds, a `SumTree` of hints by anchor. The fold layer
  reads one as a run that hides nothing, shown as `CellKind::Hint` clusters. A buffer has two
  views: `Buffer::display()` has no hints, and motion, search, copying and all that reads text use
  it; `Buffer::drawn()` has them, for what draws, wraps, scrolls or takes a click. A line has the
  same number in both. An edit moves the hints after it and drops those in the text it replaced.
  What a window's rows are read with must be the drawn view, which a debug build checks. The host
  sets them from a language server's answers (`app/servers/hints.rs`). A line that holds a cursor
  keeps its hints and shows none (`editor/hints.rs`), settled as each command ends. There is no
  InlayMap below the TabMap.
- The WrapMap goes above the FoldMap, in the window, since its rows depend on the window's width
  ([ADR 0100](adr/0100-soft-wrap.md)). The blocks are the buffer's, their rows each window's
  ([ADR 0250](adr/0250-the-blockmap.md), below).
- **Blocks** ([ADR 0250](adr/0250-the-blockmap.md)): a row below a buffer line that holds no
  text, as a picture's room, its height in physical pixels ([ADR 0246](adr/0246-variable-row-heights.md),
  PR 5). They are the buffer's, in its `DisplayMap`, a `SumTree` of blocks
  by the anchor each has at its line's end, the line break's offset or the buffer's end, following
  each edit: text inserted at an anchor goes before it, and an edit that deletes the line break
  drops the block. `Editor::set_blocks` puts a span of lines' blocks anew and takes the windows
  along as a fold does. Their rows are each window's, in its WrapMap's tree: a line's last row
  carries its block's height, and the summary counts the blocks and sums their pixels, so a `y`,
  a row as the screen counts them, a block one, and a view row convert both ways in O(log n). A window on a buffer that does not wrap holds
  rows that never wrap while the buffer has blocks. A fold that hides a block's line break hides
  the block. No offset is in a block's row, so no cursor and no window's top is: a top that would
  fall in one goes past the block going down and to its line going up.

## Cell grid

Layout uses a monospace cell grid. A half-width grapheme takes one cell and a
full-width grapheme takes two (Unicode East Asian Width). The x position of a
cell is `column × cell_width`, so hit testing and cursor motion need no
shaping. Shaping and rasterization are still used for drawing (emoji, CJK,
ligatures) through the OS-native backend. Proportional fonts are not
supported.

The rules in detail ([ADR 0035](adr/0035-sumtree-rope-and-cell-grid.md)):

- A grapheme cluster takes 1 or 2 cells, unless it goes past the limits below.
- ASCII, kana, CJK ideographs and punctuation and full-width forms are read
  without the grapheme segmenter where the next character is one of them too:
  UAX #29 always breaks between two such characters (GB999), so the clusters are
  the same.
  Emoji sequences take 2.
- Ambiguous-width characters take 1 cell, but the enclosed numbers and letters U+2460 to U+24FF and
  U+2776 to U+277F (`①`, `⑴`, `Ⓐ`, `❶`) take 2
  ([ADR 0345](adr/0345-enclosed-numbers-and-letters-take-two-cells.md)).
- Bidi controls and invisible characters (ZWSP, ZWNJ, tag characters,
  U+2028) are boxed code points such as `U+202E`, one cell per label
  character. One that would extend a cluster is split out, except inside
  emoji sequences and after non-ASCII text.
- Every other cluster takes at least 1 cell, so a lone combining mark stays
  visible.
- A display cluster holds at most 8 marks after its first character and 16
  characters. Each character past that, to the end of the grapheme cluster, is
  a boxed code point, but ASCII, which stays text. A new chunk starts the limits
  over ([ADR 0054](adr/0054-limits-on-a-display-cluster.md)). Past the renderer's
  budget of characters per column, a cluster of several characters shows its first one
  in a box ([ADR 0068](adr/0068-cut-clusters-short-pieces-the-cursor-box-and-lines-by-direction.md)).
- Control characters are shown as escapes, as in Emacs: `^@` to `^_`, `^?`
  (2 cells) and `\200` to `\237` (4 cells). A lone `\r` is shown as `^M`.
- An invalid byte of the file is shown as `\xNN` in 4 cells, in the escape
  color, so it is not mistaken for text that reads `\x41`.
- A tab advances to the next tab stop. `\n` and `\r\n` end the row. With whitespace
  shown, a tab's first cell carries a dim `»`, a full-width space a `□` and the other
  non-ASCII spaces a `·`, as labels in the whitespace face that only drawing sees. Whether
  a row carries them is an argument to `row_clusters`, never set for `text_clusters`
  ([ADR 0097](adr/0097-visual-aids.md)).
- Text that is no buffer's, such as a header's, is one row: there a tab and a line
  break are escapes as well (`display_map::text_clusters`).
- Cells stay in the logical order of the text, left to right, in every script, and no
  character is shown as its mirrored form. oso has no right-to-left display
  ([ADR 0066](adr/0066-text-stays-in-logical-order.md)).

A font style, bold or italic, changes no cell: columns come from the display model, whatever
font draws them ([ADR 0165](adr/0165-native-claude-sessions-the-route.md), "The look: styles").

A glyph paints only the cells of its cluster and only its row. When the shaper
draws several clusters as one ligature, its glyph paints the cells of all of
them. Above the row it also keeps the part of a row that lies below the
baseline, in pixels, because accents on capitals reach there and letters can
differ only there. Below the row it keeps half that, where marks under a
descender end. Anything further out is cut, including the sides of a fallback
font's letter wider than its cells
([ADR 0052](adr/0052-glyphs-stay-in-their-cells.md)). These bands stop at a pane's
edges, but for the band above the frame's top row
([ADR 0061](adr/0061-panes-clipping-and-layers.md)) and above each window's status row, its
header or its modeline, and the echo row
([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md),
[ADR 0300](adr/0300-a-pane-header-in-place-of-the-modeline.md)). A pane with a line along an
edge, as a composer's is, keeps none past it, and its text is cut to inside it
([ADR 0170](adr/0170-docked-windows-under-a-sessions-transcript.md)).

## Row heights

Rows have uniform height by default. The architecture supports rows of
different heights from the start (inline images, larger headings, multi-row
blocks) by keeping a height index in the tree of a window's rows, which counts the blocks and
their pixels (ADR 0250), so `y → row` stays
O(log n). This is cheaper than retrofitting variable heights later.
An Org level-1 heading is drawn 1.2 times larger, at normal weight
([ADR 0228](adr/0228-org-mode-showing-org-files-and-tangling.md), amended by ADR 0246's PR 6).
Inline images in Org and Markdown (ADR 0246, PR 8) are blocks: core finds the links and
keeps the lines edits touched, and the host sets their blocks before each frame from the
pictures' sizes, read through the thumbnails' path (ADR 0231) only for lines in view.
[ADR 0246](adr/0246-variable-row-heights.md) decides how they are built: blocks with a
height in pixels and lines drawn at a scale, one height index for both, and what scrolling,
clicks and floats then count in. The index is built (its PR 1): the summary counts rows by
kind and sums the blocks' pixels (its PR 5), and `wrap_map/heights.rs` weighs rows of text by a
window's base row height while seeking, so `y ↔ px` is O(log n), and O(1) for a buffer with no
blocks. A frame's `Screen` gives each row a
pixel top and height (its PR 2), which the renderer draws a text pane's rows at and a click
finds its row by. A window whose rows have blocks scrolls by pixels (its PR 3,
`window/vscroll.rs`): its top is a row of text and a `vscroll` into a block taller than the
window, or than its rows above a composer's float ([ADR 0308](adr/0308-the-composer-floats-over-the-transcript.md)), or
into any block of a native session's transcript (`PastBlocks`), and a
screen starts at the first row any pixel of which shows. What is in a window's
frame cells, fills, marks, the cursor's box and labels, and its gutter, take their rows' pixels
from the screen, the input method's place and the floats at point the cursor's row's
(its PR 4, `Screen::span_px`, `Window::cursor_px`, `FloatRegions::shift`). A block's row is as
tall as the block (its PR 5), so a screen with blocks may hold more rows than its window has
cells, or fewer: what reads it by its region's rows takes them from `Screen::in_view`.
A line can be drawn at a scale (its PR 6): the heading index says which (a display line whose
first buffer line is a level-1 heading, while a mode turns it on; Markdown's come from an index
of its own, which also reads the fences, and an edit that moves a heading into or out of code
hands the windows that heading's line in the same edit, PR 7), a view row of such a line
carries a flag the summary counts, and its rows are a scaled cell tall and wrap at
`floor(columns × cell width / scaled cell width)` of its own cells. Its columns count those
cells; `C-n` and `C-p` carry a goal across lines of the two kinds by its pixels
(`Goal::Scaled`), a click finds its cell by the pixel across, and the renderer shapes its rows
with a second text system at the scale. The writer of a generated text can name its titles, which
are scaled the same way: a git status's sections are
([ADR 0354](adr/0354-strength-weight-and-size-of-osos-own-text.md), `DisplayMap::set_titles`). Blocks and scaled lines are a window's tall rows: what
pixel scrolling and the screen's pixel paths take, `Rows::has_tall_rows`, is false for a
buffer with neither.

## Soft wrap and motion

Soft wrap is off by default and can be enabled per mode (for example Markdown
or org) or toggled per buffer. `C-n` and `C-p` move by logical lines.
A native session's transcript, its composer and its `*result: NAME*` wrap from when they are
made ([ADR 0165](adr/0165-native-claude-sessions-the-route.md)). In the transcript alone, the
rows a line goes on in are indented under the line's text, as `wrap_map/indent.rs` says: the
indent takes of the wrap's width. It wraps from 15 columns. That indent is the rows' rest
prefix, as an Org line's under `org-indent-mode` is
([ADR 0237](adr/0237-line-prefixes-org-indent-mode.md)).
[ADR 0100](adr/0100-soft-wrap.md) designs it:

- `toggle-truncate-lines` (`C-x x t`) turns it on for a buffer, with Emacs's argument. Each window wraps at its own width, less a column for the `↩` that
  marks a row that continues; below 10 columns nothing wraps, nor a transcript below 15.
- Rows break after spaces, between CJK clusters, and with basic kinsoku, only
  between display clusters. One space at a break may take the mark's column.
- The WrapMap is the window's: a `SumTree` of breaks in bounded items. Motion,
  kills and `TAB` read `DisplayPoint`s as before; what draws and scrolls reads
  view rows. A window's top is an offset, and the window shows from the start
  of the view row that holds it ([ADR 0103](adr/0103-soft-wrap-in-a-window.md)).
- An edit rewraps near itself, within a budget, on clones committed with the
  buffer ([ADR 0053](adr/0053-edit-core.md)). A width change, a load, a large
  edit or a stale tail wraps on a worker. Until it reports, the rows near the
  view are wrapped at once from an anchor, within what the command left of its
  budget, and the rest count one row a logical line. Text that comes with no
  command, as a transcript's rows or a message, is wrapped so in every tiled
  window that shows it, whether or not the window follows it.
- What a frame draws is a `window::Screen`, built once a frame: the rows in view,
  each part of a logical line from where it starts to where the next row starts.
  A row that continues draws its text, and its indent if it has one, in the wrap's width and `↩`
  in the column after, where one space may hang; a provisional line, or a row wider than that,
  draws to the edge with no `↩`. A row the window's edge cuts ends in `›` over its last cell, and
  in a window moved sideways a row whose text is all to the left starts with `‹`. A range
  past a break fills to the row's text width. A preedit's line is laid out again
  with it in, as if inserted, and the view follows its caret
  ([ADR 0104](adr/0104-soft-wrap-drawn-in-view-rows.md)).
- A review comment's draft prompt wraps as a tiled window does, and its answer takes as many
  rows as its wrap makes, up to 10 ([ADR 0122](adr/0122-agent-review.md)). No other prompt
  wraps.

## Decorations

Decorations are positional ranges grouped into **layers**. Each producer owns
one layer:

| Layer owner | Examples | Notes |
|---|---|---|
| Syntax | tree-sitter highlights | computed in the background, swapped atomically; a map of runs that follows edits until the next report, coloured after shaping ([ADR 0111](adr/0111-tree-sitter-highlighting.md)) |
| Search | isearch matches | built in M2-20 as rectangles of the view's cells, worked out each frame ([ADR 0082](adr/0082-isearch.md)) |
| Diagnostics | LSP errors and warnings | each buffer's set from its language server, sorted by start, following each edit in place until the next report; drawn as rectangles of the view's cells worked out each frame: a wavy line in the severity's colour, faded or struck text, and a sign column in the gutter ([ADR 0138](adr/0138-language-servers.md)) |
| Modes | dired file lines, git sections and hunks | carry typed data; a directory listing keeps what each line names in the host, beside the buffer, never in its text ([ADR 0134](adr/0134-a-directory-editor.md)), as a git status does ([ADR 0127](adr/0127-source-control-and-github.md)) |
| Selections | regions of every cursor | built in M2-13 as rectangles of the frame's cells, not as a layer ([ADR 0071](adr/0071-mark-and-region.md)) |

- Anchors shift with edits, so decorations stay attached to the right text.
- Decorations do **not** travel with text on copy and yank. This differs from
  Emacs text properties and is deliberate: it keeps async highlighting simple.
- A semantic decoration can carry arbitrary typed data and a **keymap at
  point**. The git status buffer does without one: its mode's keymap sends the
  cursors' lines, and the host's table says what each line is
  ([ADR 0127](adr/0127-source-control-and-github.md)).
- Concealment (Org's markup, a link's brackets and target) goes in the fold layer as conceals
  (ADR 0244). In Org, what is concealed shows as typed on every line that holds a cursor, and a
  link's target shows in the echo area while point is on it
  ([ADR 0228](adr/0228-org-mode-showing-org-files-and-tangling.md)).
- A same-width replacement draws another character in a cell and changes no layout, as Org's
  level bullets, list bullets and table rules do (ADR 0228). It covers only the cells of its
  own text, so it needs no InlayMap, and copy yields the text.

## Windows, frames and floating windows

- A frame holds a tree of split windows: runs of windows side by side or stacked, each child
  with a weight that the layout turns into whole cells
  ([ADR 0112](adr/0112-window-splits.md)). Tabs (tab-bar style) hold separate window trees.
- A docked window is a window the tree does not hold: it is laid out inside the tiled window
  that shows its host buffer, from rows that window gives up at its bottom, under its text,
  with the host's header above it all (or above the host's modeline under
  `[ui] window_line = "modeline"`, ADR 0300), as a native session's composer is under its
  transcript
  ([ADR 0170](adr/0170-docked-windows-under-a-sessions-transcript.md)). It takes as many rows as its
  text wraps to, but a permission card a row a line: its host breaks its rows at its width, and it
  never wraps ([ADR 0180](adr/0180-a-permission-card-that-stands-out-and-is-read-as-it-is.md)). A
  composer is not carved: it floats over its host's last text rows, a cell in from each side,
  with an edge row above and below its text, while the host keeps 4 rows above it; a host too
  short for that hides it, and the person may hide it too, which leaves a pill while it holds a
  draft ([ADR 0308](adr/0308-the-composer-floats-over-the-transcript.md)). A host may have a
  footer, a row that holds no text, under the composer's text inside its float, or under the docks
  while it does not float. While something goes with its draft, the float has one more such row above
  the footer, where the host has two rows to spare
  ([ADR 0373](adr/0373-references-in-a-composers-message.md)). A
  request's line is a row a line too and gives up none. It lies over its host's text as well, right
  above the composer's float and as wide as that text, and what counts the rows the float covers counts
  the line's; a host too short for the float and the whole line hides the float and has the line carved
  ([ADR 0182](adr/0182-a-native-sessions-requests-in-its-conversation.md),
  [ADR 0353](adr/0353-one-form-for-what-waits-for-the-person.md)). A call's questions are
  answered in no dock: `C-c C-j` opens a buffer float for them, placed on the host's window as a
  prompt is ([ADR 0310](adr/0310-all-of-a-calls-questions-in-one-float.md)).
- Each window has its own selection set, so the same buffer in two windows can
  be edited at different places.
- Two windows can be a pair that scrolls together, as a review's two sides do: one run of two
  in the tree, split, resized and deleted as one, whose buffer lines line up by a
  `window::RowMap` their owner gives ([ADR 0122](adr/0122-agent-review.md), step 10). After
  each command (not while a prompt is open) and each turn of the wheel, the other window goes
  to the aligned line, but never while either shows a buffer that may hold secrets. A review's
  two panes line up by filler rows, which the cursor of the selected pane skips after each
  command (step 11).
- Floating windows are positioned freely above the tree. They show the
  minibuffer. A server's description at point is a float with no window, showing a buffer
  of its own; menus and the completion popup at point are floats with no window. Their
  placement is decided per feature, a float at point's by `frame::at_point`.
- `oso_core::frame` lays out a frame in whole cells: each window's status row
  (`WindowRegions::header`, its first row by default, its last under the modeline layout, ADR
  0300) and text area, and the echo area, none under toasts (ADR 0301). `frame::float_regions` places a float in its anchor, outside the
  layout: `Editor::float_anchor` gives an ask
  and a view the editing area, the tiled area less the browser area, beside the Spaces pane, or all of it,
  and an ask then the tiled area, whichever has room first ([ADR 0315](adr/0315-where-floats-appear-and-how-they-are-answered.md));
  a request such as a call's questions' float
  ([ADR 0310](adr/0310-all-of-a-calls-questions-in-one-float.md)) has the gutter and text of the
  window it is about where that has room. A prompt's
  float is centred across it with its top on the completion float's top row, and its window
  goes after the tiled ones and is the selected one while it is open
  ([ADR 0072](adr/0072-floating-windows-the-minibuffer-and-questions.md),
  [ADR 0075](adr/0075-a-float-as-a-panel-attached-to-the-top-edge.md),
  [ADR 0241](adr/0241-the-prompt-float-opens-where-completion-does.md)); `frame::at_point` places
  one at a cell of a window's text area, below its row or above it, as a server's description
  is ([ADR 0138](adr/0138-language-servers.md)). Its panel, field and key
  chips are rounded boxes the renderer draws in pixels around those cells. `Editor` holds the layout,
  and a window's `ViewSize` is its text area, so scrolling and the cursor stop above
  the reserved rows ([ADR 0057](adr/0057-frame-layout.md)).
- `Editor::status_into` says what a window's status row and the echo area read, and the app
  draws those as spans, as a header or a modeline ([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)).
- `frame::PixelGrid` maps cells to physical pixels. The renderer draws a list of
  panes, each in its region, apart from the band above the frame's top row and above each
  status row and the echo row ([ADR 0061](adr/0061-panes-clipping-and-layers.md),
  [ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)), and `Editor::cursor_area` gives
  the input method the cursor's rectangle.
- An input method's preedit is no buffer's and needs no InlayMap: `Editor` holds it, and
  `display_map::row_clusters` splices it into the cursor's row, moving what follows by its
  cells. The renderer and the text-grid snapshots both read that row through it, a wrapped
  line laid out again with the preedit in it (ADR 0104), and
  `motion::cursor_box` places the cursor box on the preedit's caret or after it
  ([ADR 0069](adr/0069-macos-input-method.md)).

## Terminal views

A terminal view renders a cell grid directly, not a rope
([ADR 0120](adr/0120-the-terminal.md)). The terminal's own thread owns the engine
and publishes a snapshot: the visible rows' cells, the cursor, which rows changed,
and the search's matches on those rows. At most one snapshot is in flight, so bulk
output costs the UI one snapshot per frame.

- Each cell is drawn at the column the grid placed it in; widths are not measured
  again, and cells are drawn in grid order. Only rows marked changed are shaped,
  through the shaped-row cache text views use.
- Colors come from the theme's 16 `terminal-color-N` faces; 256-color and true color
  cells are drawn as given.
- The preedit is drawn over the cells from the terminal's cursor on, without pushing them,
  and the candidate window placed at its cell even while the program hides the cursor.
- A row is shaped in pieces of one style, each cluster placed at its cell. A cell with a
  right-to-left character, or a control or invisible one, is shaped alone, and controls and
  invisible characters are boxed, so nothing reorders or joins across cells; a cell keeps the
  character budget text views have. The cursor is not drawn while the view is scrolled back.
- The mouse's selection marks its cells `GridStyle::SELECTED`, drawn in the region face's
  colours. Only the rows whose marks changed get a new count, and so are shaped again.
- Shaped rows are kept by the row's place and a count of its changes: rows the program
  rewrites with the same text are not shaped again, but a scroll shapes every row it moved.
- In split windows the PTY takes the size of the window that last selected the
  terminal; others draw the same grid, clipped or padded. The floating terminal
  takes its float's size.
- `C-s` searches on the terminal's thread and scrolls the view back to the match.
  Copy mode (`C-c C-j`) shows a frozen read-only buffer at the same place, drawn as
  a text view with the cells' look, its rows broken at the terminal's column
  ([ADR 0268](adr/0268-terminal-copy-mode-in-the-float-and-with-the-terminals-look.md)).
- Kitty images are textures placed on cells.
