# 0199. The review's diff, aligned and marked

- Status: Accepted (the author, 2026-11-29, through the coordinator); steps 1 and 2 built, step 3
  tried and set aside for [ADR 0201](0201-a-reviews-two-panes-show-whole-files.md)
- Date: 2026-11-29

## Context

A review ([ADR 0122](0122-agent-review.md)) shows a diff as one stream or as two panes, the old
side and the new side in a pair of windows that scroll together, lined up by filler rows. The
author finds the before and after hard to compare: what on the left goes with what on the right,
and which lines were added, cannot be seen at a glance. They asked for something like ediff,
not a copy of it, and for what Zed and Orca do well.

What oso showed, from its code:

- **The panes rarely sat side by side.** They went across at 160 columns, and the review layout
  ([ADR 0160](0160-the-review-layout.md)) gives the review three fifths of the frame, so a frame
  needed about 270 columns; below, the panes were stacked, one above the other.
- **No file's line numbers.** Only a hunk's header (`@@ -2,2 +2,3 @@`) said them. Line numbers on
  numbered the review buffer's own lines.
- **A changed line looked like an added one.** A removed line was red and an added one green,
  whether or not the other side had a line beside it; only the `-` and `+` told them apart. The
  filler row across from a line only one side has was a faint band.
- **Lines were paired in order** within a hunk, for refinement and for the rows.
- **Nothing marked the hunk the person was on.**

What others do (researched 2026-11-29 from their documentation; no GPL code was read):

- **Zed:** split by default since 0.224, unified below `minimum_split_diff_width` (100 columns);
  spacers on the shorter side drawn as a faint checkerboard, which the cursor skips; word diff on
  by default; unchanged lines folded with two of context.
- **Orca** (stablyai/orca): Monaco's diff editor, side by side or inline, with an overview ruler;
  `n` and `p` move by hunk.
- **VS Code:** inline below 900 pixels; padding lines the sides up; a whole line's band and a
  stronger band on its changed characters; a diagonal fill; an overview ruler.
- **JetBrains:** curved bands in the divider join the ranges that correspond, panes unpadded by
  default; added green, **changed blue**, deleted grey.
- **GitHub:** split or unified, a line-number column for each side.
- **delta:** pairs a removed and an added line only when they are near (`max-line-distance`
  0.6), and a one-sided hunk takes the whole width (`side-by-side = hunk`).
- **ediff:** the current difference in strong faces, the others in alternating faint ones; fine
  differences by words; `n` and `p` move between them.

## Decision

The author chose on 2026-11-29, through the coordinator, from three plans: aligned panes with
marks (plan A), a better unified stream, or Zed's diff inside the source (left for later: it
needs the BlockMap the display model does not have yet).

### Side by side from about 104 columns (Q2)

Two panes go side by side from an area of **104 columns** and are stacked, or the review goes
unified when automatic, **below 96**: two panes of about 50 columns each, so that they sit side
by side in the review layout's three fifths of a laptop's frame. Between the two the area keeps
what it shows, as before. The 160 and 150 of ADR 0122, Q6 and Q-E, are replaced.

### The files' line numbers (Q6)

A review buffer's gutter shows **the files' line numbers**, whether line numbers are on or not:

- the unified stream two columns, the old side's then the new side's, each blank on a row that
  has no line of that side (GitHub's unified view);
- a pane its own side's;
- each as wide as the largest number the review shows, at least three digits, so that it does not
  change from file to file; both panes as wide as the larger of the two, so that their text starts
  in the same column.

### Changed, added and removed lines (Q3)

- A changed line is one **paired** with a line of the other side: its row takes the **changed**
  band, `diff.changed` (blue or yellow, chosen from screenshots of both), in both panes and in the
  unified stream. Its refined words keep their sides' bands, red and green, over it.
- A line only one side has keeps the added (green) or removed (red) band.
- Across from such a line, a pane's filler row is **shaded** (`░`, Zed's checkerboard) in a faint
  ink over its band, `diff.filler`, so that it reads as "nothing here", never as text. The shade
  starts at the row's second cell, where a line's text starts after its sign, and past a jump's
  labels on the row: a cursor on a filler row, the other pane's hollow one too, and a jump's label
  on its start are in its first cells, and the shade is drawn as labels are, over everything. A
  filler row that shows text, were the rows ever to miss the text, is not shaded.
- A hunk accepted or viewed has none of these bands ([ADR 0122](0122-agent-review.md), step 5, Q-F,
  as amended; the author, 2026-12-20).
- Pairing is decided in one place (`review/refine.rs`), which refinement and both views ask, so
  that a changed band and refined words are always on the same lines.

Pairing stayed in order in step 1. Step 2 pairs lines by how alike they are, as delta does, so
that a changed line is beside the line it came from (see "Step 2, as built").

### The current hunk (Q5, Q7), step 3

Set aside: see "Step 3, tried and set aside" below and [ADR 0201](0201-a-reviews-two-panes-show-whole-files.md).

### Public items (step 1)

The author approved these on 2026-11-29, through the coordinator:

- `oso_core::review::RowKind::Lines` gains `paired: bool`.
- `oso_core::review::Rows::most_number(&self) -> u32`: the largest file line number the rows
  show, of either side, in O(1), counted as sections are built.
- `oso_core::review::Row::number_on(&self, side: Side) -> Option<u32>`: the number of the line of
  `side` a row shows.
