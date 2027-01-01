# 0300. A pane header in place of the modeline

- Status: Accepted (the author, 2026-12-13, through the orchestrator), amended by 0313 (a page's
  window has no header row; a pill over it while it is not selected), 0314 (what a window
  not selected and a terminal show; floats under the headers), 0140 (the spaces pane's pill,
  2026-12-19), 0326 (the right group's order, and an inactive name's colour), 0328 (a page's
  window has a header row, and no chip says its state), 0354 (a bold name, and the right group's
  strengths), 0355 (icons in the header) and 0384 (a row of a table's names under it); "A roomier header with a larger name, as amended"
  (2026-12-25), and its room lowered in "A lower header, as amended" (2026-12-27)
- Date: 2026-12-13

## Context

The third polish item from the author's romacs comparison
(<https://github.com/romacs-org/romacs>, prior art for the look only). There, each pane has a
header at its top: a pill with the buffer's name, a modified dot and the mode, a hairline to the
right, and right-aligned segments that drop by priority when the pane is narrow. There is no
mode line at the bottom.

What oso does today:

- **The modeline is the last row of each window** (ADR 0057, 0063, 0112). The regions run text,
  modeline, then the echo row (`crates/oso-core/src/frame.rs`, `WindowRegions::modeline`;
  `Part::Modeline` in `FrameLayout::hit`, `frame.rs:283`).
- **It is one row of 22 spans** (`crates/oso/src/app/draw/tiled/modeline.rs:24-89`), parted by
  two spaces (`crates/oso-core/src/editor/status.rs:48`). The order is warnings, agent and
  dictation marks, sessions' marks, the name, the project, the trust note, the space, the
  language server and its counts, the agent's waits, a session's usage, and a page's site,
  path and title.
- **A narrow window cuts from the end.** The name keeps at least 20 cells
  (`status.rs:46`, ADR 0063).
- **Colours:** active is white on `BgMode` (dark `#2c3f6e`); inactive is `#8e95ad` on
  `#15171e` (`crates/oso-render/src/theme/palettes.rs:229-266`). `ModelineInactive` keeps 4.5:1
  (ADR 0112:184).
- **The row keeps a band above it** for accents on capitals (ADR 0063:170-175).
- **Stacked windows are parted only by the upper window's modeline** (ADR 0112:98).
- **What reads the modeline's strings:** `get-state`'s `modeline` (ADR 0063, control socket)
  and the agent channel's `screen` and `state` through an allowlist of segments (ADR 0294).
  A secret buffer's modeline says `secret` for its position (ADR 0063).
- **Text-grid snapshots** draw the row between `=` (ADR 0045, 0057). 103 of the 132 `.snap`
  files have one.
- **Docked windows** sit between the host's text and its modeline (ADR 0170:47, 83). The
  floating terminal has no modeline (ADR 0202).

## Decision

### Where

- **The window's first row is its header,** and its last row is text. The regions run header,
  text, then the echo row. `WindowRegions::modeline` becomes `header`, and `Part::Modeline`
  becomes `Part::Header`.
- **A short window gives up its header first,** as it gave up its modeline (ADR 0057). The
  smallest split keeps 2 text rows below its header.
- **Docked windows** stay under the host's text, now with the host's header above it all.
- **The band above** (ADR 0063) is kept. At the frame's top, or under ADR 0298's padding, it
  reaches into the margin.
- **Stacked windows are parted by the lower window's header.** With ADR 0298's cards, the gap
  comes as well.

### What it shows

```
 ● notes.md  Markdown ──────────────────────────  12:5  lsp E2 W5  UTF-8 LF
```

- **Left, in a pill:** the modified mark (`●` once modified, a lock while read-only, both in
  the name's face), the name, then the major mode dimmed. Warnings come before the
  pill, so that nothing pushes them off the row.
- **A hairline** runs from the pill to the right group, one device pixel, in `Face::PaneEdge`
  (ADR 0298) or `Face::Divider` without cards.
- **Right-aligned:** position and cursors, the language server and its counts, a session's
  usage, a page's site, and the encoding and line endings. Frame-wide marks (`Agent`, `● REC`,
  the space) stay in the selected window's header only (ADR 0112).
  - As amended by [ADR 0354](0354-strength-weight-and-size-of-osos-own-text.md): the state is quiet, and the position and
    where the window belongs are faint. Warnings and counts keep their colours.
- **When the row is narrow,** segments drop in this order: encoding, space, project, a page's
  path and title, the mode, the server's state (its counts stay), position. Warnings, the
  modified mark and the name never drop. The name is then cut in the middle, keeping its
  extension (`very-lo…name.rs`).
- **The pill** is a rounded box (ADR 0075's pipeline) over the name's cells, the whole row
  high, reaching 6 pt past them across, radius 5 pt.
  - Active: `BgMode`, with the name in `Face::Modeline`. As amended by ADR 0354, the name is bold, in
    `Face::HeaderName`; the mark before it is not.
  - Inactive: `BgFloat`, with the name in `Face::ModelineInactive`.
  - The rest of the row has no fill. The row reads as part of the card, not as a bar.
- **A secret buffer's header** says `secret` where the position goes, as its modeline did.

### What does not change

- **`Status` keeps its fields and its strings,** apart from where the name is cut. Only the
  tip crate's drawing groups them left and right.
- **`get-state`'s field stays `modeline`,** and ADR 0294's allowlist is unchanged.
- **No icon font.** Mode icons would need a bundled font or a set of sprites, which is a
  dependency or asset decision of its own. The lock is one more Lucide SVG beside the ten oso
  already bundles (`crates/oso-render/src/sprite/lucide/`, ADR 0231), drawn as the sessions'
  marks are; until it is added, the mark is `%`, as Emacs's.

### Settings

```toml
[ui]
window_line = "header"   # or "modeline": today's row at the bottom
```

Both layouts stay supported. The modeline layout is kept for snapshots of the old look and for
anyone who prefers it. A change applies at once, and the layout is redone as on a resize.

### Accessibility and scale

- The active name keeps 7:1 on `BgMode`, and the inactive name 4.5:1 on its pill after ADR
  0298's dim. Theme tests check both, in every theme.
- Sizes are in points (ADR 0075, as amended: the height of the font's own line over 16), so they
  follow the font's size and the display's scale. The hairline is one device pixel at any scale.

### Performance

- The header is shaped as the modeline was: the same spans, again on a key that moves the
  cursor. It adds one rounded box per window for the pill and one rectangle for the hairline.
- Laying out the right group means measuring the spans' cells first. That reuses the widths the
  shaping already gives, and allocates nothing per frame.
- Budget: no change in `just perf`'s key-to-present thresholds.

## Questions for the author (recommended answer first)

1. **Header or modeline by default?** A header, with `[ui] window_line = "modeline"` kept
   (recommended); or the header only, with the modeline removed.
2. **The pill's content:** modified mark, name, dimmed mode (recommended); or the name alone.
3. **Hide defaults:** leave out `UTF-8 LF` when it is the default, as many editors do
   (recommended); or always show it.
4. **The name's cut in a narrow window:** in the middle, keeping the extension (recommended).
   This changes what `get-state`'s `modeline` says for a long name, which is a control-socket
   gate. The other choice is the end, as today.
5. **New segments:** add the region's size (`3L 70c`) while a region is active (recommended);
   isearch's count (`1/13`) only if ADR 0301 moves isearch out of the echo row.
6. **The floating terminal:** give it a name pill on its top edge, as there are now several
   (ADR 0297) (recommended); or leave it without a header, as ADR 0202 has it.
7. **Icons:** none now (recommended); or ask for a bundled icon font as a separate dependency
   decision.

### Answers (the author, 2026-12-13, through the orchestrator)

1. A header by default, with `[ui] window_line = "modeline"` kept as a setting.
2. The pill holds the modified mark, the name and the dimmed mode.
3. `UTF-8 LF` is left out when it is the default.
4. The name is cut in the middle, keeping its extension. The author accepts the change to what
   `get-state`'s `modeline` says for a long name: this is the control-socket gate's approval.
5. The region's size is added; isearch's count only if ADR 0301 moves isearch.
6. The floating terminal gets a name pill on its top edge.
7. No icons now.

## Changes to accepted ADRs

- **ADR 0057, "Regions":** "From the top: text, one modeline row, one echo row" becomes header,
  text, echo row, under `window_line = "header"`.
- **ADR 0063, "The modeline":** its content holds, laid out as above. The band above holds for
  the header.
- **ADR 0112:98 and 170-180:** stacked windows are parted by the lower window's header, and an
  inactive window has an inactive header.
- **ADR 0045 and 0057, "Snapshots":** the `=` row is drawn first in each window.
- **ADR 0170:47 and 83:** the host's header is its first row. The docks stay under its text.
- **ADR 0202, "Its looks":** the floating terminal gets a name pill on its top edge (Q6).

## REVIEW.md gates

- **The control socket:** Q4's middle cut changes what `get-state`'s `modeline` says for a long
  name. The author approved this on 2026-12-13, through the orchestrator.
- **The agent channel:** none. ADR 0294's allowlist reads `Status`, which keeps its fields.
- No dependency, `unsafe`, process or file writing.
- `just public-api`: `WindowRegions` and `Part` change in `oso-core`.

## Pull requests

1. **Regions:** the row moves under `[ui] window_line`, with the default still `modeline`.
   Hits, the wheel, docked windows and `Part::Header`. No snapshot changes yet.
2. **The header's drawing:** pill, hairline, right group, drop order, name cut, the lock's SVG.
3. **The default flips to `header`.** Snapshots are regenerated in this PR and nothing else
   changes, so the diff of 103 files is mechanical and explained once.
4. **Extras:** the region's size, and the floating terminal's pill (Q5, Q6).
5. **Docs:** `docs/user/ui.md`'s modeline section and `docs/dev/display-model.md`.

## As built

- **PR 1** (#1172): the regions, as above.
- **PR 2** (#1184), as approved, differs from the text in four ways. The hairline is the
  existing rule, one point thick through the row's middle, not one device pixel. An inactive
  pill's name is in `Face::Float` on `BgFloat`. There is no layer of the header's own: its
  text, pill and hairline go one layer above the tiled windows'. Each tiled window takes 14
  pane ids. The lock is Lucide's `lock` where marks draw as images (#1189), and `%` as text.
- **PR 3:** `[ui] window_line`'s default, the config's, is `"header"`. oso-core's
  `WindowLine::default()` stays `Modeline`, so that unit tests lay windows out as before
  unless they ask for headers. The text-grid snapshots ask for them, and draw each window's
  status row first. Two scenarios, `status_modeline_and_echo` and `windows_right`, keep the
  modeline layout.
- **PR 4, Q5:** while the selected window's region shows, `Status::region` says its size, the
  primary region's alone: `3L 70c`, the lines it touches and its characters, counted by the
  rope in logarithmic time.
  - It comes after the position in the header's right group. A narrow row drops it after the
    server's state and before the position.
  - Under the modeline layout, and in get-state's `modeline`, it comes after the state, so a
    narrow modeline cuts it before the position. The author approved this change to
    get-state's string (2026-12-15, through the orchestrator).
  - ADR 0294's agent allowlist leaves it out.
  - It says nothing where the state says no position: a terminal, a page, a picture or a PDF,
    `*Spaces*`, or a buffer that may hold secrets or is not judged yet.
- **Q6** was built by ADR 0315's step 5 (#1194): the floating terminal, as every buffer float,
  has its buffer's name on its top edge in the selected header's pill.
- **A gap until ADR 0313's L3**, accepted by the author (2026-12-15, through the
  orchestrator). While the selected window shows a page, which has no header row (ADR 0314),
  nothing shows what its header would say. That is the page's state (its security, where the
  keys go, loading, zoom and downloads) and the frame's marks (`Agent`, `● REC`, the
  sessions' `⚠` and `●`, the space, and `⚠ Agent asks · C-c C-j`). Only the warnings move to
  the echo row. `window_line = "modeline"` brings them all back.
- **The gap closed by ADR 0313's L3** (2026-12-17, the author's choice through the
  orchestrator). The selected page's status chip, drawn over the page's top right, says the
  whole page line and the frame's marks, and the space after them, as the header would (ADR
  0313, "The selected page's chip, as amended"). The warnings stay on the echo row.

## A roomier header with a larger name, as amended

Amended on 2026-12-25 (the author, from pictures of the running app, through the orchestrator). A window's name was as
large as its text, in a pill as high as its row, so which file a window shows did not stand out. This takes back "the
whole row high", and that the header costs nothing but the modeline's row moved.

- **The name is 1.2 times as large,** in the scaled font that headings have (ADR 0246), bold in the selected window as
  before. The rest of the row keeps its size, on the name's baseline.
- **The header has room over its row,** in a card of two rows or more: the height of the font's own line, and what a row
  of the scaled font has over a cell. At 13 points that is 18.5 points, so a header is 34 points high and its pill 27.5.
- **The header's cells stay one row.** The room is pixels of the card, as its padding is, so no row's number moves in
  `get-state`, a snapshot or a click. A click in the room is on the header's row.
- **The cost:** each window shows one or two rows of text less. A long name is cut a little earlier, and a narrow row
  drops its other parts earlier. A split is refused a little earlier too.
- **A web page's site** is the name in its pill, and as large. Whether the page is secure keeps its size. A site is still
  whole or `…` (ADR 0313).
- **Without cards,** and in a window of one row, the header is as it was: windows without cards share one grid of cells,
  with no pixels between them.
- **Public API:** `FrameLayout::header_room` and `FrameLayout::card_under_header` in `oso-core`; `PaneRows::OnBaseline` in
  `oso-render`. The name, its pill and the card's edge are in `PaneRows::Boxed`, as a message's toast is (ADR 0301).

## A lower header, as amended

Amended on 2026-12-27 (the author, from numbered pictures, through the orchestrator). This lowers what the author chose
on 2026-12-25, in the section above: seen in daily use, the pill looked a little too tall.

- **The pill and the header are both 4 points lower.** At 13 points the pill is 23.5 points high, not 27.5, and the
  header 30, not 34. The name keeps its size, 1.2 times the text's, and the pill its distance from the header's top.
- **The room over the row** is three quarters of the height of the font's own line, not the whole of it, and as before
  what a row of the scaled font has over a cell. All of it follows the font's size.
- **What it gains:** about one window height in four shows one more row of text.
- **What it costs:** the name has less of its pill's ground above and below it.
- **Not chosen:** a lower pill in a header as high as before, which leaves a gap under it and gains no row; and pills of
  21.5 and 19.5 points, which come close to the text's first row.

## Verification without window runs on the MacBook

- **Unit tests:** the drop order as a pure function of the row's width, the middle cut, and the
  left/right grouping for each status kind (file, terminal, session, page, secret buffer).
- **Layout tests:** header first, the smallest split, hits on `Part::Header`, docked windows.
- **Scene tests (fake atlas):** the pill's box and faces for active and inactive windows, and the
  hairline's extent.
- **Theme tests:** 7:1 and 4.5:1, after ADR 0298's dim.
- **Text-grid snapshots** in both layouts.
- **On the Mac mini, with your OK:** e2e flows that read the modeline or click it (splits, the
  mouse, `get-state`), and `verify-in-app` screenshots at 1x and 2x.

## Consequences

- Each window says what it holds at its top, where the eye starts, and stacked windows gain a
  separator.
- Two layouts to keep working. The modeline layout is tested by a few snapshots only, so it may
  rot. If the author never goes back to it, a later ADR removes it.
- Every branch in flight that adds a snapshot must regenerate it after PR 3.
- The header row at the top costs nothing in rows: it is the modeline's row moved.

## Alternatives considered

- **A header in addition to the modeline:** one row more per window, and two places to look.
- **A bar across the whole row, as the modeline has now:** familiar, but a full-width bar on
  every window is heavier than a pill, and it hides ADR 0298's cards.
- **Segment priorities as settings:** flexible, but nobody has asked for them, and fixed rules
  can be tested in full.
- **A header drawn in pixels above the first row, outside the cells:** no row spent, but a
  window's top would no longer be on the grid. ADR 0298's padding is the place for that, if it
  is ever wanted.
