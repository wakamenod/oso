# 0298. Panes as cards: gaps, rounded edges, a focus edge, dimmed inactive panes

- Status: Accepted (the author, 2026-12-13, through the orchestrator); amended the same day:
  a window not in use keeps one contrast tier under each floor (see the amendment); amended by
  0313 (a page dims by `D` too, Q6), 0326 (the focused edge's width and colour) and 0328 (a page
  is not dimmed). Amended 2026-12-24 (the author, from pictures): 8 points inside an edge at the
  left and right, in ["The room at a card's sides, as amended"](#the-room-at-a-cards-sides-as-amended)
- Date: 2026-12-13

## Context

The author compared oso with romacs (<https://github.com/romacs-org/romacs>, prior art for the
look only; GPL, so no code or close paraphrase is taken). romacs draws each pane as a rounded
"card" with a few pixels between cards, a coloured edge on the selected one, and the others
slightly dimmed. The author chose this as the first of four polish items (this ADR, 0299, 0300,
0301).

What oso does today:

- **Whole cells, one grid.** Every region is whole cells on one `PixelGrid` from the top-left
  margin (ADR 0057). The margin is 8 physical pixels at the top and left only
  (`crates/oso-core/src/frame.rs:56-58`, ADR 0196:47), so 4 pt on Retina and none at the right
  or bottom.
- **Side by side windows** are parted by one cell column with a 1 px line in `Face::Divider`
  down its middle (`crates/oso-render/src/scene/boxes.rs:19-31`, ADR 0112:94-98).
  **Stacked windows have no separator** but the upper window's modeline (ADR 0112:98).
- **An inactive window** differs by a hollow cursor, no band or region, and
  `Face::ModelineInactive` (`crates/oso/src/app/draw/tiled.rs:11-16`, ADR 0112:170-180). Its
  text is not dimmed.
- **A cell has no slack.** Its height is ascent + descent + leading, rounded up
  (`crates/oso-platform/src/text/coretext.rs:554-558`). An edge or a gap drawn inside a text
  row would cut glyphs, so a real gap between stacked windows needs pixels outside the cells.
- **What exists to build on:**
  - the rounded-box pipeline with outline and soft shadow, one instance per box
    (`crates/oso-render/src/rounded.wgsl`, `scene/panel.rs:29-90`, ADR 0075);
  - per-glyph dimming toward the glyph's paper in sRGB, today one uniform for the frame
    (`crates/oso-render/src/text.wgsl:63-83`, `theme.rs:286`, ADR 0260);
  - floats already sit off the grid by a pixel offset (`PixelGrid::moved`, ADR 0246);
  - sizes in points, a point being the cell's height over 16 (`scene/panel.rs:17-19`).
- **A web page** is a native `NSView` over its window's text cells
  (`crates/oso/src/app/browser/pages.rs:277`, ADR 0206). Nothing oso draws can be over it.

## Decision

### The card

- **Each tiled window is a card:** its outer cells (text, gutter, modeline or header, docked
  windows and footer, `WindowRegions::outer`) plus a padding of `P` on every side, with a
  rounded edge of radius `R`.
- **Cards are `G` apart,** and the frame keeps `G` of margin on all four sides. The gap is the
  text's background: a card is seen by its edge, not by a fill of its own.
- **The edge** is one device pixel, drawn with the rounded-box pipeline as an outline with no
  fill: one instance per window in `Layer::TILED`.
  - Inactive: `Face::PaneEdge`.
  - Selected: `Face::PaneEdgeFocused`, when the frame has two windows or more. A single window
    gets the inactive edge, as there is nothing to tell it from.
  - Beneath a prompt the window the prompt came from keeps the focused edge (as it keeps its
    region, ADR 0072). While oso's window is unfocused every edge is inactive.
- **The divider column goes:** side by side windows are parted by the gap, and each regains its
  column. A drag in a gap resizes as a drag on a divider did, now between stacked windows too.
  - Note (the author, 2026-12-14, through the orchestrator): a drag moves only the edge it
    started on, between that window and the one after it, unlike `C-x }`, which takes from
    windows further away.

### Pixel gaps (Q1)

- **`frame::layout` takes the chrome's pixels as well as the cells:** along each run of the
  split tree it subtracts the gaps and paddings, then divides the rest into whole cells by the
  weights, as today (ADR 0112).
- **Each window has a pixel origin** of its own, in `WindowRegions`. The renderer places a
  window's panes at its origin, as a float's are placed by `PixelGrid::moved` (ADR 0246).
  Within a window the grid stays whole cells.
- `FrameLayout::hit`, `PixelGrid::cell_at`, `Editor::cursor_area` (IME), the wheel and a
  page's view frame go through the window's origin. A pixel in a gap hits `Part::Divider` of
  the window before it.
- Text-grid snapshots stay in cells. A test frame has zero chrome, so its cells are as today's
  less the divider column.

### Dimming inactive windows

- **Text of a window that is not selected** goes `D` of the way toward its paper, by the same
  sRGB mix as ADR 0260. Its images and PDF pages dim by the same `D`. Its edge, gutter numbers
  and modeline dim with it; floats do not.
- The dim becomes per glyph, not per frame. It composes with the unfocused dim:
  `1 - (1 - D)(1 - d_unfocused)`.
- With one window, or `D` = 0, nothing is mixed, and frames are drawn exactly as before.

### Sizes, colours and settings (Q2, Q3, Q4, Q7)

| | Value | Retina 2x at 13 pt |
|---|---|---|
| `G`, gap and frame margin | 6 pt | about 12 px |
| `P`, padding inside the edge | 4 pt (8 at the sides since 2026-12-24) | about 8 px |
| `R`, radius | 6 pt | about 12 px |
| edge width | 1 device px | 1 px |
| `D`, inactive dim | 0.12 | |

- **`Face::PaneEdge`:** the text's background mixed 15% toward the text's colour in sRGB,
  derived for each theme. It is decoration, so it has no contrast floor.
- **`Face::PaneEdgeFocused`:** the selected modeline's hue (`BgMode`, dark `#2c3f6e`),
  lightened in OKLab until it keeps 3:1 on the text's background (WCAG 1.4.11 for a focus
  indicator). A theme test checks it in every theme.
