# 0314. What the pane header shows beyond ADR 0300

- Status: Accepted (the author, 2026-12-13, through the orchestrator); "A selected page's
  chip, as amended" (2026-12-17); amended by 0323 (under `[ui] messages = "toast"`, a message
  over a selected page is a chip over it, and ADR 0301's B2 no longer waits), 0326 (the right
  group's order), 0328 (a web page's window has a header row), 0354 (a bold name, and the right group's strengths)
  and 0355 (icons in the header); "A done word, as amended"
  (2026-12-21); "An update's progress, as amended" (2026-12-23); 0300, as amended on 2026-12-25 (the header is higher
  than its row, and its name larger); "A device's still, as amended" (2026-12-26)
- Date: 2026-12-13

## Context

ADR 0300 moved each window's modeline to a header at its top: a pill with the modified mark,
the name and the dimmed mode, a hairline, then a right-aligned group that drops segments by a
fixed order when the window is narrow. Its decisions and answers stand. This ADR settles what
0300 left open:

1. which segments a window that is not selected keeps;
2. a web page's window, now that ADR 0313 puts every page segment into `Status` and draws a
   page's own marks in a native overlay;
3. tiled terminals and agent transcripts;
4. whether the row has a fill besides the pill;
5. icons;
6. where floats and toasts go now that the windows' status is at their top;
7. the build order, between 0300's PRs and ADR 0298's pixel gaps.

What oso does today, for each:

- **Every window's modeline shows every segment it has**
  (`crates/oso/src/app/draw/tiled/modeline.rs:24-89`); only the frame-wide marks (`Agent`,
  `● REC`, the space) are kept to the selected one (ADR 0112, 0159, 0175). A window not
  selected is drawn in `Face::ModelineInactive`, and with ADR 0298 its card is dimmed one tier.
- **A page's live view stays live whether its window is selected or not** (ADR 0206,
  `crates/oso/src/app/draw/pages.rs`). oso shows the page's snapshot only under a float that
  covers the view, and in a second window that shows the same page. So anything oso draws over
  the view's rectangle freezes the page into a snapshot.
- **A terminal's modeline says its mode's note after the mode:** its title, whether a program
  runs, or a native session's note and usage (`crates/oso-core/src/buffer/terminal.rs:61`,
  ADR 0120, 0132, 0165). ADR 0304 already moves a session's note to the header, words
  unchanged.
- **Floats keep off the modelines on the tiled area's bottom row** (`FrameLayout::tiled`), so
  that the modelines and the echo area stay in view.
- **ADR 0301 puts a toast at the top right of the selected window's text,** under its header.
  ADR 0315 sends a message over a selected page to the echo row, as such a page has no header.

## Sketches

A frame of three windows: two stacked on the left, a page on the right. The left top window
is selected. `( … )` is the pill, and `──` the hairline.

```
╭────────────────────────────────────────────╮ ╭────────────────────────────────────────╮
│ ( ● main.rs  Rust ) ─── 12:5 lsp E2 W5 oso │ │ the live page, from its window's top:  │
│ 13  //! A small demo program …             │ │ no header row. Unselected, ADR 0313's  │
│ 12  use std::collections::HashMap;         │ │ overlay draws its name pill here.      │
│ …                          ╭─────────╮     │ │                                        │
│                            │ Saved   │     │ │                                        │
│                            ╰─────────╯     │ │                                        │
╰────────────────────────────────────────────╯ │                                        │
╭────────────────────────────────────────────╮ │                                        │
│ ( notes.md  Markdown ) ──────────── E1     │ │                                        │
│ # demo                                     │ │                                        │
╰────────────────────────────────────────────╯ ╰────────────────────────────────────────╯
 echo area
```

One row per case, wide (W) and narrow (N):

```
file, selected       W  ( ● main.rs  Rust ) ────────  ⚠ 1  12:5  lsp E2 W5  oso  dev
                     N  ( ● main.rs ) ───  12:5  E2 W5
file, not selected   W  ( main.rs  Rust ) ─────────────────────────────────  E2 W5
                     N  ( main.rs ) ──────  E2
page                    no header row: the page fills its window (ADR 0313's overlay)
terminal             W  ( *terminal*  Term ) ─────────────  vim — notes.md  running
                     N  ( *terminal* ) ──  vim — no…  running
transcript           W  ( fix-tests  Session ) ─────────────  working 3m  $0.42
long name            N  ( ● very-lo…name.rs ) ── 12:5
```

## Decision

### 1. A window not selected

It keeps the pill (mark, name, mode), any warnings before it, and the counts of errors and
warnings; it drops the rest. A glance across the frame still finds the window with errors or a
file changed on disk, and the selected window alone carries the detail. `Status` keeps every
field, so `get-state`, the agent channel's allowlist (ADR 0294) and 0300's tests of the full
group are unchanged: only the tip crate's drawing filters.

