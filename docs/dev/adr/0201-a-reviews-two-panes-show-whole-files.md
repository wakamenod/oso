# 0201. A review's two panes show whole files

- Status: Accepted (the author, 2026-11-29, through the coordinator); built; the other hunks'
  bands amended (the author, 2026-12-01, through the coordinator); amended by 0326 (the
  current hunk's bar in the accent)
- Date: 2026-11-29

## Context

[ADR 0199](0199-the-reviews-diff-aligned-and-marked.md) put a review's two panes side by side from
104 columns, numbered the files' lines, gave paired lines a band of their own and paired them by
likeness. Its third step tried to show which lines go with which and where the person is: a column
of marks between the panes, stronger bands for the current hunk, and ediff's greys for the other
hunks. None made the diff clearer to the author.

The author has never found ediff unclear. What ediff shows is the two files whole, side by side,
scrolling together, its current difference in strong colours and the others muted. A mock of that
over the same diff, with the themes' syntax colours kept, was what the author asked for. Of three
ways to mark the words that changed in it, the author chose a bright band with the words over it
in the text's colour (delta's way), which keeps both the band and the words readable.

The author chose on 2026-11-29, through the coordinator.

## Decision

### The two panes show whole files (Q1 (b), Q6 (a))

The two panes, which `|` shows and a wide area shows by itself, no longer show hunks with three
lines around them: they show **every file of the review whole**, the old side's file in the left
pane and the new side's in the right, one file after another, with a row of the file's name
between them. No hunk header and no gap row: every unchanged line is there. Paired lines sit
beside each other and a line only one side has across a shaded filler row, as ADR 0199 has them,
and the two panes scroll together as before. `N` and `P` go to the next and the previous file.

The unified stream, the review as a list of hunks, is as it was.

The review layout's slot stays at the right while the panes show (Q7 (b)).

### What the person does there (Q2 (a))

The review's keys work in the panes as in the stream: `A`, `x`, `v` and `u` decide the current
hunk, `c` comments on the line at point, and the cards show under their lines. With no hunk header
to say it, the modeline says what was decided of the current hunk.

### The current hunk (step 1)

The hunk the person is on is ediff's current difference: the hunk the selected window's cursor was
in last, a hunk's header, lines, cards and filler rows counting as in it, kept while the cursor is
between hunks, until it enters another; as a review opens, before the cursor is in any, its first
hunk. A review's new text may give a hunk's index to another hunk, so the current hunk is found
again by its first changed line, as a cursor is carried, and forgotten if that line is in no hunk
now; the selected window's cursor, in a hunk, then takes it as after a command.

- The header says which it is among the hunks shown, `diff 3/8` (first built as `diff 3 of 8`; the
  author, 2026-12-20), before how far the person is, as a narrow one cuts what comes last.
- `n` and `p` show the hunk gone to a quarter of the window down, as `C-l` places a line, also
  when they stop short of the hunks asked for.
- A section keeps each hunk's lines as its rows are built, from its header, or from its first
  line when it has none, as the whole files have none; a row's hunk and a hunk's lines are found by
  halving, whatever the file's hunks and comments.

### Colours in the panes (Q3 (a), Q4 (b))

In the two panes only:

- **The current hunk is strong:** its added, removed and changed lines take `diff.added-current`,
  `diff.removed-current` and `diff.changed-current`, and the words that changed in them a bright
  band, the words over it drawn in the text's colour rather than their syntax colours.
- **The other hunks are muted:** their lines keep `diff.added`, `diff.removed` and `diff.changed`,
  which are muted beside the current ones, with no words marked, but still seen beside the
  background (2026-12-01, see "The other hunks' bands" below).
- **The bands go across the gutters,** the numbers in the band's ink, so that a changed line's band
  runs from one pane to the other.