- `oso_core::editor::ReviewCells::changed`: the cells of the paired lines' rows; `added` and
  `removed` now hold the lines only one side has.
- `oso_render::Face::DiffChanged`, `diff.changed`.

The shade is drawn over the filler rows' cells as a jump's labels are: the tip crate lists a label
of `░` a row, and the renderer's labels, which drew printable ASCII only, draw that one character
too. Nothing new is public in `oso-render` for it.

### Steps

1. The width, the files' line numbers, the changed band and the shaded fillers.
2. Pairing by likeness (the tip crate only).
3. The column between the panes and the current hunk: tried and set aside (below).

## Changes to accepted ADRs

- [ADR 0122](0122-agent-review.md), "The views" (Q6, Q7) and step 11's Q-E: side by side from 104
  columns and unified or stacked below 96, not 160 and 150; each pane is then about 50 columns,
  not 80. A review buffer's gutter shows the files' line numbers. Paired lines take a band of
  their own, and filler rows a shade. Faces: `diff.changed` joins the theme table.
- [ADR 0160](0160-the-review-layout.md), "Consequences": the panes sit side by side in the
  layout from a frame of about 175 columns, not 270.

## Consequences

- On a laptop's frame the review layout shows the panes side by side; each pane's text is about
  45 columns once its gutter is taken, so long lines are cut at the window's edge, as any window's
  are.
- The unified stream is 8 columns narrower for its numbers.
- In the light theme every review band is pale, to keep text at 7:1, so a blue changed band
  is close to the headers' band; the test of how far apart the bands are holds the headers and
  the cards to a lower floor than the lines' bands.
- A frame still looks only at the rows in view: the numbers and the bands cost one lookup a row.
- A gutter that changes width within a command lays the frame out at once, as before; that
  layout no longer drops a review's panes or files pane no window shows, which waits for the
  command's end as ADR 0122 says, or, for a switch the host makes between commands, as the width's
  judge does, the next command's end.

## Alternatives considered

- **Unified first, with both numbers and paired lines next to each other** (plan B): reads well
  when narrow, but it is not the left and right the author asked for. Its numbers are taken.
- **The diff inside the source** (plan C, Zed's): a real buffer to edit in, but it needs the
  BlockMap, a new display layer.
- **Hiding or narrowing the layout's slot while the panes show** (Q2 (a)), or **one-sided hunks
  at full width** (Q2 (c), delta's): the first changes the layout under the person, the second
  breaks the rows' alignment the panes are built on.
- **Keeping red and green for changed lines** (Q3 (b)): a changed line and an added one would
  look alike until step 3's marks, and the marks are one cell.
- **Diagonal hatching** (Q4 (a)): louder than the shade, as `╱` reads as a character; **the faint
  band alone** (Q4 (c)): what the author found hard to see.

## Step 2, as built

The coordinator asked for it on 2026-11-29; it adds no public item.

- **Pairing by likeness** (`review/refine/likeness.rs`): two lines are alike by the words they
  share, weighted by their bytes: twice the bytes of the words both have, over both lines' word
  bytes. Punctuation and white space count for nothing, and lines with no word are alike only
  when the same, white space left out. Lines pair when at least 0.4 alike, delta's
  `max-line-distance` of 0.6, and the pairs are the ones, in order on both sides, whose likeness
  adds up the most, found over a table of at most 100 × 100 cells.
- **Measured on the screenshots' sample:** `fn debug_dump(&self) {` and
  `pub fn total(&self) -> u64 {` are 0.36 alike and no longer pair; `total: u32,` and
  `total: u64,` are 0.63 alike, and `名前 = 古い` and `名前 = 新しい` 0.44.
- **Past the limits pairs nothing:** a block of more than 100 lines a side, and one the file's
  refining time passes in, has no changed band; step 1 paired those in order. Their lines are
  removed and added, as git's are.
- **The panes** put each pair on a row of its own, and the lines between two pairs, which pair
  with nothing, beside each other in order in their red and green, the shorter run padded with
  filler rows. A block with no pair looks as before, but without the changed band.
- **The unified stream** keeps git's order, removed lines then added ones; pairing gives only
  the band.
- **A git status** pairs by likeness too, within 10 ms a block, as it refines with the same code.
- **A blank unchanged line takes no sign.** Its space alone was trailing white space, which the
  window marks with a red cell, in the unified stream and in the panes.

## Step 3, tried and set aside

Built on a branch and shown to the author on 2026-11-29, none merged:

- **A column between the panes** of each row's mark (`~`, `+`, `-`) and a bracket joining a
  hunk's rows: the author could not tell what it meant.
- **Stronger bands for the current hunk**, held to 7:1 for highlighted text: in the dark themes
  there is no room above the bands for a stronger one that shows.
- **The bands carried across the gutters**, a one-cell column marking the current hunk with `▶`
  and `┃`, and **the other hunks in two greys by turns**, as ediff shows its differences, held to
  7:1: the dark theme's greys could not be told from its background.

What the author then asked for, after a mock of it, is ediff's view itself: the two panes show
whole files, scrolling together, the current difference strong and the others muted. That is
[ADR 0201](0201-a-reviews-two-panes-show-whole-files.md), which keeps from these trials the
current hunk's tracking, the hunk index, `n` and `p` a quarter down, the modeline's count and the
bands across the gutter.
