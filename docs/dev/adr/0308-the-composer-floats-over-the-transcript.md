# 0308. The composer floats over the transcript, with a send mark, key hints and a draft pill

- Status: Accepted (the author, 2026-12-13, through the orchestrator): Q1 (b), reversing ADR
  0170's choice of a dock over a float; Q2 to Q5 (a); Q6 (b); Q7 to Q10 (a), of which Q10 was
  reversed: the composer does not move (the author, 2026-12-24, ADR 0299). The public-API
  signature is approved when the implementing PR reaches it. PRs 1 to 3 as built (2026-12-15),
  below. "The draft is not carried" amended by ADR 0165's "Drafts across `oso-restart`, as
  amended" (2026-12-15), below. Q9's rows amended by "A row between the end and the float, as
  amended" (2026-12-15), below. "A mark of the rows below the view, as amended" (2026-12-15),
  below. "Point stays above the float, as amended" (2026-12-15), below. Q2, Q3 and the footer's
  and the words' places amended by "One row under its text, as amended" (2026-12-19), below. A
  waiting request's line by "A request in the row, as amended" (2026-12-19), below, and answered
  from the composer by "An approval answered from the composer, as amended" and "A plan answered from the
  composer, as amended", below. Amended by 0374 (a shell
  command's edge, mark and row), and by 0326 and 0373
  (the edge's accent and width while the composer has the keys) and by 0327 (2026-12-20: its width, and
  what the row above it and the mark of the rows below say). "A mark of the rows below the view, as
  amended" amended by "The mark is an arrow alone, as amended" (2026-12-20), below. `C-x o`, and what
  `C-v` and `C-M-v` scroll from the composer, by "Between the composer and the conversation, as amended"
  (2026-12-19), below. "A request in the row, as amended" amended by 0353 (2026-12-24): the line is the row
  above the float, and the footer stays in it, and in place on 2026-12-25: a questions' title no longer
  says its key. What the composer's chords allow is read without a wait, by 0315's "A going takes no wait, as
  amended" (2026-12-25); their own quiet wait stays.
  Q5 by "Called and put away, as amended" (2026-12-29), below.
- Date: 2026-12-13

## Context

The author asked for more of romacs' agent UI after ADRs 0304–0307 (2026-12-13, through the
orchestrator): the floating composer with its `↪ steer` mark and key hints (survey screenshot
`03-floating-composer.png`), and the draft pill left when the composer is hidden
(`04-draft-pill.png`). The author asked for them to be designed together with ADR 0303's steering
and ADR 0305's send words, in ADR 0299's one float style. romacs is GPL-3.0, read for ideas only.

romacs' composer is a glass card floating over the chat's bottom edge. Its header has the
session's chip, a state such as `↪ steer`, a mode badge, and key hints. Its rim takes the mode's
colour. `ESC` hides it, and a hidden draft leaves a pill: `draft (93 chars) · type or g to
resume`. In the survey's screenshot that pill covers the chat's divider, which hides that line's
keys.

### What oso does today

- **The composer is a docked window,** an editable buffer whose rows the host gives up at its
  bottom, from 1 to 10 rows (ADR 0170). ADR 0170 chose a dock over a float because floats cover
  text, are not windows, and take no editing (ADR 0170, "Alternatives considered").
- **Its rect is carved from the host's,** so no pane on the tiled layer overlaps another
  (ADR 0170, "Drawing"; ADR 0061). The docks go top to bottom: strip, card or request line,
  composer. The footer row is under them.
- **It is drawn with two rules,** one above and one below its text, in `Face::Prompt`, and `›`
  in its gutter on the first row (`app/draw/tiled/composer.rs:1-23`, `:42-63`).
- **There is no hiding it.** `C-c C-o` goes back to the transcript and leaves the composer in
  place (`commands/agent_sessions/composer.rs:153-154`). `i` goes to it (`:161-162`). Its rows
  go only when the host is short (the modeline says `docked hidden`), or when the request's line
  takes an empty composer's place (ADR 0182).
- **The footer** is a drawn row under the docks: the mode and its key at the left, and the
  model at the right (`app/draw/tiled/footer.rs:1-9`).
- **ADR 0299 (accepted)** gives every float one frame: radius 8 pt, a 1 device-pixel edge in
  `Face::FloatEdge`, one shadow, and a fill by role (`BgPrompt` for prompts). It also gives the
  open motion. **ADR 0298 (accepted)** makes each tiled window a card.
- **ADR 0304 and 0305 (proposed)** say the session's state, and what `C-c C-c` does, on the
  composer's edges.

## The author's answers (2026-12-13)

Through the space's orchestrator:

- **Q1 (b):** the composer is a real float over the transcript's last rows, as in romacs. This
  reverses ADR 0170's choice of a dock over a float, and the author decided it knowing that.
- **Q2 (a):** the prompt's fill, `BgPrompt`.
- **Q3 (a):** the edge takes the mode's colour, and is `FloatEdge` in manual mode.
- **Q4 (a):** the five send marks.
- **Q5 (a):** `C-u C-c C-o` hides it; `i` or `C-c C-o` brings it back.
- **Q6 (b):** the draft pill is a small float over the transcript's last row, as in romacs. This
  was not the recommendation (the footer row); the author accepts that it covers a row.
- **Q7 (a):** only the composer floats. The strip, the request line and the footer stay carved
  rows under it.
- **Q8 (a):** the host's text width, less a cell on each side.
- **Q9 (a):** while following, blank rows under the last row keep the newest row above the float.
- **Q10 (a):** the float rises when it comes back after hiding. Reversed before it was built:
  it does not move (the author, 2026-12-24; ADR 0299, "Motion, as amended"). Since 2026-12-29 a light runs
  once round its edge as the person shows it (the author; ADR 0299, "The composer's light").
- **The public-API gate:** the exact signature (the composer's rect in `FrameLayout` and the
  docked-window API) goes to the author through the orchestrator when the implementing PR reaches
  it, and is approved then.