### 2. A web page's window has no header row

- **A window that shows a page has no header row, selected or not.** The page fills its
  window, from the top of its card to the bottom. The layout depends only on what the window
  shows, never on which window is selected, so selecting a page never reflows it.
- **Selected,** the page has only its card's focused edge (ADR 0298).
- **Unselected,** its name pill and ADR 0313's page group are drawn by ADR 0313's native
  overlay over the page (a transparent view that takes no clicks, its pill and status chip in
  layers), in 0313's step L3. CEF keeps painting under it, so nothing freezes. The header code
  draws nothing for a page.
- **Until L3 lands,** an unselected page shows only its card's unfocused edge.
- **A message while the selected window shows a page** stays on the echo row, as ADR 0315
  (Q7) decides, and ADR 0301's step B2, which removes the row, waits for floats over a live
  page.
- Under `window_line = "modeline"`, a page's window keeps its modeline, as today.

### 3. Tiled terminals and transcripts

A terminal's pill holds its name and mode. Its mode's note (title, whether a program runs) is
the right group, cut at its end before the mode drops. A native session's transcript follows
ADR 0304: its note and usage are the right group, the usage in its severity's face. The
floating terminal keeps 0300's name pill on its top edge.

As amended by [ADR 0354](0354-strength-weight-and-size-of-osos-own-text.md): the selected window's name is bold, a page's
site too, and a note is quiet.

### 4. No fill beyond the pill

The row has no band. ADR 0298's focused edge already marks the card in use, and a tinted band
on every window would make the frame heavier. Only the pill is filled, as 0300 says.

### 5. No icons

0300's answer stands: no mode icons. If the author wants them later, a small set of SVGs beside
oso's Lucide sprites (ADR 0231) is one asset decision per icon, and a bundled icon font is a
dependency decision.

### 6. Floats and toasts

- **The float area leaves the headers on the tiled area's top row in view,** as it leaves the
  bottom modelines today: under `window_line = "header"`, `FrameLayout::tiled` starts under
  them. A float that hangs from the top edge (ADR 0241) hangs from under those headers. ADR
  0315 places every float on this rule.
- **A toast keeps ADR 0301's place,** under the selected window's header, at the top right of
  its text, and never over a header row. Oso-wide float placement keeps both rules.

### 7. Order

0300's PR 1 (regions) goes before ADR 0298's PR 3 (pixel gaps). PR 3 then lays the gap between
stacked windows just above the lower window's header, and each window's origin includes its
header row.

## Questions for the author (recommended answer first)

1. **A window not selected keeps:** (a) pill, warnings, and the error and warning counts
   (recommended); (b) pill and warnings only; (c) everything the selected one shows, as today.
2. **A page's right group:** (a) ADR 0313's page group (recommended); (b) 0300's site, path and
   title only.
3. **A terminal's note:** (a) in the right group, cut at its end (recommended); (b) in the pill,
   after the mode.
4. **The row's fill:** (a) the pill only, as 0300 says (recommended); (b) a faint band across
   the row, tinted toward the accent for the window in use (1.5:1 on the background) and plain
   for the others (1.2:1).
5. **Icons:** (a) none, as 0300 says (recommended); (b) mode icons as SVGs, each an asset
   decision; (c) a bundled icon font, a dependency decision.
6. **Floats:** (a) the float area leaves the top row's headers in view, and toasts stay under
   the header (recommended); (b) centred floats may cover headers.
7. **An unselected page's pill, until live floats over a page exist:** (a) none, its card's
   edge alone (recommended); (b) an oso float over the page's corner, which freezes every
   unselected page into a snapshot; (c) the pill on the card's top edge, the page view pushed
   down by its height in both states.

### Answers (the author, 2026-12-13, through the orchestrator)

1. to 6. (a).
7. The pill is not an oso float: ADR 0313's native overlay draws it, in its step L3, and a
   window that shows a page has no header row, selected or not. Until L3, (a).

## Changes to accepted ADRs

- **ADR 0300, "What it shows":** a window not selected keeps the pill, warnings and the error
  and warning counts (§1); a window that shows a page has no header row (§2); a terminal's note
  is its right group (§3); the float area leaves the top row's headers in view (§6). Its other
  decisions and answers hold.
- **ADR 0112:** a window not selected shows fewer segments in its header (§1).
- **ADR 0206, B2c:** under `window_line = "header"`, a page's site, path and title are not in a
  header row; ADR 0313's overlay shows them (§2).
- **ADR 0241:** a top-hanging float hangs below the top row's headers (§6).
- **ADR 0301, "Over a web page":** while the selected window shows a page, a message stays on
  the echo row, as ADR 0315 also says, and step B2 waits for floats over a live page (§2).

