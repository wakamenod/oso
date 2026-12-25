# 0323. A selected page's tells and one-row asks on its overlay

- Status: Accepted (the author, 2026-12-19, through the orchestrator). B2c built (2026-12-19);
  B2d built (2026-12-19); B2e built (2026-12-19); amended by 0313 (a name pill's name is never
  cut), 0328 (the warnings are in the page's header, and a message's chip starts at the page's
  first row) and 0299 (a message's chip and the keys tell's come and go with a toast's motion)
- Date: 2026-12-19

## Context

ADR 0301's step B2 removes the echo row under `[ui] messages = "toast"`. B2a and B2b moved keys
in progress and isearch off the row for windows that show text. A selected web page still
sends everything to the row:

- its messages and errors, as ADR 0315's Q7 chose, since a float over a page freezes it into a
  snapshot (ADR 0313, B3c);
- keys in progress and the hint letters' line;
- its one-row asks: find in page, and any other text, number, passphrase or question of the
  person's own with no list (ADR 0315, step 9);
- the frame's warnings, which ADR 0313's chip amendment left on the row.

Floats over a live page wait for ADR 0313's section 3 B: a second Metal layer, its L6 spike and
an ADR of its own. That is large and uncertain. ADR 0313's L3 is built: `OsoOverlayView`, a
native view just above a page's view that takes no event, shows a dim and chips, pictures oso
paints in its own font. Its spike found no cost in frame pacing with two chips and the dim.

The author chose (2026-12-18, through the orchestrator, ADR 0301's plan D1 (a)) to carry a
selected page's tells as more L3 chips, and its one-row asks as a native line at its bottom,
so that B2 goes ahead without L6. They chose (D2 (a)) the text `✕` for an error's mark in a
page chip, as sprites belong to oso-render and a chip is painted by oso's text system.

## Decision

Everything here holds under `[ui] messages = "toast"` only, and only while the selected window
shows a page and no buffer float is open. Under `"echo"`, a page keeps the echo row as today.
Nothing here covers a page with oso's frame: each piece is a chip on the page's overlay, so the
page keeps painting and takes its clicks, wheel and pointer as before.

### 1. A message's chip (B2c)

- **What:** what a toast would say: a message or an error. The next key clears it, as it
  clears a toast.
- **Where:** at the page's top right, a cell in from the side, a row under the status chip, so
  that both read as one corner.
- **Look:** a toast's: the float's fill, an edge one pixel wide in `FloatEdge`, a cell of
  padding a side, up to half the page's width or 30 cells, two rows at most, cut with `…`. It is
  painted into the chip's picture, so it needs no native border.
- **An error:** its edge in the error face, and `✕ ` before its text in the error face (D2).

### 2. The keys tell's chip (B2c)

- **What:** keys in progress, an undo's progress and the hint letters' line (`Hint: AB`), which
  says what is typed, as keys in progress do.
- **Where:** at the page's bottom left, a cell in, above the ask line while one reads.
- **Look:** a toast's, never an error.

### 3. The frame's warnings (B2c)

- They go at the start of the status chip, in the warning face, before the frame's marks, as
  they go at the start of a header's right group (ADR 0300). The status chip keeps its order of
  giving way (ADR 0313, section 1).

### 4. The ask line (B2d)

- **What:** a one-row ask that reads on the echo row today (ADR 0315, step 9): the label, the
  answer with its caret, what an input method composes, underlined, the message (`[2/9]`) and,
  where there is room, the keys (`C-s next  RET stop  C-g leave`).
- **Where:** at the page's bottom, a cell in from each side, a row tall, as B2b's search card
  is. A page has no cursor that the line could cover, so it does not move.
- **Look:** a card's panel, as the search card's: the float's fill and edge, its text in the
  prompt's faces. It is a chip painted again whenever its text, caret or composition changes.
- **Keys and the input method:** keys still go to oso while the ask reads, as now. Its cells
  are the prompt's layout in `oso-core`, as the echo row's are today, so the input method's
  cursor area and its composition's layout come from them, and `get-state` and the agent
  channel's screen give the same prompt cells from that place.
- **Everything else holds:** a request, a list, a date and a draft stay floats; the key list
  after a prefix stays a float that freezes the page; ADR 0315's step 9 rules on which asks
  read on one row are unchanged.

### 5. Placement and drawing

- `oso-core` places each piece in cells inside the page's window, as it places a toast and the
  search card, so drawing, the input method and the dev state share one geometry. The host
  turns those cells into chips over the page's view, beside the status chip and the dim.
- The chips change after the frame that changes them, as the status chip does today, and the
  window layer is asked only for a chip that changed.
- **Captures** (the dev socket's screenshot and the agent's picture of the screen) draw these
  chips over the page as the window shows them, so checks and agents see what the person sees.
  What a message withholds is withheld as on the echo row (ADR 0063).

### Performance

- A message, a tell or the warnings repaint one chip when they change, as the status chip
  does. The ask line repaints at each key while it reads: one row of shaped text into a picture
  the size of the line, then the layer's contents set.
- Budget: typing in find in page keeps the key-to-frame time of typing on the echo row today,
  measured with `take-timings` in a dev run before and after; `just perf`'s thresholds do not
  change.

## Questions for the author (recommended answer first)

1. **The frame's warnings over a selected page:** (a) at the start of the status chip
   (recommended); (b) a chip of their own at the page's top left; (c) the echo row stays while a
   page is selected, which B2e then cannot remove.
2. **The ask line's place:** (a) at the page's bottom, as the search card (recommended); (b) at
   its top, under the status chip, nearer the page's own find bars.
3. **Captures:** (a) the screenshot and the agent's picture draw these chips (recommended); (b)
   they leave them out, as they leave the status chip out today.
4. **The hint letters' line:** (a) the keys tell's chip (recommended); (b) a message's chip, as
   it is a message today.

### Answers (the author, 2026-12-19, through the orchestrator)

1. The frame's warnings go at the start of the status chip.
2. The ask line is at the page's bottom.
3. The screenshot and the agent's picture draw these chips.
4. The hint letters' line shows in the keys tell's chip.

## Changes to accepted ADRs

- **0315,** "Over a page", items 4 and 5, its answer to Q7 and step 9's "Floats over a live
  page wait for ADR 0313's section 3 B …": under `"toast"`, a selected page's one-row asks read
  on its ask line and its messages show as chips over the live page, and 0301's step B2 goes
  ahead. Under `"echo"`, they hold as written.
- **0313,** section 1's "one-row asks such as the find, and ADR 0301's messages, go on the
  echo row, not in the chip", FQ2's settlement, and the chip amendment's "The warnings stay on
  the echo row": under `"toast"`, these are chips over the page, and the warnings start the
  status chip (Q1).
- **0314,** section 2's "A message while the selected window shows a page stays on the echo
  row … ADR 0301's step B2, which removes the row, waits for floats over a live page": under
  `"toast"`, it shows as a chip over the page, and B2 no longer waits.
- **0301,** as 0315 changed it ("while the selected window shows a page, the message goes to
  the echo row"): under `"toast"`, to the message's chip.

## REVIEW.md gates

- **The input path** (B2d): keys and the input method while the ask line reads. Its e2e flows,
  for prompts and find in page, run in CI.
- **The control socket and the agent channel** (B2d): the same prompt cells from a new place;
  nothing new is reported.
- No `unsafe` is expected: an edge and a panel are painted into a chip's picture, and the
  overlay already shows several chips. If a native border or an ordering of layers is needed,
  that is an `oso-platform` `unsafe` gate.
- No dependency, process, file writing or asset.

## Pull requests

1. **B2c:** the message's chip, the keys tell's chip, the warnings in the status chip, and
   captures. The chip painter learns two rows and an edge.
2. **B2d:** the ask line, the input method's cells from it, and `get-state`'s and the agent
   screen's prompt cells.
3. **B2e** (ADR 0301): the echo row removed under `"toast"`.

## Consequences

- Under `"toast"`, nothing a selected page says or asks needs the echo row, so B2e can remove
  it everywhere, and a page gains its row back.
- The page stays live while a message shows and while find reads: its marks and scroll show as
  it draws them.
- Chips are pictures, not oso-render panes, so their look is copied, not shared: a change to a
  toast's or a card's look must be made in the chip painter too. A test compares their
  geometry.
- The ask line repaints a picture at each key, which costs more than drawing a row in oso's
  frame. The budget above checks it.
- Floats with rows over a page (the key list, the address prompt, completion) still freeze it
  until section 3 B.

## Alternatives considered

- **Wait for section 3 B (L6)** before B2c to B2e. Rejected: it is the largest and least
  certain step, and nothing in B2 needs a float with rows over a page.
- **Freeze the page for asks** (the plan's D1 (b)): find in page would lose its live marks
  while one types, which ADR 0315's Q7 chose against.
- **A header row shown over the page while an ask reads** (0315's Q7 (c)): it resizes the page
  at each ask, which makes it lay out again.
- **The status chip carries the message** (ADR 0313's FQ2 (a)): one chip for state and
  messages mixes what lasts with what the next key clears, and a two-row message would make
  the status chip jump.

## As built

### B2c: the tells as chips (2026-12-19)

- **One toast, two drawings.** Over a selected page under toasts, the frame's toast code places
  the toast as it places any: in the page's text less its first row, the status chip's, a
  message at the top right and a tell at the bottom left, a column in, its rows wrapped as a
  toast's. That is the draw module's placement, as for every toast, not `oso-core`'s, as
  section 5 put it; B2d's ask line is placed in `oso-core`, as it gives the input method its
  cells. The frame draws this toast under the page's view, where only a capture sees it, and
  its panes do not count as covering the page, so the page stays live (Q3). The page's dress
  takes the same cells and rows, and the overlay shows them as a chip at their pixels.
- **The chip** is a picture of the toast's panel: the float's fill, an edge one device pixel
  wide just inside its outline, in `FloatEdge` or for an error in `EchoError`, its corners
  rounded by half a row as a float's are, and its rows a cell in. An error's mark is `✕ ` in
  the error face (D2). The overlay shows it beside the status chip. A message's chip starts
  where the status chip ends, a quarter row below its toast's cells, as the status chip stands
  a quarter row off the page's top: at its cells it covered the status chip's last pixels, as
  the window showed and oso's own frames, which leave the status chip out, could not.
- **Repainting.** A page's chips are painted again and set in one call when either changes,
  since the window layer takes a page's chips as one list: a message repaints the status chip
  too, one row of shaped text, where the Performance section said one chip.
- **The hint letters** are said with `Editor::echo_as_tell`, a message that
  `Status::echo_is_tell` reports as a tell, so they show in the keys tell anywhere (Q4).
- **The warnings** leave the echo row for a page's window under toasts, and the selected page's
  status chip starts with them, in the warning face (Q1).
- **Captures** draw the toast as the frame does, over the page's snapshot. The status chip is
  still not drawn in them, as before.
- **Public API:** `Editor::toasts` and `Editor::echo_as_tell`. No `unsafe`, dependency or
  asset; `get-state`'s `echo` and the agent channel are unchanged.

### B2d: the ask line (2026-12-19)

- **The line** is the page's bottom row, two cells in from each side, its panel a cell wider, as
  the search card's. `Editor::prompt_on_ask_line` says whether the innermost prompt reads
  there. The prompt's layout is on those cells, so the input method's cursor area, what it
  composes, `get-state`'s prompt region and the agent's screen follow from it.
- **The chip** is made of the panes the frame draws of the ask under the page's view, so the
  window and a capture say the same: the label, the answer as scrolled, its cursor's box, a
  region, a default, a message and the keys. Each character that is not ASCII is placed at its
  own cell, so the box and a composition's underlines are where the input method is told they
  are. A passphrase reaches the chip as its stars. `Debug` of what the chip holds leaves the
  typed text out.
- **The page stays live:** the ask's panes do not count as covering it. A list still does.
- **A message while an ask reads** shows as its chip, and the ask stays. B2c, as merged, hid an
  ask on the echo row until the next key while a message's chip showed; a test now opens both.
- **A tell** goes above the line while an ask reads.
- **End-to-end flows (a correction).** "REVIEW.md gates" says B2d's flows for find in page run
  in CI. They cannot: the end-to-end builds have no browser, so no flow opens a page. Unit
  tests cover the line's cells, the input method's area and composition, the chip's contents
  and its picture. One run in the running app, in front, showed the chip over a live page with
  a search's count, a composition, an error's chip and a tell, and the input method's area at
  the composition's first cell. The flows for isearch, for prompts in ordinary windows and for
  the input method are unchanged.
- **The budget**, typing in find in page, dev builds, one run of 80 keys each: the key-to-frame
  median was 1.99 ms on the echo row before B2d and 1.78 ms on the ask line, p95 2.25 and
  1.92 ms. `take-timings` stops when the frame is presented, and the chip is painted just after
  it, so those leave the chip out. Painting the chip's picture, timed alone with optimisation
  on, takes a median of 0.16 ms at scale 1 and 0.29 ms at scale 2 (0.93 and 2.60 ms in a dev
  build). Handing the picture to the window system is not measured.
- **Public API:** `Editor::prompt_on_ask_line`. No `unsafe`, dependency or asset.

**A page too narrow for the line (decided for B2e).** The line needs a page 48 columns wide, a
prompt's float's 44 and its margins. On a narrower one, an ask reads on the echo row, as before
B2d, but B2e removes that row under `"toast"`. The author chose (2026-12-19) that the line takes
a narrower page too: the label is cut with `…`, the answer keeps at least 8 cells and the keys
are left out, so the page stays live and nothing moves. Not chosen:

- The frame's bottom row comes back while such an ask reads: every window is resized at each
  ask.
- The ask is a float there: the page freezes into a snapshot while one types.

### B2e: the ask line with no echo row (2026-12-19)

- **A narrow page has the line,** as decided above. The label is cut only where the answer would
  have less than 8 cells, with a blank after the `…`; where no letter has room beside the `…`,
  the label goes, and on a page of 10 columns, the narrowest a split leaves, the answer has the
  line's 6 cells. A message such as `[2/9]` shows only where it has 5 cells past those 8.
- **A question is never cut** (the author, 2026-12-19): one whose whole text and keys the line
  does not hold opens as a float, which freezes the page until it is answered, as a long one
  does on a wide page. Cut, it could hide what one agrees to. A text's label that a page of 48
  columns or more does not hold in its share still opens as a float too, as before.
- **A search over a page,** which `C-M-s` or `M-x isearch-forward` begins, read on the echo row.
  Its card is now on the ask line, in the same chip, and what an input method composes in it is
  drawn and placed there.
- **A page of two rows** has the status chip on one and the line on the other. A message or a
  tell takes the line until the next key then, as a message took the echo row; the ask comes
  back with the key.
- **Older faults a narrow page showed,** found in the running app and fixed here:
  - Under cards, on a page less than 34 columns wide, the toast that the frame draws under the
    chip was on the editing area's grid and stuck out over the window to its left. From B2c.
  - While a prompt reads on the line, the page has its name pill, and the pill's end was cut
    with no mark, leaving `n` of `not secure`. From ADR 0313's L3, whose section 1 says that
    the security never gives way. Now the name does, cut from its start as a site is, then left
    out; the words are cut, with `…`, only where they have no room alone.
  - An answer that a composition had scrolled stayed scrolled once it fitted again, its start
    out of view. Older than toasts, and in any prompt: a prompt's view now leaves no blank cells
    after its answer that its start could have.
- **Public API:** unchanged. No end-to-end flow opens a page, as B2d says; unit tests cover the
  line's cells, the cut, the search, the page of two rows and the three faults.