## Decision

### A window that floats (Q1)

- **The composer stays a window, with its buffer,** and keeps everything ADR 0170 gives a docked
  window: it is kept per host buffer and carried by the window selected last; it takes keys,
  selections, the cursor, soft wrap, search and the mark; `C-x o` and windmove reach it; the
  tree's commands act on the host; it is left out of the buffer order; and agents are kept out of
  it.
- **Only its place changes:** its rect is no longer carved from the host's. It lies over the
  host's text area, at its bottom, on `Layer::FLOAT`, in ADR 0299's frame: radius 8 pt, a
  1 device-pixel edge, the float shadow, and the `BgPrompt` fill (Q2).
- **Its size:**
  - The width is the host's text width less one cell at each side (Q8).
  - The height is its text's rows (1 to 10, as today) plus its two edge rows.
  - It grows and shrinks as its text does.
- **What it floats over:** the transcript's text rows only. The strip, the card or request line,
  and the footer stay carved rows under the host's text, in that order, so the float stands
  above them (Q7).
- **The transcript's end stays readable** (Q9):
  - While the window follows the end (ADR 0165, "Following the end"), the view keeps blank
    rows under the transcript's last row, as many as the float is high, so the last row shows
    just above the float.
  - Once the person scrolls up, the float covers the rows under it, as any float does.
  - `M->` goes back to following.
- **A short host:** when the host keeps fewer than 4 text rows above the float, the float hides
  and leaves its pill (below), as ADR 0170 hides docks.
- **Input and the mouse:** a click in the float selects the composer, and a click in the
  transcript selects the transcript. The wheel scrolls the window under the pointer: the
  composer over the float, the transcript elsewhere.
- **Motion** (Q10; reversed on 2026-12-24, so the float never moves, and amended on 2026-12-29: ADR 0299,
  "The composer's light"): the float rises as ADR
  0299 has it when it comes back after `C-u C-c C-o`, or after a short host gave it up. It does not move when the session's buffer is shown in a
  window, as it is then part of that window.
- **Its edges carry words:** ADR 0304's state words on the top edge at the left, like a legend,
  and ADR 0305's key hints on the bottom edge at the right. The edge is in the mode's colour,
  `FloatEdge` in manual mode (Q3). The rules go.

  ```
   … the transcript's rows …
   ╭─ ⠹ working 1m 32s · Bash · C-c C-k interrupts ─────────────────────╮
   │ ↳ also rename the helper                                           │
   ╰──────── C-c C-c steers · C-u C-u C-c C-c queues · C-u C-c C-c interrupts ─╯
   ▸ Tasks (2/5)  [/] Run the tests                          C-c C-t list
    ⏸ manual mode on (S-TAB to cycle)                             opus-4-5
  ```

### The send mark (Q4)

The gutter's mark on the first row says what `C-c C-c` will do, in the face of its kind:

| Mark | `C-c C-c` … |
|---|---|
| `›` | sends (idle) |
| `↳` | steers into the turn under way (ADR 0303; the same mark the steered message has in the tail) |
| `⏸` | queues: behind the person's messages, a slash command, a CLI that cannot be steered, starting or ended |
| `✎` | puts back a queued message being edited |
| `?` | answers the request that waits (ADR 0182) |

The mark and ADR 0305's words come from one function, so they cannot disagree.

### Hiding it, and the draft pill (Q5, Q6)

- **`C-u C-c C-o`** goes back to the transcript and hides the float. Its buffer and text are kept.
  `i` in the transcript, or `C-c C-o` there, brings it back with point where it was. `C-c C-o`
  without the prefix keeps today's meaning.