## REVIEW.md gates

None: `Status`, `get-state` and the agent channel are unchanged. No dependency, `unsafe`,
process or file writing.

## Pull requests

Folded into 0300's:

- **PR 1 (regions), built:** §6's float area and §2's rule that a page's window has no header
  row, which ADR 0313 lists in its step L3.
- **PR 2 (drawing):** §1, §3 and §4.
- **ADR 0313's L3:** the unselected page's pill and group; nothing in the header code.

## Verification

- Unit tests of the inactive filter and of each status kind's grouping.
- Layout tests: the float area under headers; a page's window with no header row, its text
  taking the row, and the frame laid out again when a window comes to show a page or stops.
- Scene tests of the pill alone (no band).
- The e2e flows 0300 already names (splits, the mouse, `get-state`) on the Mac mini, with the
  orchestrator's OK.

## Consequences

- Windows not selected say less, so the selected one's header stands out without a band.
- A page fills its window in both states and never reflows on a selection change; until
  ADR 0313's L3, an unselected page has no name on it.
- A message over a selected page keeps the echo row until floats can be drawn over a live
  page (ADR 0315).

## A selected page's chip, as amended

Amended on 2026-12-17, by the author's choice through the orchestrator: with §2's "Selected,
the page has only its card's focused edge", the person could not see which page they were on,
nor the frame's marks. What holds now: a window that shows a page still has no header row,
selected or not, and nothing reflows. The selected page has a status chip at its top right,
over the page, that says the whole page line and the frame's marks, as its header would; the
one not selected has its name pill and is dimmed. Both are ADR 0313's overlay (ADR 0313, "The
selected page's chip, as amended"). §2's "Until L3 lands" and the Consequences' "until ADR
0313's L3, an unselected page has no name on it" no longer hold: L3 is built.

## A review's key for its keys, as amended

The author, 2026-12-20. The header of the review the person types in ends with `? keys`: the key
that lists the review's keys, in the menu keys' face, and the word quiet. The key is the one bound
there, read as a float's edge reads its keys ([ADR
0315](0315-where-floats-appear-and-how-they-are-answered.md)), when the review is selected and not
at each frame. It goes first in a narrow header, in the turn of the encoding, which a review has
none of. The keys themselves (`n/p`, `c`, `A`, `x`, `C-c C-c`) are not named there: beside the state
they need more columns than one stream ever has, as from 104 it is two panes. A row of keys under
the review was the alternative, at a row of text in each pane.

## Alternatives considered

- **A band across every header:** see Q4.
- **A header row on a page:** the page would reflow on every selection change if the row came
  and went, or lose a row for good if it stayed; ADR 0313's overlay needs neither.
- **Settings for each segment:** nobody has asked, and fixed rules can be tested in full
  (0300's alternative).

## A done word, as amended

The author, 2026-12-21, from pictures ([ADR
0301](0301-errors-that-look-like-errors-and-messages-as-toasts.md), "Done words and a toast's
width, as amended"). Under `[ui] messages = "toast"`, the selected window's header says a done
word, such as `Mark set`, for 1.5 s or until the next key: dim, as the mode is, at the end of the
blanks between the groups, a blank before it and two after, the hairline ending a blank before it.
Where the blanks do not hold it, it takes the place of the project and the space while it shows,
if that holds it with two blanks between the groups. It never takes the place of the warnings,
the pill, the error and warning counts, the position or a waiting agent; where neither place holds
it, a toast says it. A window not selected, and a web page's header, never say one.

## An update's progress, as amended

The author, 2026-12-23, from mock-ups ([ADR 0212](0212-a-dist-updates-itself.md), "As built (the
header says how far an update is)"). While oso updates itself, the selected window's header says how
far that is, last in the state's group: `dist-31 ━━━━━─────── 42%`, or `⠹ dist-31 verifying 3/4`. In a
narrow row its bar goes first of all, before the encoding, and its percent stays until after the
position, the last to go before the name is cut. A window not selected never says it. Under
`window_line = "modeline"` it ends the selected window's modeline, without the bar, so that it moves
nothing.

## A device's still, as amended

The author, 2026-12-26, from pictures ([ADR 0357](0357-a-device-pane.md), "Step 2, as built"). §1 lets a window not
selected say only its warnings and counts, so beside the code a device whose picture had stopped looked as one that
moves. A window that is not selected and shows a device by a still now says `still` at its right, quiet, and not since
when: a new still comes about every two seconds, and a time that changes beside the code would draw the eye. It says
nothing while the picture is live, nor `booting`, `off`, `failed` or `gone`, which the window's own text says. In a
narrow row it goes whole, before the name is cut. Saying `live` too, or nothing as before, were the alternatives.