- **`D` keeps one tier under the floors** (amended, see below): a theme test checks that every
  face read in a window keeps one contrast tier under its ADR 0089 and ADR 0138 floor after
  the dim, in every theme, at `D`'s most, 0.3. Each face goes no further than keeps that.
- **`config.toml`:**

  ```toml
  [ui]
  pane_cards = true      # false: today's look, the divider column and no edges
  pane_gap = 6           # points, 0 to 16
  inactive_dim = 0.12    # 0 to 0.3; 0 turns it off
  ```

  The radius and padding are not settings. A change applies at once, as
  `unfocused_translucency` does.

### Where cards meet other surfaces

- **A web page (Q6)** keeps its native view on the window's text cells. The edge and padding
  are oso's pixels around it. With `P` ≥ 0.3 `R` the square view's corners stay inside the
  rounded edge, so no `CALayer` corner mask is needed. **A page is not dimmed:** oso cannot draw
  over the view. The snapshot a float shows over a page (ADR 0206, B3c) is not dimmed either.
- **Floating terminals and other floats** are not cards. They are drawn over the cards, and
  ADR 0299 gives them their look.
- **Docked windows (ADR 0170)** are inside their host's card. The focus edge follows the host's
  modeline: it is the host's while a docked window is selected.
- **The browser area of a space (ADR 0253)** is a window like any other here.

### Performance

- One rounded instance per window, and the dim in each glyph's instance data, packed where the
  instance has room or 4 bytes more. No new pass and no new pipeline.
- Budget: no change in `just perf`'s key-to-present thresholds, and under 0.1 ms more CPU per
  frame with 9 windows, measured on `perf-remote`.

## Questions for the author (recommended answer first)