- **A hidden composer with a draft leaves a pill** (Q6, the author's choice): a small float of one
  row over the transcript's last row in view, at the right, above the carved docks, in ADR 0299's
  frame with the `BgFloat` fill:

  ```
   … the transcript's rows …                ╭ ✎ draft · "also rename the…" · 93 chars · i ╮
   ▸ Tasks (2/5)  [/] Run the tests                                        C-c C-t list
    ⏸ manual mode on (S-TAB to cycle)                                          opus-4-5
  ```

  - It covers the part of one transcript row that it stands over. While the window follows the
    end, one blank row under the last row keeps the newest row clear of it, as Q9 does for the
    composer.
  - It is at most half the host's text width. Its first words are cut at 20 cells, with control
    characters as spaces. A secret composer shows only `✎ draft · secret · i`. When it is narrow,
    the first words drop first, then the length. A secret one's word `secret` drops where it has no
    room, so that a narrow window still says that a draft waits, and nothing of it (2026-12-30).
  - A click on it brings the composer back, as `i` does. It takes no other input.
  - It does not move or fade: it shows as the composer hides and goes as it comes back.
  - It shows too when a short host gave the composer's float up (above), as long as the host has
    a text row.
- **An empty composer that is hidden** leaves no pill.
- **When the request's line takes the composer's place** (ADR 0182, an empty composer), the
  float hides as the dock was undocked, and comes back as the request goes.
- **The draft is not carried** over a restart, as ADR 0170 says of the composer's text. This is
  unchanged.

### What agents and sockets see

- The composer stays withheld and left out (ADR 0294, ADR 0170). Its float is one more pane that
  the agent's picture paints over by default.
- The host's area, as `state` and `screen` give it, does not change with the float's height.
- The dev socket's `get-state` gives `composer: {hidden, mark, pill, rect}` for e2e flows. It is
  dev-only.

## Questions

The options as they were put, the recommended first. The answers are in "The author's answers".

1. **Float or card.** (a) A card drawn in its docked rows, covering nothing. (b) A real float over
   the transcript's last rows, as romacs has it. (c) Today's rules.
2. **The fill.** (a) `BgPrompt`. (b) `BgFloat`. (c) The text's background, with the edge alone.
3. **The edge's colour.** (a) The mode's colour, `FloatEdge` in manual mode. (b) Always
   `FloatEdge`.
4. **The send mark.** (a) The five marks. (b) Always `›`.
5. **The hide key.** (a) `C-u C-c C-o`, with `i` or `C-c C-o` to come back. (b) A key the author
   names. (c) No hiding.
6. **The pill.** (a) In the footer row, between the mode and the model. (b) A small float over the
   transcript's last row, at the right, as romacs places it. (c) The pane header's right group.
7. **The docks' order.** (a) Only the composer floats; the strip, the request line and the footer
   stay carved under it. (b) The strip and the line float too.
8. **Width.** (a) The host's text width, less a cell each side. (b) At most 100 columns, centred.
9. **The transcript's end.** (a) Blank rows under the last row while following. (b) None.
10. **Motion.** (a) The float rises when it comes back after hiding. (b) No motion.

## Changes to accepted ADRs

- **ADR 0170, "Alternatives considered"** ("A float at the window's bottom edge: floats cover
  text, are not windows, and take no editing"): reversed for the composer, by the author's Q1.
  The composer is a window that floats over its host's text.
- **ADR 0170, "A docked window"** and "Drawing" ("laid out inside a tiled window ... from rows the
  host gives up"; "Its rect is carved from the host's, so no pane overlaps"): the composer's rect
  lies over the host's text, on the float layer. The strip, card and line keep theirs. Its
  rules go, and its edges carry ADR 0304's and 0305's words.
- **ADR 0170, "Rows"** (the composer's padding rows, D2): the composer has edge rows of its own,
  and a short host hides it rather than giving up its padding.
- **ADR 0170, D3:** the composer is apart from the transcript by its frame and shadow.
- **ADR 0061:** a window's panes may be on the float layer. The tiled layer still has no overlap.
- **ADR 0165, "Following the end":** a window that follows keeps blank rows under the end, as
  many as the composer's float is high.
- **ADR 0182, "The line":** the line stands under the composer's float when both show.
- **ADR 0299, "One style":** the composer takes it, with the prompt's fill.

## Changes to proposed ADRs

ADR 0304's "upper rule" and ADR 0305's "lower rule" are the float's top and bottom edges. 0305's
rule colour is the edge's colour (Q3). 0304 Q1 and 0305 Q1 are answered by this ADR's Q1, and
0305 Q3 by its Q3.

## REVIEW.md gates

- **The agent channel:** none. The composer stays withheld and left out, and its pane is painted
  over. No tool changes. `C-u C-c C-o` is `native-composer-transcript` with a prefix (`Person`).
- **The control socket:** `get-state`'s `composer` (dev builds only).
- **`just public-api`:** `oso-core`'s frame layout lists the composer's rect over its host's.
  `FrameLayout` and the docked-window API (`Window::docked`, `Editor::dock_window`) are approved
  signatures (ADR 0170, "Public API"). Whether the floating place is a new `DockSlot` mode or a
  field of the layout goes to the author with the signature, before the snapshot is regenerated.
- **Not touched:** dependencies, `unsafe`, process spawning, file writing, the trust model.

## Pull requests

1. **The layout:** the composer's rect over the host's text, on the float layer; hits, the wheel,
   the short host, the end's blank rows. Layout tests and the public-API snapshot.
2. **The look:** ADR 0299's frame, edge colour by mode, and the words on its edges (ADR 0304,
   0305). Scene tests and text-grid snapshots.
3. **The send mark,** with ADR 0305's function.
4. **Hiding and the pill:** `C-u C-c C-o`, the pill's float, its blank row while following, the request
   line's place, and `get-state`'s `composer`.
5. **Docs:** `docs/user/sessions.md`, `docs/dev/display-model.md`.

## Verification without window runs on the MacBook

- **Layout tests:** the float's rect over the host's text; 1 to 10 text rows; the short host;
  the strip, line and footer under it; selection and `C-x o` order unchanged.
- **Unit tests:** the mark for each send outcome, agreeing with ADR 0305's words; the pill's text,
  its cut, and the secret case; hide and show keep point and text; following keeps the last row
  above the float.
- **Scene tests (fake atlas):** the float's box, shadow and edge colour per tone at 1x and 2x;
  the words on the edges.
- **Text-grid snapshots:** following, scrolled up, hidden with a pill, and a short host.
- **Sight tests:** `screen` and `state` give no composer rows, and the host's area does not change
  with the float's height.
- **e2e** with the fake `claude` (CI or `just e2e-remote`), covering the input path and the
  rendering pipeline:
  - type, hide, read `composer.pill` from `get-state`, `i`, send;
  - the mark goes `›` to `↳` while the fake's turn runs;
  - a click in the float selects the composer.
- **`verify-in-app` screenshots on the Mac mini** with the orchestrator's OK: the look at 1x and
  2x, light and dark.
- **`perf-remote`:** key-to-present while typing in the composer stays within today's thresholds.

## Consequences

- The transcript keeps its whole height, and the composer reads as a place of its own, as in
  romacs. It says before the key is pressed what the key will do.
- The float covers the transcript's last rows while the person reads above the end. Following
  the end keeps the newest row in view.
- A window may now lie over another window's text. The layout, the hits and the picture learn
  this, which ADR 0170 had avoided.
- The person can put a draft aside, and see by its pill that it waits. The pill covers part of a
  row, which the author accepted.

## Alternatives considered

- **A card in its docked rows** (this ADR's first draft, Q1 (a)): it covers nothing, but the
  author chose romacs' float.
- **A float that is not a window,** as prompts are: it would lose what ADR 0170 gives the
  composer as a window (search, the mark, selection, `C-x o`).
- **`ESC` to hide,** as romacs: `ESC` is Meta's prefix in oso's keymaps.

## As built

### PR 1: the layout and the frame (2026-12-15)

Built on ADR 0315's float scheme, as its step 10 says. The orchestrator chose, on the author's
delegation (2026-12-15), each as recommended: ADR 0304's state words are left to 0304's own
work, so the top edge has none yet; the float's motion waits for ADR 0299's PR 4; and the
width below. What differs from the decision above, or says more:

- **The anchor:** the composer is a card (⑥) of the window that carries it. Its anchor is that
  window's gutter and text, under its header and above the rows the strip, the card or request
  line and the footer are carved from. The float is the anchor less a cell on each side, and its
  gutter and text a cell in from its side edges, so the text is 4 cells narrower than the
  anchor, its gutter among them.
- **A short host:** the float's rows are given first, while the host keeps 4 text rows above it
  and the carved docks their least. With fewer, the float alone hides, and the modeline says
  `docked hidden`, as ADR 0170 has it; the carved docks and the footer stay. A hidden float is
  laid out nowhere and keeps its size and view.
- **The footer** stays under the carved docks while the float is hidden, by a short host or by
  the person, where the host has a row for it.
- **A card that grows** (ADR 0180) leaves the transcript 4 rows above the float, the float's
  rows (3 while a short host hides it), the footer's row and the rows the strip wants. The
  float leaves the host no spare rows, so without the strip's the card's room changed by a row
  at each draw.
- **Following:** while a window is at its transcript's end, it follows with as many blank rows
  under the last as the float is high, or one for the pill of a composer hidden with a draft
  (PR 3 draws it). The end is put in place again as the float grows, shrinks, comes or goes.
  The wheel that reaches the end follows again at once.
- **What a request's reading counts** (ADR 0182, "Reading"): only the rows above the float, as
  it covers the rest. This is stricter than before.
- **Layers:** the float's panel, its text and gutter, and its placeholder are on three layers
  of their own, over the host's panes and its card's edge (ADR 0298) and under every other
  float. They are drawn on the host's grid.
- **Agents:** the composer stays left out of the state. Its float lies over its host's text,
  which an agent may read, so the agent's picture paints the float over, a cell past it on each
  side, whatever it shows.
- **Public API:** `FrameLayout::floated(docked) -> Option<CellRect>` (the float's cells, its
  edges among them), `Editor::set_dock_hidden(host, slot, hidden)` and
  `Editor::dock_hidden(host, slot) -> bool`. `FrameLayout::padding` goes, as no docked window
  has padding now. A layout field, not a new `DockSlot`.

### PR 2: the send mark, the words and the edge's colour (2026-12-15)

- **One function:** `sessions/native/sends.rs` works out what `C-c C-c` would do from the
  queue's rules (`sessions/native/queue.rs`) and the turn: it sends, queues (for the turn's end,
  behind N messages, until the session starts, until it runs again), puts an edited message
  back, or takes nothing as the queue is full. The mark and ADR 0305's words both come from it,
  and a test checks it against the queue's own send in every state.
- **Marks as built:** `›` sends, `⏸` queues (a full queue too), `✎` puts back. `↳` waits for
  ADR 0303's steering, and `?` for a request's answer in the composer, as neither is a send's
  outcome yet.
- **Faces:** `›` is drawn in the float's own face, `⏸` in the prompt's and `✎` in
  `DiagnosticInfo`'s. A theme test checks each reads on the composer's fill in every built-in
  theme: the warning at 4.5:1 or more, the marks at 3:1 or more. The gutter's line-number face
  read at 2.7:1 there in a dark theme, so the send mark does not use it.
- **The words** stand on the float's bottom edge, at its right, a cell in from its corner. Only
  their first part shows there; the rest stay in the placeholder. A secret composer keeps the
  mark it would have, and only its words say that a send takes nothing, `secret` in the warning
  face.
- **The edge's colour** follows the footer's tone: the float's edge face while quiet, then the
  faces of edits, plan mode, auto mode and an alarm, as ADR 0305 gives the footer.

### PR 3: hiding the composer, and the draft pill (2026-12-15)

- **`C-u C-c C-o`** sends `NativeAction::Hide`: the transcript is selected and the float hides,
  its text and view kept, as `Editor::set_dock_hidden` does. `i` and `C-c C-o` in the
  transcript show it again first.
- **The pill** is drawn at `Layer::FLOAT` and `FLOAT_CONTENT`, so the agent's picture paints it
  over as it does every float; a test proves it. Under cards it is on the grid of the window
  that carries its transcript, whether or not that window is selected: no float family's
  anchor is that window (ADR 0315). Its panes have ids of their own, one pair per pill, as a
  window's ids are fixed in number. It names the transcript's key for
  `native-session-compose` as bound. Its words are cut at 20 cells, and its width, padding
  among it, is at most half the text width of the window that carries the composer.
- **A click on the pill** brings the composer back, as `i` does, before a press reaches the
  window under it, while oso holds no input of its own. `native-composer-transcript`, which
  hides it under `C-u`, stays `Person`.
- **Public API:** `NativeAction::Hide`, and `Editor::dock_carrier(host) -> Option<WindowId>`,
  read only: a hidden composer has no cells to find its window by, and the pill stands on it.
- **The dev socket:** `get-state`'s `composer` is `{hidden, mark, rect, pill: {text, rect},
  edges: {bottom}}`, for the selected window's session, while its modeline is not withheld. It
  gives no more of a draft than the pill draws, and none of a secret one.
- **The e2e flow** (`sessions/native/follow.rs`) checks the words idle and while a turn runs,
  the hide, the pill and both ways back. Its window's width is the display's: in one run its
  text area was 46 to 59 columns wide, too narrow for even a short draft's words, so the flow
  takes any of the pill's three widths and checks it is at most half its window.

## The draft across a restart, as amended

Amended on 2026-12-15, the author's choice (ADR 0165, "Drafts across `oso-restart`, as amended"):
"**The draft is not carried** over a restart" no longer holds. `oso-restart` and `oso dev`'s
restart carry a composer's draft to the new instance, which puts it back into the same session's
composer, with point where it was. A composer the person had hidden comes back hidden, so its pill
shows the draft again, drawn as above; a secret one still refuses the restart. Where the session
does not come back, the draft goes to a buffer of its own, `*draft: NAME*`, which shows no pill.

## A row between the end and the float, as amended

Amended on 2026-12-15, the author's choice, through the orchestrator. As first decided (Q9, and
the pill's row in Q6), a window that follows its transcript's end kept as many blank rows under
the last row as the float is high, or one for the pill. The last row then stood on the float's
top edge, and the author read it as touching the composer.

What holds now: while the window follows the end, the view keeps one more blank row, between the
transcript's last row and the float or the pill. The float's height, its place and the 4 rows a
host keeps above it do not change; once the person scrolls up, the float covers the rows under it
as before.

`editor/sessions/docks.rs` carries it out (`ABOVE_END`), checked by the follow unit tests. No e2e
flow asserts the row between, so none changes.

## A mark of the rows below the view, as amended

Amended on 2026-12-15, the author's choice, through the orchestrator. Once the person scrolled a
transcript away from its end, nothing said that more lay below, and the composer's float covered
the rows that would have shown it.

What holds now:

- **When:** a window on a native transcript shows a mark while rows below its view, or under
  its composer's float, are not all blank: never while it follows the end.
- **Where:** a float one cell row high at the right of the transcript's text, on the row above
  the composer's float where the float is over that window, else on the window's last text row;
  to the left of a hidden draft's pill on the same row. As the pill is, it is in ADR 0299's frame
  with the `BgFloat` fill, its edge and shadow drawn in pixels around that one row, so it takes
  no edge rows as the composer's float does (sketched below as the pill is in Q6).

  ```
   … the transcript's rows …
   reply 2 line 31.                                         ╭ ↓ 37 rows · M-> ╮
   ╭─────────────────────────────────────────────────────────────────────────╮
   │ › Write to Claude · C-c C-c sends                                        │
   ╰──────────────────────────────────────────────────────── C-c C-c sends ─╯
  ```

- **What it says:** `↓ N rows`, then the key to the end as it is bound in a transcript
  (`end-of-buffer`, `M->` by default). Narrow, the key drops first, then the word, then the
  count. Its words are in the done sessions' face (ADR 0131) once the transcript grew since the
  window left its end, and in the float's face before that.
- **A click on it** scrolls that window to its end as the wheel does, so it follows the end
  again; it does not select the window or set the mark. `M->` does the same from the keyboard,
  as before. It takes no other input.
- It is a float, so the agent's picture paints it over as it paints every float. In dev builds,
  `get-state`'s `composer` reports it as `below`, its text and cells, beside the pill; the agent
  channel does not.

`draw/tiled/composer/below.rs` carries it out, checked by its unit tests: when it shows, its
place, its narrowing, its face as rows come, its layers and the click. No e2e flow changes.

## Point stays above the float, as amended

Amended on 2026-12-15, the author's choice, through the orchestrator. As first decided (Q9),
"once the person scrolls up, the float covers the rows under it, as any float does". The view
still counted those rows as its own, so the author saw the transcript's cursor on a row under
the float after the wheel: a cursor the wheel, `C-v`, `M-v` or a line scroll leaves goes to the
nearest row in view, and that was the last row, under the float. `C-v` also paged by the whole
height, so the rows under the float were never shown while paging, and `M-r`'s bottom row was
under it.

What holds now, in the window the composer floats over:

- **The rows it sees** are those above the float. The wheel, `C-v`, `M-v`, a scroll by lines and
  the following of the cursor after a command keep the cursor on them, as they keep it inside a
  window's bottom edge.
- **A screen** for `C-v` and `M-v` is those rows, less the 2 of context, so paging shows every
  row in turn.
- **`M-r`** counts those rows for its middle and its bottom.
- While the window follows the end, the rows kept under the last row are unchanged. The float
  still covers rows under it, which the wheel shows by moving the view, and a click on it still
  selects the composer.

`editor/sessions/docks.rs` (`float_rows`, `above_float`) and `editor/view/scroll.rs` carry it
out, and `Editor::rows_seen` gives `M-r` the rows: a public-API line approved with this
amendment. The follow unit tests check the wheel, `M-v`, `C-v` and a moved cursor. No e2e flow
changes.

## One row under its text, as amended

Amended on 2026-12-19, the author's choices, through the orchestrator, from pictures of the app. The
words on the float's bottom edge were drawn over the line of the edge and close over the footer's
row under it, the keys were named three times (the placeholder, the edge and the footer), and the
edge in the mode's colour did not say whether the keys typed go to the composer or the transcript.

What holds now:

- **The footer is inside the float,** one row under the composer's text and above its bottom edge,
  while the float shows and the host has a row for it: the mode and its key, a side question's
  `btw ✓` (ADR 0239) and the model at the left, in line with the text, and what the send key does
  (ADR 0305's table) at the right, all its parts while there is room. Nothing is written on the
  float's edge or under it. The float is a row higher for it, so its least height is 4 rows.

  ```
   … the transcript's rows …
   ╭───────────────────────────────────────────────────────────────────╮
   │ › Write to Claude                                                 │
   │   ⏸ manual mode on (S-TAB to cycle) · Opus 5.5      C-c C-c sends │
   ╰───────────────────────────────────────────────────────────────────╯
  ```

- **The rows above the float are those they were:** the footer took a row of the host before, and
  the float takes it now. While the float is hidden, by a short host or by the person, the footer is
  under the carved docks as before, with the model at the right edge. A short host gives the footer
  up first, as before.
- **In a narrow window its parts give way whole,** and the two sides never meet: the mode's key goes
  first, then the send key's parts from the last, then the model, then where the mode was set or
  that it is being changed, then the side question's mark. The mode stays. That a send takes nothing (`queue full`, `secret`) goes
  after the model, its words of warning last. With no mode to say, the model stays.
- **With no mode said yet,** the footer says none, where it said `mode not known`. A mode that cannot
  be shown is still said in red.
- **Its fill is the transcript's background** (Q2 was the prompt's), so that the edge alone sets it
  apart, and it has no band on its current line.
- **Its edge says who has the keys** (Q3 was the mode's colour): the blue of a card in use (ADR 0298)
  while they go to the composer and oso has the focus, else the quiet edge of a card. The mode's
  colour is its words' alone.
- **An empty composer says only `Write to Claude`,** or its session's prompt suggestion and the key
  that takes it.
- **How it is drawn:** the float's box is drawn a third of a row inside its cells at the top and the
  bottom, and the footer's row a fifth of a row down, both from the row's height, so that the text
  has room around it at any font size. Behind the box its cells have the transcript's background, so
  that no row under it shows cut in half around it. The cells, and what a press in them reaches, are
  whole rows: a press or a wheel on the footer is the composer's, as on its edges.
- **A window not in use** (ADR 0298) dims all of the row, with what the send key does among it.
- **The dev socket:** `get-state`'s `composer.sends` is what shows of what the send key does, in the
  place of `composer.edges.bottom`; `footer` is as it was, wherever the footer is.
- **Public items:** `oso_render::FloatFill::Composer` and `oso_render::PaneRows::Lowered`.

A waiting request's line stayed under the float in that change; "A request in the row, as amended",
below, puts it in this row.

## A request in the row, as amended

Amended on 2026-12-19, the author's choices, through the orchestrator, from pictures of the app. A
waiting request had two bands, its line and the footer, and changed places: the line stood above the
composer until point went to it, and then in the empty composer's place. It said how to go to it but
not what answers it, and its block, its tool's row and a notice said again that it waited.

What holds now:

- **The request's line is the row under the composer's text,** in the footer's place, from when the
  request shows until it goes. The window's header says the mode and the model meanwhile, as it does
  wherever no footer shows. The composer stays where it is, with its text, wherever point is, and no
  draft changes that.

  ```
   ╭───────────────────────────────────────────────────────────────────╮
   │ › Write to Claude                                                 │
   │   ⚠ Bash asks to run   C-c C-j  then  y allow  n deny  N deny, …  │
   ╰───────────────────────────────────────────────────────────────────╯
  ```

- **It is still a window of its own,** `*request: NAME*`, read-only and withheld from agents, and
  **what answers does not change:** a key answers with point on the line alone, under all of ADR
  0182's gate, and a letter typed in the composer is text, with a draft and with none. `C-c C-j`
  goes to the line, and an answer leads back to the composer.
- **It says its answers from the start:** with point elsewhere, `C-c C-j  then  y allow  n deny
  N deny, saying why`, the answers dim; on it, the key that answers on a chip, and dim until it
  would. A call not all read has `SPC read on` first. At the right is what was read, `34 of 202 rows
  read`. `RET` (its input) and `i` (the composer) work and are no longer named there.
- **A call's questions say one key,** `⚠ Claude asks 2 questions   C-c C-j  answers them`, wherever
  point is.
- **In a narrow window no answer key is left out:** the words get fewer, then the line takes two or
  three rows, what asks in the first. At a width it has as many rows whatever it says, so that
  reading a call never moves the rows read. What was read stays at every width, as `y` allows nothing
  before all of it was: it gets fewer words, `34/202 read`, then takes cells of the tool's name.
- **What is under the float is not read.** The line's rows are the float's, so a call's rows under
  them, or under a draft of any height, do not count until they were in view above it.
- **With no room for the float and the whole line,** the float hides and the line is carved from the
  window's rows, as before. The line is written at the width inside the float there too, so its rows
  do not turn on which of the two shows.
- **The float's edge is blue on the line too,** as the keys go to the composer's card.
- **The transcript says it once,** in the block at its end; a call's own row no longer says
  `waiting for you`, but for a plan's, which is asked on a card. The block of a call's questions is
  its title alone, `⚠ Claude asks 2 questions`, as their text is in the float
  ([ADR 0310](0310-all-of-a-calls-questions-in-one-float.md)). Amended on 2026-12-25 (the author): this
  takes back the key in that title, `· C-c C-j opens them`, as the row right below says the same key,
  `C-c C-j  answers them`.
- **No notice comes for a conversation in view** ([ADR 0121](0121-agent-sessions-and-spaces.md),
  Q10).
- **The dev socket:** `get-state`'s `footer` is null while a request waits with the float shown, and
  `request.line` is what the row says. The docked windows are the line and the composer, also with
  point on the line.
- **No public item.**

Answering an approval from the composer itself, by chords of its own, is below.

## The mark is an arrow alone, as amended

The author, 2026-12-20, from the installed build: in a wide window the mark was not seen. It stood at
the right edge of the window's text, and since ADR 0327 the text and the composer end far left of
that.

What holds now, in place of "Where" and "What it says" in "A mark of the rows below the view, as
amended":

- **Where:** centred over the composer's float, on the row above it. Where the composer does not float
  over that window, centred over the text's width on the window's last text row. It moves left of a
  hidden draft's pill that it would touch there, and does not show where it has no room.
- **What it is:** an arrow down and nothing else, in a round pill 4 cells wide and one high, with the
  `BgFloat` fill and the edge of a draft's pill. No count, no word and no key. The arrow is Lucide's
  `arrow-down`, as high as the row, or `↓` with `[ui] marks = "text"` (ADR 0231).
- **Its colour:** in the done sessions' face (ADR 0131) once the transcript grew since the window left
  its end, and in the float's face before that, as before.
- **When it shows, and a click:** as before. The whole pill takes the click.
- In dev builds, `get-state`'s `below` has the rows below the view and its cells, and no text.

## An approval answered from the composer, as amended

The author's choices of 2026-12-19 and, for the keys, 2026-12-20. An approval
took `C-c C-j` and a letter, also from the composer, whose row says the answers.

- **`C-c y` allows, `C-c d` denies, and `C-c D` denies with a note,** with point in the session's
  composer, when a call waits there. The draft and point stay as they are. A letter alone is text, with
  a draft and with none. Not `C-c n`, which begins the notes' keys (ADR 0191): they work in the composer
  as everywhere. The line keeps `y`, `n` and `N`.
- **The gate is the line's, with the composer as the place** (ADR 0182, "Reading" and "Point" 5). Each
  of these must hold:
  - the whole call was read, and its last row is in view above the float; a deny needs neither;
  - 500 ms passed, up to the chord's first key, since point came to the composer, since the call showed,
    since oso came in front, and since the key before, longer after a prompt an agent opened;
  - 500 ms passed since a composition was committed and since a dictated text settled, and neither is
    under way, as for a questions' send (ADR 0310);
  - no macro runs, the key is pressed now, and it is not the repeat of a held key;
  - the row that says the keys shows whole.
- **It is refused in words,** and the keys do nothing else: they are never typed, nor are the repeats of
  one held down.
- **What was not read is not allowed from the composer.** `C-c y` then shows the first row not read, as
  `y` does, and `C-u C-c y` says to go to the line. `C-u y` there asks, as before.
- **No agent:** the commands are the line's, of reach `Person`.
- **The chords are always the composer's,** so that none changes what it means as a call comes. With
  nothing waiting they say `Nothing waits for an answer`. One pressed as a call comes answers nothing:
  the call showed less than 500 ms before the chord's first key, or after it. In the composer they hide
  a person's own `[keys.global]` keys of the same chord, as any key of a mode does (ADR 0108).
- **The row says the chords** while point is in the composer, `C-c y allow  C-c d deny  C-c D deny, saying
  why`, dim while one would be refused. Elsewhere it is as it was.
- **Questions are not answered so:** while they show, the chords and their commands run by name answer
  nothing, and say where they are answered. A plan is, as below.

## A plan answered from the composer, as amended

The author's choices of 2026-12-19 and 2026-12-20. With nothing written, `y`, `n` and `N` typed in the
composer answered a plan's card (ADR 0180), so that the first letter of a message could approve a plan.

- **No letter typed in the composer answers a plan,** with a draft or with none. It is text.
- **The three chords do,** whatever is written there: `C-c y` approves, `C-c d` keeps Claude planning, and
  `C-c D` does with a note. The draft and point stay as they are. `C-u C-c y` approves nothing, and says
  that `C-u y` on the card does.
- **Not the card's `a`, `A` and `e`,** which grant a mode beyond the plan or open its edit, nor `RET`, `SPC`
  and `DEL`, which show more of it: they are keys of the card, and `C-c C-j` goes there.
- **The gate is the card's** (ADR 0180), with the composer as the place: its window shows all of the card, or
  of its page; no macro runs; and 500 ms passed since point came to the composer, since the card showed and
  since the key before, up to the chord's first key. As for a call, also since a composition was committed
  and a dictated text settled, and not while either is under way. On the card the wait is up to the first key
  of an argument too.
- **The card's keys row says the chords** while point is in the composer, `C-c y approve  C-c d no  C-c D note
  C-c C-j more`, and its own keys elsewhere. At a width it has as many rows whichever it says, so that a move
  of point moves nothing on screen.
- **`C-c y` approves a plan that was all read,** as `y` on the card
  ([ADR 0182](0182-a-native-sessions-requests-in-its-conversation.md), "Reading"). Before, it turns the card
  to what was not, and the row says `C-c y read on`.

## Between the composer and the conversation, as amended

The author's choices of 2026-12-19. To read back while writing, point had to leave the composer, and
`C-x o` to a file beside a session and back went through each of the session's windows.

- **`C-v` and `M-v` in the composer scroll the conversation** while the whole draft is in view, and so do
  `<next>` and `<prior>`, which run the same commands, with the same arguments. Point stays in the draft.
  A draft taller than its window scrolls itself, as before.
- **`C-M-v` and the other `-other-window` commands** ([ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)),
  from the composer, the card, a request's line or the to-do line, act on the conversation it is docked in,
  whatever the draft's height. From another window, a session's is its conversation, also where its
  composer was used last. From the conversation with no other window open, they act on what `C-x o` goes
  to, as before.
- **`C-x o` counts a session as one stop:** its conversation and all that is docked in it. It comes back to
  the side used last. A side that went since, as a card answered or a composer hidden, gives way to the one
  used before it, and at last to the conversation. A session shown in two windows is two stops: what is
  docked is in the one selected last, so `C-x o` comes to the conversation in each. (The side used last no longer counts: "The session as one
  window, as amended".)
- **Where the session is the only stop,** `C-x o` goes through its sides as before: the conversation, the
  to-do line, the card or the request's line, the composer.
- **So with another window open, `C-x o` no longer walks onto a card, a request's line or the to-do line
  where point was not last.** `C-c C-j`, a click and `windmove` go there, as before. (`windmove` no longer
  does: "The session as one window, as amended".)
- **`C-p` and `C-n` do not cross** between the two. `i` and `C-c C-o` are as they were.
- **The other commands on windows are unchanged** ([ADR 0170](0170-docked-windows-under-a-sessions-transcript.md),
  "Selecting and input"): `C-x 0`, `C-x 1`, the splits and what is shown in another window act on the
  conversation's window, and `windmove` and a click go to each window. (`windmove` has since changed: "The
  session as one window, as amended".)
- **What counts as read is unchanged** ([ADR 0182](0182-a-native-sessions-requests-in-its-conversation.md),
  "Reading"): a row scrolled into view from the composer is read by the same rule as one the wheel brought
  there, with the composer selected.
- **An agent's `other-window`** that comes to a composer used last is undone, as any of its moves into a
  docked window is. (The side used last no longer counts: "The session as one window, as amended".) While a request waits in the session in front, none of its commands runs, so it
  scrolls no conversation with one.
- **A keyboard macro** runs the same commands, so its `C-x o` goes by what the session shows as it runs.

`editor/windows/step.rs` in oso-core carries it out. `Editor::next_window` is the window the
`-other-window` commands act on, no longer always the one `C-x o` selects, and
`Editor::conversation_scrolled` is new.

## Called and put away, as amended

A conversation is read more than it is written in, and the composer lies over its last rows all the while. So it
comes when it is called and goes with the key that ends things. What is marked so is the author's, 2026-12-29; the
rest is this design's.

- **`a` in the conversation shows the composer and selects it, and `i` does the same** (the author). Typing any other
  letter does not bring it, as single keys are commands there. The pill names `a`.
- **`C-g` in the composer hides it and goes to the conversation, its text kept** (the author), with the draft's pill,
  as `C-u C-c C-o` does. That key stays (Q5), and so does `C-c C-o`, which leaves the composer in sight.
- **`C-g` ends what is nearer first** (the author): a composition, a pending key or argument, a completion or another
  float, a region, a prompt, a search. It hides the composer after all else that `C-g` does: also after it stopped an
  `M-!`, cancelled an exit or a restart that waits, or dropped a macro being recorded. So nothing it did before is lost.
- **It touches nothing of the session's.** A turn goes on, and so do a queued message's edit, a send that waits for a
  dictation's fix, and what the first press on a `!` line was told ([ADR 0374](0374-a-shell-command-from-the-composer.md)).
  In the conversation `C-g` is the usual one, however often it is pressed.
- **After a message is sent the composer stays** (the author).
- **A new session shows the composer, ready to type, and one with a conversation opens with it hidden** (the author):
  a fork, one adopted, one back from the TUI, and one that oso brings back. A session that the person starts with a
  message counts as new. One that an agent started opens with it hidden, unless its message waits there. A resume in the
  same oso leaves the composer as it was.
- **A restart keeps what showed.** A draft goes with whether it was hidden, as before. The state names the sessions
  whose composers show, by their ids alone (`native_composers`). An older oso ignores that and shows every
  composer; from one, a composer that was selected shows, and an empty one that was not comes back hidden.
- **Only the person shows it again:** by `a`, `i` or a click on the pill; by `C-c C-s`, which did nothing with a hidden
  composer before; by a dictation begun in the conversation, which takes no text and gives it to the composer; and by
  what else puts text there and shows it, such as `C-c C-y` or a message taken out of the queue.
- **What goes by itself does not.** A request answered or withdrawn, a to-do strip whose list is done, a plan's edit and
  a report that closes each took point to the composer, and showed it. Point now goes there only if it shows, and else
  to the conversation. So nothing an agent does shows a composer that the person put away.
- **One exception: a message of the person's that Claude did not take** goes back to the composer, and that shows, but
  point stays. While a request waits it stays hidden, as it would cover rows that are being read, and the pill says it.
- **`native-command-output` moves from `a` to `+`** (that it moves is the author's choice, the key this design's), so
  that nobody who means to write lets a held output go.
- **While the composer is hidden, what the session does stays in sight, on one row above the footer** (the author,
  2026-12-30): the row that is above the composer else ([ADR 0327](0327-how-a-conversation-reads.md)), with the same
  words, on the text's last row. A window that follows the end keeps that row blank. A draft's pill has the right of
  it, and the words end before that. It gives way as it does above the composer: to text while scrolled back, when the
  header says how long the turn runs, and to a request, whose line says what the session waits for. In a window too
  short for the composer, which nobody hid, there is no such row, and the header says it.
- **`M->` in the composer, with point at the draft's end already, goes to the conversation's end,** and the window
  follows it again (the author, 2026-12-30): at the first press with no draft. Point stays in the draft. With a region,
  more cursors or an argument it acts on the draft alone.
- **Scrolled back, the view stays where it is** as the composer is hidden and shown: it covers and uncovers the lowest
  rows, and hiding it starts no following. If the cursor was on a row it covers, the cursor goes to the last row above
  it, as the wheel leaves it. A region or more cursors stay, and the view shows the primary cursor. New rows
  move nothing, and turn the arrow above the composer blue. A send goes to the end, and the window follows again.
  So does the wheel down once the last row is in view, also where hiding the composer uncovered that row and the view
  has nowhere to go.

## The session as one window, as amended

The conversation and what floats in it look like one window, and the keys between windows now treat them so. What is
marked so is the author's, 2026-12-29; the rest is this design's.

- **`windmove` leaves the session as a whole** (the author), from the conversation or anything docked in it, for the
  window beside it at the cursor, or says that there is none. It stops at no composer, strip or request's line.
- **Coming into the session lands in the composer if it shows, and else in the conversation** (the author): by `windmove`,
  by `C-x b`, by the commands that go to a session, and as the window the person was in closes (`C-x 0`, `q`, `*Spaces*`
  or the browser area put away), from another window or buffer. One who is in the session already stays where they
  are, also as one of two windows on the conversation closes. A click goes to where it is, and a jump to its place.
- **A composer that sends nothing is not come into:** that of a transcript set aside while its session runs in the TUI
  ([ADR 0165](0165-native-claude-sessions-the-route.md), part 4d). The person lands in the conversation there, though
  the composer shows.
- **An agent's command comes into no composer.** Its `other-window` to a session whose composer shows is undone, as any
  of its moves into a docked window is, also where the person used the conversation last; its other commands that go
  to a session come to the conversation.
- **A window that closes by itself while selected,** as a terminal whose shell ends, may come into the composer too: a
  stray key is text there, and would be a command in the conversation.
- **A layout undone** (`winner-undo`) puts back exactly what was selected then, the composer or the conversation.
- **From the composer to the conversation** go `C-c C-o` and a click; `C-v` and `M-v` scroll it without leaving. A
  request's line is reached by `C-c C-j` or a click, and the strip by a click or, where the session is the only
  window, by `C-x o`.
- **`C-x o` with another window open takes the session as one window too** (the author, 2026-12-30): it comes in at the
  composer if it shows, else at the conversation, and no longer at the side used last. Where the session is the only
  window it goes on stepping through its parts, as the one key that reaches them all. Coming all the way around to the
  session point is in, it stays there.
- **The swaps move the whole session** (the author, 2026-12-30), from the composer or anything else docked in it as from
  the conversation, and point stays where it was
  ([ADR 0235](0235-swapping-windows.md)). Before, they refused in the composer.
