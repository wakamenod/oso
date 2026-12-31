# 0234. A browser area at the frame's right

- Status: Accepted (the author, 2026-12-06), amended by 0253; amended 2026-12-07 (splits in the
  area, see "Amendment (2026-12-07)"); amended 2026-12-13 (`C-x 0` keeps the selection in the
  area, see "Amendment (2026-12-13)"); amended 2026-12-28 (`C-x b` in the area lists web pages
  only, and a page the person kills leaves its windows there, see "Amendment (2026-12-28)"); the
  names of the sides with no space amended by 0253 (2026-12-31)
- Date: 2026-12-06

## Context

A page opened from a link goes to the other window today ([ADR 0206](0206-a-browser-in-a-pane-through-cef.md),
B4b, B4c), and a page an agent shows goes to a window split off the selected one ("An agent shows
the person a page"). Both put pages over what the person was reading: the other window may hold
the file they are editing, and each `browser_show` splits the tree again. On 2026-12-06 the author
decided on a dedicated area for web pages at the frame's right, which links and agents always open
pages in, and which no other operation changes. #867 made `App::window_for_new_page` the one place
a link's new page picks its window, so that this area could take them by changing it.

The frame already has two kinds of window outside the tree of tiled windows: the side window at
its left, which holds `*Spaces*` ([ADR 0121](0121-agent-sessions-and-spaces.md), step 3), and
docked windows under a transcript ([ADR 0170](0170-docked-windows-under-a-sessions-transcript.md)).
Neither holds more than one window, and neither is resized by the person in the frame.

What the author's Emacs does, probed with `emacs -Q --batch` (32.0.50) on a 200×60 frame with
`display-buffer-in-side-window`, `(side . right)` and `(window-width . 0.4)`:

- The first buffer gets a window 80 of 200 columns wide at the right; the selection stays.
- A buffer of a new slot stacks below, and the side's rows are shared evenly (14 slots: 4 or 5
  rows each). A buffer of a slot already shown replaces that slot's buffer.
- `delete-window` on a side's last window takes the side away; the main window gets its columns.
- `delete-other-windows` in the main window deletes the side windows too, unless they carry the
  `no-delete-other-windows` parameter; with it, they survive.
- `delete-other-windows` in a side window: "Cannot make side window the only window".
  `split-window` in one: "Cannot split side window or parent of side window". `delete-window` of
  the only main window: "Attempt to delete main window of frame".
- `switch-to-buffer` in a side window shows the buffer there and clears its dedication.
- `window-toggle-side-windows` hides the side windows and shows them again as they were.

## Decision

### The area

- **The browser area is a column at the frame's right, outside the tree,** as the side window is
  at its left. It holds one or more windows stacked top to bottom, each with its gutter, text and
  modeline, and a divider at its left. The frame is, from the left: the side window, the tree, the
  area. Like the side window, the area is never in `tiling()`, a space's tree, a zoom, the review
  layout or `C-x +` of the tree.
- **It shows page buffers only** (`Mode::Page`): a link's, an agent's shown page, a file page
  (`W`), a page's new window, and a page buffer the person shows there with `C-x b`. Nothing else
  is ever shown in it; see "Showing a buffer in the area".
- **Links and agents always open pages there** (see "Where new pages go"), and touch no other
  window or buffer. No other operation switches an area window to another buffer.
- **It is not there until a page needs it.** It shows when a link or agent opens a page, and
  when the person toggles it on (`C-c t w`, `C-c w q` since ADR 0253).

### Its width

- **A share of the frame's columns, 2/5 at first** (0.4), the whole frame's, the side window's
  included. The area takes `round(share × columns)` columns, its divider included.