1. **Gaps in pixels or in cells?** (a) Pixels, with a pixel origin per window, so stacked
   windows get a gap too (recommended). (b) Cells only: the divider column becomes the gap, and
   stacked windows get an edge but no gap. That is PR 2, and stopping there costs nothing.
2. **Sizes:** gap 6 pt, padding 4 pt, radius 6 pt, edge 1 device px (recommended); or tighter
   (4 / 2 / 4) for more text.
3. **The focus edge's colour:** (a) the selected modeline's blue, lightened to 3:1
   (recommended, so the edge and the modeline or header agree); (b) the cursor's colour;
   (c) a new accent per theme, picked by you.
4. **Dim:** 0.12, applied to the text, gutter, images and modeline of inactive windows
   (recommended); or text only; or no dim by default.
5. **One window:** an inactive-coloured edge, no accent and no dim (recommended); or no card at
   all until there is a split.
6. **Pages:** accept that a page is not dimmed and keeps square corners inside the card
   (recommended); or wait for ADR 0206's option B before cards apply to pages.
7. **Settings:** `pane_cards`, `pane_gap` and `inactive_dim` under `[ui]`, cards on by default
   (recommended); or cards off by default until you have used them for a while.

### Answers (the author, 2026-12-13, through the orchestrator)

1. Pixel gaps, with a pixel origin per window.
2. Gap 6 pt, padding 4 pt, radius 6 pt, edge 1 device pixel.
3. The selected modeline's blue, lightened to 3:1.
4. A dim of 0.12 on the text, gutter, images and modeline of inactive windows.
5. One window: an inactive-coloured edge, no accent and no dim.
6. A page is not dimmed, and keeps square corners inside the card.
7. `pane_cards`, `pane_gap` and `inactive_dim` under `[ui]`, cards on by default.

### Amendment: one tier down (the author, 2026-12-13, through the orchestrator)