- **A bar beside the current hunk** (the author, 2026-11-30, after step 3's screenshots): a thick
  `▌` in `diff.current-mark` in the first cell of both panes' gutters, on the current hunk's rows
  and its filler rows, a cell each pane's gutter keeps for it, so that no number is hidden.
- **An exception to the 7:1 of highlighted text:** on the current hunk's bands the floor is 4.5:1,
  WCAG's AA, so that they can stand out in the dark themes, where 7:1 leaves no room above the
  muted bands; on the other hunks' bands it is 6:1 (2026-12-01), so that they are seen at all.
  Every other band, and the text's own colour on every band, keep 7:1. A theme test holds the
  floors.

The unified stream keeps its colours.

### Public items

The author approved these on 2026-11-29, through the coordinator, for step 3:

- `oso_core::editor::ReviewCells::{current_added, current_removed, current_changed}`: in the two
  panes, the current hunk's rows; the other hunks' rows stay in `added`, `removed` and `changed`.
  Empty in the unified stream.
- `oso_render::Face::{DiffAddedCurrent, DiffRemovedCurrent, DiffChangedCurrent}`.
- `oso_render::Face::DiffCurrentMark` (2026-11-30): the current hunk's bar.
- `oso_render::TextMarks::plain: &[CellRect]`: cells whose text is drawn in the text's colour,
  not its syntax colours, as `faded` names cells to fade.

Steps 1 and 2 add none.

### Steps

1. The current hunk: its tracking, the hunk index, `n` and `p` a quarter down, the modeline's
   count.
2. The two panes show whole files, the modeline says what was decided.
3. The colours.

## Changes to accepted ADRs

- [ADR 0122](0122-agent-review.md), "The views" (Q7) and step 13: the two panes show whole files,
  with no hunk header or gap row; `n` and `p` show the hunk a quarter down; the modeline counts the
  current hunk.
- [ADR 0199](0199-the-reviews-diff-aligned-and-marked.md): its step 3 is set aside for this one.
- [ADR 0089](0089-built-in-themes-switched-at-run-time.md)'s contrast rules: the current hunk's
  bands are held to 4.5:1, not 7:1 (step 3), and highlighted text on `diff.added`,
  `diff.removed` and `diff.changed` to 6:1 (2026-12-01).

## Consequences

- Reading a change in its file is reading the file: everything around it is there, as in ediff.
- A review of many files is long in the panes; `N` and `P` and the files pane move through it.
  The review's text limit, 64 MiB, holds: a file past it shows its name and a note.
- The view thread builds both whole sides of each file, which costs the files' size, off the UI
  thread; a frame still looks only at the rows in view.
- Highlighted text on the current hunk's bands may be read at 4.5:1, and on the other hunks'
  bands, in the unified stream too, at 6:1, below the rest of oso.

## Alternatives considered

- **A view of one file, opened from the review** (Q1 (a)): the review kept as it is, the whole
  file a key away; the author wanted the panes themselves to be it.
- **The words over their band in their syntax colours** (mock A): unreadable on the bright bands
  in the dark theme, down to 1.8:1; **darker word bands** (mock B): readable, but the words hardly
  stand out.
- **7:1 everywhere** (Q3 (b)): the current hunk could not be told apart in the dark themes;
  **the current hunk's text in the text's colour** (Q3 (c)): readable at 7:1, but its syntax
  colours, which the author wants, are lost.
- **The strong and muted colours in the unified stream too** (Q4 (a)).
- **One file at a time in the panes** (Q6 (b)), and **the slot hidden while the panes show**
  (Q7 (a)).
- **A bright fill behind the current hunk's numbers** in the gutters (2026-11-30): it stood out
  most, but the author chose the bar.
- ADR 0199's step 3: see there.

## Step 2, as built

- **Whole files:** the view thread lays each file's unchanged lines out whole between and around
  its hunks, as step 13's context with nothing hidden, and writes no hunk header. A file it can
  show no unchanged lines of, one whose open buffer may hold secrets or whose new side has fewer
  lines than its hunks, keeps its hunks' headers, so that its hunks are still told apart. The
  unified stream is unchanged, its context keys too.
- **`n` and `p` in a pane** go to the nearest hunk start of either pane, as a hunk with no line of
  one side, all added or all removed, has only filler rows in that side's pane and starts in the
  other. There the cursor, which does not stay on a filler row, goes to the other pane, selected,
  as ediff goes to the buffer that has the difference.
- **`|` from a hunk's header**, where `n` leaves the cursor in the stream, goes to the hunk's first
  row in the panes, which show no header, in the pane that has a line there; not to the file's
  header, which the place fell back to at first.
- **The header** says what was decided of the current hunk after its count, `diff 3/8 accepted`, or
  `diff 3/8 viewed` when it is only viewed, in the stream as in the panes.

## Step 3, as built

- **The current hunk's bands** in the two panes, `diff.added-current`, `diff.removed-current` and
  `diff.changed-current`, are the mock's strong green, red and amber, darkened where the dark
  theme's syntax colours fell short of 4.5:1. The other hunks keep `diff.added`, `diff.removed`
  and `diff.changed`; only the current hunk's words take their refined bands there. In the
  unified stream nothing changes.
- **The exception to 7:1** is three faces held to 4.5:1 for text and highlighted text, a constant
  of its own in the theme's rules; a test holds that no other fill is below 7:1, and that each
  strong band is told from its muted one.
- **The words over their band in the text's colour** needed nothing new: the renderer already
  draws text in the text's colour on any fill that is not one of the fills highlighted text keeps
  its colours on, and the refined bands are not among them. `TextMarks::plain`, approved for it,
  was not added.
- **A fix:** ADR 0199's changed band was not among those fills either, so a changed line's text
  lost its syntax colours, in the stream too. It is now one, as are the current hunk's bands; its
  7:1 rules were in place already.
- **The bands go across the panes' gutters:** a pane's gutter row takes its row's band, its number
  in the band's ink, a filler row's shaded. The renderer fills a span's cells in a row that is no
  buffer's when its face is one of a review's bands (`scene/bands.rs`); nothing new is public for
  it. The stream's gutter is unchanged.
- **The bar:** the screenshots showed the current hunk's bands told from the others in the light
  theme, less so in the dark ones, where 4.5:1 keeps them dark. The author kept the bands and
  asked for the gutter to say it: of a bright fill behind the current hunk's numbers and a bar at
  the gutter's left edge, the author chose the bar. Each pane's gutter is a cell wider, the cell
  before its numbers blank but on the current hunk's rows, where the bar is, in a colour of its own
  held to 3:1 on the background, a mark's floor; the rows a line goes on keep their gutter blank
  too, so that the bar and the bands run on beside them. Its filler rows are those that touch its
  lines, as an unchanged line is always between two hunks. The unified stream's gutter is
  unchanged.
- **A review's header says no encoding,** as a listing's and a git status's do not: its text is
  oso's own. Nor does it say the cursor's line and column, which count the review's own rows, not a
  file's lines, which the gutter has (the author, 2026-12-20). So `diff 3/8` and what was decided
  fit a pane's narrow header beside the slot.

### Public items (step 3, as built)

- `oso_core::editor::ReviewCells::{current_added, current_removed, current_changed}`.
- `oso_render::Face::{DiffAddedCurrent, DiffRemovedCurrent, DiffChangedCurrent, DiffCurrentMark}`.

## A done hunk's bands (2026-12-20)

A hunk accepted or viewed has no bands, as [ADR 0122](0122-agent-review.md) says (step 5, Q-F, as
amended; the author, 2026-12-20), but for the current one, which keeps its stronger bands in the two
panes.

## The other hunks' bands (2026-12-01)

The author found the hunks other than the current one all but invisible in the dark theme, in a
pull request's review: a changed line's band and gutter could not be told from an unchanged
line's. Held to 7:1 for highlighted text, the dark theme's `diff.added`, `diff.removed` and
`diff.changed` were 1.12 to 1.14 times the background's luminance (0.07 to 0.08 apart in OKLab);
at 7:1 the most a band of the same hue could reach was 0.09, which screenshots showed made no
difference. GitHub's dark bands are 1.19 times theirs, VS Code's added line's 1.46.

- **6:1 for highlighted text on the other hunks' bands** (option B, the author, through the
  coordinator, over option A, every band kept at 7:1). The dark theme's bands are saturated
  as far as 6:1 allows: added `#022e12`, removed `#420818`, changed `#382200`, 1.18 to 1.29 times
  the background, 0.12 to 0.13 apart from it. The current hunk's bands are unchanged, still
  0.07 to 0.08 apart from these, with the bar beside them. The text's own colour keeps 7:1.
- **The `+` and `-` marks in the dark theme's green and red:** `diff.added`'s and
  `diff.removed`'s ink, which a pane's sign and the stream's plain lines are drawn in, was pale
  enough to pass for the text's; it is now `#6ee09a` and `#ff9aa6`, 7:1 or more on every band
  but the current hunk's, where 4.5:1 holds.
- **The light theme:** the added and changed bands and their current ones are stronger, the
  added band in a mint far enough from a native session's prompt band, and the added refined
  band darker than the current band it sits on. The removed bands stay, as the escape's label
  on the refined band leaves no room for a stronger one.
- These faces are the unified stream's too, so its bands and marks change the same way.
- Dusk's bands are left as they were.