- **Too narrow a frame:** the area narrows so that the tree keeps the narrowest a split leaves
  (`Splits::least_columns`), and the side window keeps its own, down to `AREA_LEAST` (24 columns,
  the side window's `SIDE_LEAST`). Below that the area's windows get no cells, as the side
  window's do, and come back when the frame widens. A page opened meanwhile is shown in the area
  all the same, and the echo area says "The frame is too narrow for the browser area".
  The side window gives way before the area: it is laid out first, and the area takes what is
  left after it and the tree's least.
- **`C-S-h` widens the area and `C-S-l` narrows it,** by 3 columns, as the author's own window
  hydra steps by 3. The keys are bound in the page keymap, which oso takes from a page as it takes
  `C-x`: in a page buffer in the area they move the border; in a page buffer in the tree they say
  "Not in the browser area". The area keeps at least `AREA_LEAST` columns, and the tree its least.
  `C-x {` and `C-x }` in an area window change its width the same way, in a window across the
  area's width; in one beside another of the area's, they resize among the area's columns
  (amended 2026-12-07).
- **The share is remembered.** Each change the person makes (`C-S-h`, `C-S-l`, `C-x {`, `C-x }`,
  and a drag of the divider once drags exist) sets the share to the area's columns over the
  frame's, and writes it to `oso/browser-area` in the state directory, as `oso/theme` is written
  (ADR 0089): read on a thread of its own at start, written on another after a change, never
  waited on by the UI thread. A read not done when the area first shows uses 0.4. A resize of the
  frame changes no share. One share serves both spaces modes, and a quit, a restart and
  `oso dev`'s handoff keep it.

### Where new pages go

`App::window_for_new_page` becomes `Editor::place_page`'s caller for every new page of the
person's:

1. **The area hidden or empty:** it shows, with one window for the page.
   - Erratum (2026-12-06, as built in PR 2, the orchestrator's reading): this holds for an
     empty area. A hidden area shows its kept windows first, as "A hidden area shows again"
     says, and the new page is placed below them by the rules here.
2. **Else a new window at the bottom:** the new page goes below the area's windows, and the
   area's rows are shared evenly among them, as Emacs's side window slots share theirs (Q2).
3. **No room for another window** (each would have fewer rows than a split leaves): the area's least recently used window shows the page
   instead, and the echo area says so: "No room for another page: HOST replaced NAME". A window's
   use is its last selection or its last new page, whichever is later, as Emacs bumps a window's
   use time when `display-buffer` reuses it.

In every case the selection stays where it was, in the side window or a docked one too, and the
area's other windows keep their pages. What opens there:

- `open_page_in_other_window`: `F` (link hints), `RET` on a link in a page's text.
- `W` in dired (`open_file_page`).
- `browser_show`, after the person's `y`, in place of a window split off the selected one.
- An address in a native session's reply (`open_page_in_split`, ADR 0198).
- A page's new window (B4e-2): in the area, and selected unless the page asked for it behind, as
  today, as such a window is often a sign-in the person must act on (Q3, the orchestrator's call).
- An extension's page (B5), today in `App::other_window`.
- **`browser-open`**, an address the person types: every web page goes to the area (Q4).

What stays as it is:

- **A judge's pages** (`C-c j w`, `C-c j s`, ADR 0191, ADR 0227): `judge_or_other` keeps its
  rules, in the tree. Its "window that shows a judge's page" and its other window leave the
  area's windows out, so a judge's page never lands in the area by that rule.
- **An agent's own pages** (`browser_open`, B6a): never shown, as now.
- **A page's text** (`t`), a buffer of its own and not a page: it goes to the other window as now,
  and from a page in the area that is the tree's window selected last.

### Showing a buffer in the area

- **`C-x b` or `C-x C-f` of a buffer that is not a page,** with an area window selected: the
  buffer shows in the tree's window selected last, and that window is selected. A page buffer
  shows in the selected area window. The rule is `Editor::show`'s and `Editor::show_in`'s, as the
  side window's is today, so every command that shows a buffer follows it: `C-x <left>`, a
  bookmark, `M-.`, `*Messages*`, an agent's `open`. A `C-x b` preview (ADR 0232, ADR 0233) shows in
  the tree's window, as for the side window.
- **A page buffer killed** (`C-x k`, a page that closes itself, B4e-2's P4) takes its area windows
  with it: the area's other windows share their rows, and the area hides when it was the last.
  Elsewhere a kill shows what it shows today.
- **A page buffer may show in both** the area and the tree. A page whose view is in one window
  draws its snapshot dimmed in the others, as now.

### Window commands

- **`C-x o`** visits the area's windows after the tree's, top to bottom, as Emacs's
  `other-window` visits side windows. **`windmove-right`** from the tree's right edge and a click
  reach them; `windmove-left` from the area reaches the tree.
- **`C-x 0` in an area window** deletes it; the area's other windows share its rows, and one of
  them is selected (amended 2026-12-13; see "Amendment (2026-12-13)"). On the area's last window
  it hides the area, which keeps that window and its page for `C-c t w` (`C-c w q` since ADR
  0253). Page
  buffers stay in the buffer list. `C-x 0` in the tree's only window is refused as today.
- **`C-x 1` in the tree** keeps the area, as the side window does today. This matches Emacs only
  for side windows with the `no-delete-other-windows` parameter: plain Emacs's
  `delete-other-windows` deletes side windows too.
- **`C-x 2` and `C-x 3` in an area window** split it inside the area, and **`C-x 1`** there makes
  it the area's only window, the tree left alone (Q5, amended 2026-12-07; see "Amendment
  (2026-12-07)").
- **`C-x ^`, `C-x -` and `C-x +` in an area window** act on the area's rows only; in the tree,
  on the tree only.
- **Hiding while selected:** `C-c t w` (`C-c w q` since ADR 0253) or `C-x 0` on the area's last
  window, with an area window selected, selects the tree's window selected last.

### Toggling: `C-c t w`

ADR 0253 moved the toggle to `C-c w q`, the web menu's "hide or show", and took it off the
toggles menu; whitespace went back to `C-c t w`. The rest of this section stands.

- **`window-toggle-side-windows`**, Emacs's name, on the toggles menu as "browser area", with
  `[x]` while the area shows (Q1). `global-whitespace-mode`, on `w` before, moves to `W`, and
  `delete-trailing-whitespace`, on `W` before, moves to `C`. This differs from the author's
  Emacs hydra (`w` whitespace, `W` cleanup), by the author's choice (2026-12-06). It hides the area, keeping its windows, their
  pages, rows and use order, and shows them again as they were.
- **Nothing to show:** an area that never held a page, or whose pages were all killed, shows the
  page buffer shown most recently, if one is live; else the echo area says "No page to show".
- **A hidden area shows again** when a link or an agent opens a page: its kept windows come
  back, and the new page is placed as above.
- Reach `Person`, as `sessions` and `spaces-mode` have: it changes what is in front of the
  person. `C-S-h` and `C-S-l` have `enlarge-window-horizontally`'s reach.

### Spaces, docks and the side window

- **One area for each spaces mode** (ADR 0194): spaces on and plain each keep their area, its
  windows, pages, rows and whether it is hidden. A mode switch takes the area out with the tree
  and puts back the other mode's; the share is common. The first time a mode is entered its
  area is empty.
- **A space switch, a zoom and the review layout leave the area** as it is: they swap the tree,
  never the area.
- **Docked windows** stay under their transcripts in the tree. The area never holds a transcript,
  so no window docks in it. A docked window selected when a page opens stays selected.
- **The side window and the area** are laid out together, left and right, and know nothing of
  each other beyond the columns.

### Restarts

- **`oso-restart` and `oso dev`'s handoff carry the front mode's area:** a new optional `area`
  field in the state, with its windows (each a carried page buffer's name, B2c), their layout as
  a `Tiling` (one stacked run until 2026-12-07; any the person split since), the selected one if
  the area held the selection, and whether it was hidden. File pages and agents' pages are not carried (B2c, B6a), so their windows are
  dropped; an area left with none is empty. An instance from before ignores the field: its pages
  come back as buffers no window shows. The state's version is unchanged.
- **The other mode's area is not carried,** as the side away's tree is not (ADR 0194).
- **A quit forgets the area's windows,** as it forgets layouts; the share is kept on disk.

### Agents

- `browser_show` opens in the area, as above; the person's question and its answer are unchanged.
- `state` and `look` mark each area window with `"browser_area": true`, a new field that keeps
  the state's version (ADR 0085), so an agent can tell the area from the tree.
- An agent's commands follow the person's rules: an agent's `open` of a file while an area window
  is selected shows it in the tree; the dispatcher's "select again the window it had" applies.
  An agent's `delete-window` in the area is refused, as in the side window (ADR 0121).
- No agent can toggle or resize the area: those commands are `Person`, or would be through the
  page keymap only.

### Public API

`oso-core` (a new module `editor/windows/area.rs`, its items on `Editor` and exported from
`oso_core::editor`; this ADR is the ADR that the layer rules ask for):

- `pub struct AreaShare` (ten-thousandths of the frame's columns: `AreaShare::DEFAULT` is 4,000,
  `AreaShare::MOST` 9,000; `new`, `get`), `Editor::area_share`, `Editor::set_area_share`.
- `pub fn place_page(&mut self, buffer: BufferId) -> Option<Placed>`, with
  `pub enum Placed { New(WindowId), Reused { window: WindowId, replaced: BufferId } }` and
  `Placed::window`; none for a buffer that is not a page's.
- `pub fn area_windows(&self) -> Vec<WindowId>` (top to bottom, while it shows),
  `pub fn in_area(&self, id: WindowId) -> bool`, `pub fn area_selected(&self) -> bool`,
  `pub fn area_shown(&self) -> bool`, `pub fn area_has_cells(&self) -> bool`.
- `pub fn set_area_shown(&mut self, shown: bool) -> bool` (whether it changed).
- `pub fn resize_area(&mut self, columns: isize) -> Result<AreaShare, CannotResize>`.
- With PR 4: an opaque `pub struct BrowserArea` with `Editor::swap_area`, for the spaces modes,
  as `WindowTree` is for spaces; and the area's layout as data for a restart, as `Tiling` is
  for the tree.
- `frame::layout_into` takes the area's `Splits` and share beside the side window's, and
  `frame::AREA_LEAST` (24) is the narrowest the area goes before it has no cells.

`oso` (crate-internal): `App::window_for_new_page` calls `place_page`; `other_or_split` and
`judge_window` skip area windows; commands `window-toggle-side-windows`, `browser-area-wider`,
`browser-area-narrower`; `app/browser/area_file.rs` for `oso/browser-area`.

### Pull requests

1. **oso-core: the area.** `editor/windows/area.rs`, the layout, `place_page` with the even rows
   and the least recently used window, the window commands' rules (and `C-x 1`, `C-x 2`, `C-x 3`
   refused in the area), the page-only rule in `show` and `show_in`, kills. Unit tests. No
   behaviour changes for the person yet: nothing places a page.
2. **oso: new pages go to the area.** `window_for_new_page`, `browser_show`, a reply's address,
   a page's new windows, extensions' pages; the judge's rules kept in the tree; the reuse echo;
   `state`'s mark. e2e for the placement and the selection; checked in the app.
3. **oso: toggle and width.** `window-toggle-side-windows` on `C-c t w`, `C-S-h`/`C-S-l` and
   `C-x {`/`C-x }` in the area, `oso/browser-area`, the manual.
4. **Modes and restarts.** `BrowserArea` and `Editor::swap_area` in oso-core, one area per
   spaces mode, the area's layout as data and the `area` field carried over a restart and
   `oso dev`'s handoff; e2e of a restart with the area.
   - Erratum (2026-12-06, as built in PR 4, the orchestrator's call): no e2e flow, as the e2e
     builds have no browser to make a page again; a restart with the area is checked in the
     app with the browser, and the carry tests write and read the field (see "As built").

## Changes to accepted ADRs

- **[ADR 0206](0206-a-browser-in-a-pane-through-cef.md):** B4b and B4c's "the other window" for a
  link's new page, B4e-2's "Shown in the other window" for a page's new window, B5's extension
  pages, "A listed file in a page: `W`", and "An agent shows the person a page"'s "in a window
  split off the selected one every time": all go to the browser area now.
- **[ADR 0198](0198-opening-links-and-paths-in-a-native-transcript.md):** an address in a native session's reply opens in the
  area, not in a window split off the transcript's.
- **[ADR 0121](0121-agent-sessions-and-spaces.md),** step 3, "`C-x o` skips it": still so for the
  side window; the area's windows are visited.
- **[ADR 0194](0194-spaces-on-and-off.md),** "Two sides": each side keeps its browser area too.

## Consequences

- A page never covers the file the person was in, and an agent showing pages no longer splits the
  tree each time. The person's tree stays theirs.
- The area is a second `Splits` beside the tree, so splitting, deleting and resizing its rows reuse
  the tree's code; its rules are the side window's, extended to many windows.
- `Editor::show` gains a branch on the buffer's mode in the area; every command that shows a
  buffer gets the rule for free, and none can put a file in the area.
- Pages in the area need cells: on a frame under about 60 columns the area has none, and pages
  open unseen until it widens. The echo area says so.
- `C-x 1`, `C-x 2` and `C-x 3` act in the area as in the tree (amended 2026-12-07), unlike
  Emacs's side windows, which refuse them.
- The state directory gains one small file. The restart state gains one optional field.
- Follow-up: a drag of the divider, once oso has drags (it then sets the share too). Carrying the
  away mode's area, with ADR 0194's follow-up for the away side's tree.

## Alternatives considered

- **The area as a run at the tree's right, marked as the area:** `C-x 1`, a space switch, a zoom,
  the review layout and `tiling()` would all have to step around it, and every space's tree would
  carry its own copy of it. Outside the tree, as the side window, none of them sees it.
- **The pages in one window that switches between them, as tabs:** the author asked for pages
  stacked as `C-x 2` stacks them, each visible.
- **Emacs's `delete-other-windows` without `no-delete-other-windows`,** which deletes the side
  windows: the author asked for the area to survive `C-x 1`.
- **`switch-to-buffer` in the area showing any buffer there, as Emacs does** (it shows the buffer
  in the side window and clears its dedication): this ADR differs from Emacs here, by the
  author's rule. The author asked for
  the area to hold pages only, with other buffers going to the tree.
- **The share kept only for the running instance, as `*Spaces*`'s width is (ADR 0131):** the author
  asked for it to be kept across restarts. The state directory already holds the theme the same
  way.
- **A share for each mode:** the author asked for one, shared.
- **The bottom window split in half, as `C-x 2` splits it** (Q2 (a)): the bottom pages would get
  ever fewer rows while the top kept half; shared rows, as Emacs's side slots, run out evenly.
- **A new page split off the selected area window:** the selection is rarely in the area, so the
  result would depend on where the person last clicked.

## The author's answers (2026-12-06, through the orchestrator)

- **Q1.** `C-c t w` toggles the area; whitespace moves to `C-c t W`, and whitespace cleanup to
  `C-c t C` (confirmed with the clash known).
- **Q2.** A new page goes at the bottom, the area's rows shared evenly, as Emacs's side slots.
- **Q3** (the orchestrator's call). A page's new window goes to the area and is selected, as
  today: it is often a sign-in.
- **Q4.** `browser-open` goes to the area too: every web page goes there.
- **Q5** (replaced 2026-12-07). `C-x 1`, `C-x 2` and `C-x 3` in an area window act inside the
  area: the person splits it freely, and `C-x 1` makes the window the area's only one. On
  2026-12-06 the author chose Emacs's refusals; on 2026-12-07 they found them too restrictive.
- The `C-x 1` rule matches Emacs only with `no-delete-other-windows` on the side windows, and the
  redirect of a buffer that is not a page differs from Emacs's `switch-to-buffer`, as noted above.

## As built

### PR 1 (2026-12-06, #872)

The area in oso-core (`editor/windows/area.rs`, `frame/splits/stack.rs`), as decided, with these
points:

- The area is at least `AREA_LEAST` (24) columns whatever its share, and at most 9/10 of the
  frame (`AreaShare::MOST`). The tree's windows at the right take the divider beside it.
- A window's use, for the window used least recently, is its last selection or its last new
  page, counted in the area.
- While an area window is selected, the tree's commands called from the host (a split, `C-x 1`)
  act on the tree's window selected last, as for the side window; only the person's `C-x 1`,
  `C-x 2` and `C-x 3` are refused there.
- The mode swap and the area's layout as data for a restart moved to PR 4, where they are used.

### PR 2 (2026-12-06)

New pages go to the area (`App::place_in_area`, `app/browser/other.rs`):

- `open_page_in_other_window` (`F`, a page's text), `open_page_in_area` (in place of
  `open_page_in_split`: `browser_show`, an address in a native session's reply), a page's new
  window, an extension's page, `W`'s file page and `browser-open`. A judge's pages keep their
  rules in the tree: the judge's window and the other window leave the area's windows out.
- **`browser-open` selects its page's window,** the orchestrator's call (2026-12-06), as the
  person asked for that page directly, as `C-x C-f` selects what it opens. The author may switch
  it to the selection staying.
- The echo area adds ` in place of NAME: no room for another page` when a page took another's
  window, withheld when that page was, and `; the frame is too narrow for the browser area`
  when the area has no cells.
- `state` marks an area window `"browser_area": true`. An agent's `delete-window` in the area is
  refused: "closing a page in the browser area is the person's".
- `browser_show`'s refusal when the page did not open no longer speaks of a window to split.

### PR 3 (2026-12-06)

The toggle and the width (`commands/area.rs`, `app/browser/area_file.rs`):

- `window-toggle-side-windows` on `C-c t w`, "browser area" first in the toggles menu's Basic
  group, `global-whitespace-mode` on `W` and `delete-trailing-whitespace` on `C`. Showing the
  area again keeps the selection where it is.
- `browser-area-wider` and `browser-area-narrower` move the border by 3 columns times the count,
  on `C-S-h` and `C-S-l` (`C-H` and `C-L` in oso's notation) in the page keymap, and oso keeps
  both from a page in a field or not, as it keeps `C-x`.
- **Both are `Person`, not `Look`.** "Have `enlarge-window-horizontally`'s reach" and "No agent
  can toggle or resize the area" could not both hold, since the channel runs `Look` commands; the
  second rule is kept, as the width is the person's and written to disk. For the same reason the
  agent channel refuses `enlarge-window-horizontally` and `shrink-window-horizontally` while an
  area window is selected ("the browser area's width is the person's"); `C-x ^` and `C-x -`
  there change only the area's rows and stay `Look`.
- `oso/browser-area` holds the share in ten-thousandths, one number on one line. One thread
  reads it at the browser's start and then writes the newest share the person set. The host
  takes the read after each event and before a page is placed, while the area has not shown; a
  read not done by the area's first showing is dropped, as decided.

### PR 4 (2026-12-06)

The spaces modes' areas and restarts (`editor/windows/area_modes.rs`, `carry/area.rs`):

- `BrowserArea` is the area of the side out of the frame, kept in the spaces' switch beside its
  tree, and swapped by `Editor::swap_area` once the tree's swap went through. A window whose page
  was killed while its side was away leaves the area when it comes back.
- The area's layout as data is `AreaLayout` (`Editor::area_layout`, `Editor::set_area_layout`):
  its page buffers top to bottom, a `Tiling` of them, the selected one's place, and whether it
  was hidden. A layout that is not one run down of exactly the pages left shares their rows
  evenly, and its selection is not taken.
- The state's `area` holds the windows as buffer ids of the state, as the tree's windows do,
  not as names. It never refuses a restart: an area this build cannot read is left out and
  logged, as the reviews and the native windows are.
- No e2e flow carries the area: the e2e builds have no browser, so a page entry comes back as
  `*scratch*` there and no area is laid out. The restart was checked in the app with the
  browser instead (`oso-restart` with pages in the area), and the carry tests write and read the
  field. #877 already left the area's windows out of the tree's in the state.

## Amendment (2026-12-07): splits in the area

The author found Q5's refusals too restrictive and chose, on 2026-12-07, to let the person split
windows freely inside the area. Everything else above stands: new pages stack, the least
recently used window takes a page when there is no room, `C-x 0` on the area's last window
hides it, `C-x 1` in the tree keeps it, the width keys and the toggle.

- **The area stays a column at the frame's right, outside the tree.**
- **`C-x 2` splits the selected area window above/below, and `C-x 3` splits it left/right,** as
  in the tree, with the same least sizes. The new window shows the same page and is selected.
  Windows split off inside the area show pages only: a buffer that is not a page goes to the
  tree's window selected last, as before.
- **`C-x 1` in an area window makes it the area's only window.** The tree is left alone. An
  agent's `delete-other-windows` there is refused, as its `delete-window` is: the area's pages
  are the person's to close.
- **New pages still go below everything in the area,** across its whole width, the area's top
  rows shared evenly and the person's splits inside them kept. The room for one more counts the
  rows each top row needs (columns side by side take the rows of the tallest). With no room,
  the window used least recently anywhere in the area takes the page.
- **`C-x ^`, `C-x -`, `C-x +`, `windmove` and `C-x o`** act inside the area as in the tree.
  `C-x {` and `C-x }` resize among the area's columns in a window beside another of the area's,
  the share kept, and move the area's border in a window across the area's width, as before.
  `C-S-h` and `C-S-l` always move the border; the area's width counts all its columns, and it
  keeps the narrowest a split leaves each of them. The agent's refusal of
  `enlarge-window-horizontally` and `shrink-window-horizontally` in the area stays as it is.
- **Two of the area's windows trade places** with `windmove-swap-states-*`; a window of the
  area and one of the tree never do ([ADR 0235](0235-swapping-windows.md), amended).
- **A killed page's windows** leave the area, and its windows share the rows evenly again, as
  before.
- **A restart carries the area's whole layout,** not only one run down. The state's format is
  unchanged: `carry/area.rs` already read any layout that holds the area's windows. An instance
  from before stacks such a layout, its rows shared evenly, as it does with any layout it does
  not take.
- **Public API (oso-core):** `Editor::split_area_window(&mut self, Way, bool) -> Result<WindowId,
  TooSmall>` and `Editor::delete_other_area_windows(&mut self) -> bool`, which `C-x 2`, `C-x 3`
  and `C-x 1` call while an area window is selected. `Editor::split_window` and
  `Editor::delete_other_windows` still act on the tree from the area, as the host's callers
  expect (PR 1, "As built").
- **No e2e flow,** as for PR 4: the e2e builds have no browser to make a page. The unit tests
  split, select, resize, swap and carry the area; the person's flow is checked in the app with
  the browser.

## Amendment (2026-12-13): `C-x 0` keeps the selection in the area

The author reported that `C-x 0` in the browser area left the area. With two or more area
windows, `C-x 0` in one deleted it and the others took its rows, but the tree's window selected
last was selected, even right after `C-x 3` inside the area. The Decision said where the
selection goes only when the area hides. The author chose, on 2026-12-13, to keep it in the
area, as the 2026-12-07 amendment has the other window commands act inside the area as in the
tree.

- **`C-x 0` in an area window that leaves others in the area selects one of them:** the one
  selected most recently, or, when none of them was ever selected (pages placed by links), the
  one used most recently, that is selected or given a page last.
- **`C-x 0` on the area's last window** hides the area and selects the tree's window selected
  last, as before. `C-x 0` in a tree window never selects an area window, as before.
- **Emacs differs:** its `delete-window` from a side window selects a main window, since
  `get-mru-window` skips dedicated windows and side windows are dedicated (probed with `emacs -Q
  --batch`, 32.0.50). Emacs refuses to split a side window, though, and the area takes splits.
- **The toggle's key:** "Toggling: `C-c t w`" and the bullets that name `C-c t w` above predate
  ADR 0253, which moved the toggle to `C-c w q`; each now says so.
- **No public API change:** `Editor::delete_window` keeps its signature. **No e2e flow,** as
  for PR 4: the e2e builds have no browser to make a page. Unit tests cover the selection.

## Amendment (2026-12-28): `C-x b` lists pages, and `C-x k` keeps the windows

The author decided two things on 2026-12-28. The details under each are this ADR's, settled with
the orchestrator, where they are not marked as the author's.

### `C-x b` in the area

**With a window of the area selected, `C-x b` lists web pages only** (the author, 2026-12-28): the
pages of all spaces, those of the space in front first, the others after them. No file, recent
file, session or terminal is listed. Elsewhere `C-x b` is as it was, and `C-x C-f` in the area
still opens at the left. "Showing a buffer in the area" above still holds for every other command.

- **The order:** in each of the two parts, as `C-x b` has buffers: the pages no window shows, the
  most recently used first, then those a window shows. The current page is the last of this space's,
  so `RET` with no other page here stays, and never takes another space's page.
- **What is listed:** the person's pages that a side has. An agent's own page and the calendar's
  are not, as no side has them.
- **A row** of this space's page is as before. Another space's says `web page · NAME` and then its
  security, with `spaces off` and `no space` as names too. A name is cut at 24 cells. One that
  starts as a word of a page's state does, such as `https`, or that holds `·`, is said as `another
  space`, so that no row can be made to read as a secure page's.
- **A typed name that is no page** is refused, and `M-RET` makes no buffer: a new one would show
  at the left.
- **Another space's page chosen** is this space's too from then on, as `RET` in the list of every
  page makes it ([ADR 0253](0253-a-browser-area-for-each-space.md)).
- **The preview** draws in the area's selected window, where `RET` shows the page, not in the
  tree's: the page buffer's text, its title and address. A page only looked at is not loaded, and
  no space gets it ([ADR 0232](0232-c-x-b-previews-in-the-window-behind.md), amended).

### `C-x k` of a page

**A page the person kills no longer takes its area windows with it: each window that showed it
stays, and shows the page it showed before. With no page to show, the window closes, as before**
(the author, 2026-12-28). This replaces, for the person's kill, the rule of 2026-12-06 above, "A
page buffer killed (`C-x k`, …) takes its area windows with it", and "A killed page's windows leave
the area" of the amendment of 2026-12-07.

- **What the window shows:** the latest page it showed before that this space still has; else this
  space's page used last; else it closes.
- **A page another window of the area shows is passed over** in both steps. This is our reading,
  not the author's words: that page would show only dimmed, as "Shown in another window".
- **A page saved before a quit and not opened since is passed over** when the page used last is
  looked for: it would load with nobody having asked for it. `C-x b` lists it.
- **Two windows on the killed page** never both take one page. The selected window chooses first,
  then the others in the area's order; one that finds none closes.
- **Which kills:** the person's, whether the page is in the selected window or not: `C-x k`, the
  `y` to its question. A sign-in window or another page's new window killed so follows the rule as
  well. `C-u q` kills no page: `q` is no key of a page, and `quit-window` from the area acts on the
  tree's window ([ADR 0245](0245-q-deletes-a-window-made-for-display.md)), which shows none.
- **Which kills keep the rule of 2026-12-06:** a page that closes itself, as a sign-in does when it
  is done; a space's close; `k` in the lists of pages; an agent's close of its page.
- **A hidden area** follows the rule and stays hidden. **So do the other sides' areas,** each with
  its own side's pages.
- **A page two spaces have** is killed for both, as a kill has always meant; `k` in the space's
  list takes it from that space alone.

### Where it lives

- **`oso-core`:** `editor/windows/area_pages.rs`, a private module. The host tells the editor the
  person's pages after each event that changes them; a switch of sides forgets them until they are
  told again, so that a kill in between closes the window rather than show another space's page.
- **Public API (oso-core):** `AreaPage` (`buffer`, `elsewhere`, `opened`), `Editor::set_area_pages`,
  `Editor::area_pages`, `Editor::refill_area` for an area out of the frame, and
  `BrowserRequest::OwnPage` and `BrowserRequest::PageKilled`.
- **`oso`:** `dispatch/buffers.rs` makes the list, `app/browser/owners.rs` tells the pages, and
  `Spaces::refill_areas` has the other sides' areas follow a kill.
- **No e2e flow,** as for PR 4: the e2e builds have no browser to make a page. Unit tests drive
  both through their keys, and both were checked in the app with the browser.