Building PR 1 showed that no `D` that shows keeps every floor. The themes sit close to their
floors on the fills text is read on (the region, a search's matches, the current line's band,
a review's bands): mixed toward its paper, a face falls under a floor there at once. A uniform
`D` of 0.02 left 86 pairs short across the three themes, and 0.12 left 813. Capping each face to
keep every floor left `Face::Text` at 0.005 in dark and 0 in dusk, which is no dim at all.

The author chose: **a window not in use keeps one tier under each floor.** Text read at 7:1 in
use keeps at least 4.5:1, a label's 4.5:1 keeps 3:1, and a floor between two tiers, such as a
review band's 6:1, keeps the tier under the one it is in, 3:1. A mark's 3:1 keeps 2:1; that 2:1
is new here, not one of ADR 0089's tiers.

- At the default 0.12 every face in every theme keeps this, with no face capped.
- Up to `D`'s most, 0.3, each face goes no further than keeps it one tier under the highest
  tier it meets on its own background and on each fill text is read on (the theme's
  `SYNTAX_FILLS`, the region, a search's matches, a review's refined words and the modeline).
  The theme test checks every pair of the floors test at 0.3.
- Faded text (ADR 0138) is as faint as it may be already, and is not dimmed further.

How PR 1 builds it:

- `Pane::dim`, set by the app on a tiled window's text, gutter, sign column, placeholder,
  footer and modeline panes. In use are the selected window, or the one beneath the prompts
  and a buffer float, and the windows of its card: a dock and its host (ADR 0170).
- A coverage glyph's colour is mixed in the scene, so the shader's unfocused mix adds to it as
  `1 - (1 - D)(1 - u)`. A colour glyph carries its dim in its instance's `kind`, above the 8th
  bit, for the shader: instances stay 56 bytes. A picture and a mark over it take the dim in
  their own fields.

### The room at a card's sides, as amended

Amended on 2026-12-24 by the author, from pictures of both. The text stood 4 points from the edge
at the left, closer than a line of text is high, so it read as touching it.

- **`P` is 8 points at the left and right**, and stays 4 above and below, where a row's own height
  already keeps the text from the edge. `Cards` has `sides` beside `padding`. It is no setting.
- **The cost:** a card is 8 points narrower inside, one column at 13 pt. No row is lost.

## Changes to accepted ADRs

- **ADR 0057, "Pixels" and "Leftover pixels":** the grid is whole cells within each window, from
  the window's own pixel origin, not one grid from the top-left margin. The leftover pixels go
  to the right and bottom margins.
- **ADR 0112:94-98:** side by side windows are parted by a gap, not a divider column.
  `Face::Divider` and `PaneContent::Divider` stay only for `pane_cards = false`.
- **ADR 0112:170-180:** an inactive window's text is also dimmed, and its edge is inactive.
- **ADR 0196:47:** the margin is `G` on all four sides, not 8 physical pixels at the top and
  left. At 2x it grows from 4 to about 6 points, so the corner no longer cuts row 0's cursor.

## REVIEW.md gates

- None of the security gates: no dependency, no `unsafe`, no process or file writing.
- Two non-gate checks need care: the frame layout's public API, which needs `just public-api`,
  and the render hot path ("No unnecessary allocation").
- The e2e flows for splits, the mouse, IME placement and pages must run, because the change
  touches the input path and the rendering pipeline (AGENTS.md).

## Pull requests

1. **Dim inactive windows:** per-glyph dim, `[ui] inactive_dim`, theme floor test. Render only.
2. **Edges in cells:** the edge and focus edge drawn on today's cell boundaries; the divider
   column drawn as a gap; `Face::PaneEdge`, `Face::PaneEdgeFocused`, `[ui] pane_cards`.
   Stacked windows get an edge but no gap yet.
3. **Pixel gaps:** per-window origins, the layout's chrome, hits, IME, wheel, page frames and
   margins; `[ui] pane_gap`. This is the PR that amends ADR 0057 and 0196.
4. **Docs:** `docs/user/daily-use.md`'s `[ui]` section, `docs/dev/display-model.md`.

## Verification without window runs on the MacBook

- **Unit tests, no GPU:**
  - scene tests with the fake atlas (as `scene/translucent_tests.rs`): edge instances, their
    faces and radii, and which panes are dimmed for each window;
  - theme tests for the 3:1 focus edge and one tier under the floors after `D` (amended);
  - layout property tests: cells plus chrome add up to the frame's pixels, no two windows'
    pixels overlap, a gap's pixel hits `Part::Divider`, resizing back gives the same cells.
- **Text-grid snapshots:** frames with splits lose the `┃` column. Each changed snapshot is
  explained in its PR.
- **On the Mac mini, with your OK:** `just e2e-remote` filtered to splits, mouse, IME and
  pages; `verify-in-app` screenshots at 1x and 2x, read by me; `perf-remote` once for PR 1
  and once for PR 3.

## Consequences

- oso looks like a set of cards, and the selected window is clear at a glance, also for
  stacked windows, which had no separator.
- A frame shows about 1 to 2 columns and 1 row fewer, because of the margins and padding. A
  split side by side gives back the divider's column.
- Every pixel-to-cell path must go through the window's origin. Missing one would put a click
  or the IME box off by the padding. The property tests and the e2e flows guard this.
- A page cannot dim or take a pixel-perfect rounded corner while it is a native view. ADR 0206's
  options B and C would change that, and are not proposed here.

## Alternatives considered

- **Cells only (PR 2 as the end state):** no layout change. But stacked windows have no gap, and
  a rounded corner cuts the corner glyph's pixels. It is kept as a step, not as the goal.
- **A gap of half a cell between stacked windows:** breaks the one height every row shares.
- **A fill for each card, lighter than the gap:** reads more like romacs' cards, but it changes
  every face's paper and its contrast tests. The edge alone is enough to try first.
- **Dimming by a translucent overlay quad:** one quad per window, but it greys the text's
  background as well, and over a translucent frame (ADR 0257) it darkens what is behind.
