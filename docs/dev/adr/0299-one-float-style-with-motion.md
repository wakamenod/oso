# 0299. One float style for every float, with a short motion on open

- Status: Accepted (the author, 2026-12-13, through the orchestrator), amended by 0308 (the composer takes the float's frame), 0310 (the questions float) and 0326 (a float's edge while it has the keys). Amended 2026-12-24 (the author, from pictures): room around what a float shows, in ["The room inside a float, as amended"](#the-room-inside-a-float-as-amended). Amended 2026-12-25 by 0301 (a message's toast is placed in points, off the cells). Its motion was amended before it was built (the author, 2026-12-24: "Motion, as amended"), and the composer's part of it again on 2026-12-29 and 2027-01-01 (the author: "The composer's light")
- Date: 2026-12-13

## Context

The second polish item from the author's romacs comparison
(<https://github.com/romacs-org/romacs>, prior art for the look only). There, every transient
surface shares one radius, padding, shadow and edge, and opens with a short fade and rise.
oso has two float looks and no motion.

What oso does today (`crates/oso-render/src/scene/panel.rs:41-90`, sizes in
`crates/oso-render/src/theme.rs:122-139`):

| Look | Who uses it | Shape |
|---|---|---|
| **Prompt panel** (ADR 0075, 0241) | prompts, questions, the page line | radius 8 pt, a 1 pt hairline in `Face::FloatBorder`, a shadow (down 10 pt, sigma 14 pt), a lit fill `BgPrompt` (dark `#343a52`) |
| **Bordered panel** (ADR 0076:156-158) | completion and `M-x` (`draw/float.rs:389`), date prompt, menus (`draw/menu.rs:470`), in-buffer popup (`draw/float/popup.rs:89`), hover (`draw/float/hover.rs:48`), buffer floats and **floating terminals** (`draw/float/buffer.rs:142`) | square, a 5 pt border in `PanelStyle::border`, the text's background, **no shadow**, a square selected bar |

- **ADR 0202:96 says floating terminals have "the shadow".** The code draws none for a
  bordered panel (`panel.rs:53-57`).
- **The author chose the bordered look once.** ADR 0076:416-419 records that a centred,
  rounded, shadowed panel with a field was turned down for "a plain list in a border, with the
  count first". ADR 0241:170-171 later found that border "as faint as today's panel" on
  near-black. So the layout of the list was the author's choice; the faint frame was not.
- **Nothing animates** but the flash, which steps down in three frames on purpose: drawing a
  frame every 16 ms raised key p99 from 2.7 to 25 ms (ADR 0105:18-24). Frames are now paced
  by the display (ADR 0258), and a key's frame no longer waits behind another's (0258, as
  amended).
- **The system's "reduce motion" setting is not read** anywhere (ADR 0131:198).
- **Over a web page,** a float is drawn over a snapshot of the page, which can take up to
  150 ms to arrive (ADR 0206, B3c).

## Decision

### One style

- **Every float has the same frame:** all four corners rounded at `R` = 8 pt, a 1 device-pixel
  edge in `Face::FloatEdge`, and the shadow. A float attached to the frame's top edge keeps
  square top corners (ADR 0075).
- **The fill has two roles, not two looks:**
  - **Prompts and questions** keep the lit `BgPrompt` fill the author chose (ADR 0241).
  - **Lists, menus, popups and hover** take `BgFloat` (dark `#181a22`), one step above the
    text's background.
  - **Buffer floats and floating terminals** keep the text's background inside, as their rows
    are a buffer's or a terminal's, with the same edge, radius and shadow around them.
- **The 5 pt border goes.** The edge carries the shape on dark themes, and the shadow carries
  it on light ones.
- **Inside, nothing changes:** completion keeps its plain list with the count first, the
  annotations' column and no field (ADR 0076). Only the selected bar changes: from a square bar
  to ADR 0075's rounded band (radius 4 pt, inset 6 pt across), as the menu's chips already are.
- **`Face::FloatEdge`:** the fill lightened in OKLab until it keeps 1.6:1 on the fill and 3:1
  on the text's background. It is derived per theme, and a theme test checks it. In `dark` this
  is about `#3a4058`.
- **One `FloatStyle`** in `oso-render` replaces `PanelStyle`'s border fields and the
  `Panel::border` flag. `Panel` gains `fill: FloatFill` (`Prompt`, `Surface`, `Content`)
  instead.

### The room inside a float, as amended

Amended on 2026-12-24 by the author, from pictures of a draft beside what there was. A list's input
row touched the panel's top edge and its first candidate, and the keys hung past the bottom edge and
cut the row of text behind them.

What holds now, in points, so that it follows the font's size:

- **A list:** 6 above its input row and 6 below it, a line one device pixel wide across the panel in
  `Face::FloatEdge`, 3 more, the candidates, 2, the keys' row, and 4 below that.
- **A prompt** has the same 6 above its label, so that the two open with their text on one row, and
  keeps its field. The author saw a line in the field's place, and kept the field.
- **A question** has 6 above its label and 6 below its answers.
- **A buffer float, the floating terminal, the picture viewer and the key list:** the keys' row is 3
  below the last row, with 4 below it.
- **The sides:** the panel reaches 10 from the text.
- **As before:** a menu, and what is at point or part of a window: the popup, hover and the
  composer. The author saw them with the wider sides too, and left them.
- **A message's toast** has 10 on every side of its text, and is placed in points from its anchor's edges, not on cells
  (ADR 0301, as amended).

**How:** text stays on whole cells. The layout keeps whole rows for the room, and the renderer draws the
panel inside them, or a few points past them for the last row's (`Panel::inside`). An input row
stays on its cells, so its cursor and the input method's window do; a list's rows and the keys' row are
drawn a few points lower (`PaneRows::InFloat`). A point is a sixteenth of the font's own line, so
the rows kept hold the room at every size and line height.

**A short area** gives up a list's room first, then its keys' row, then its candidates.

### Motion

As decided on 2026-12-13. "Motion, as amended" below replaces what differs.

- **On open:** 100 ms, ease-out cubic. Opacity goes from 0 to 1 and the float rises 4 pt into
  place (a `PixelGrid::moved` offset, ADR 0246).
- **On close: none.** The float is gone in the next frame, and its input with it. A fade-out
  would show a stale float over a buffer the closing key has just changed.
- **What opens with motion:** prompts, completion, menus, the in-buffer popup, hover, buffer
  floats and a floating terminal when it shows. A float that changes size or place while open
  (completion narrowing, `C-M-p` moving a terminal) moves at once.
- **Input never waits for motion.** The float takes keys from its first frame. A key pressed
  during the motion ends it: the key's frame draws the float in place.
- **Over a page,** the motion starts at the float's first frame, after the snapshot or its
  150 ms wait. It does not start over a blank.
- **How it is drawn:** an opacity and an offset for each float pane, applied to its rounded
  boxes, rectangles and glyphs. There is no offscreen pass. While the opacity is under 1, the
  text behind shows through a little, for at most 100 ms.
- **Frames:** one deadline on the event loop's wait, as the blink of the modeline's marks
  uses (ADR 0121), and frames at the display's pace (ADR 0258): at most 12 frames at 120 Hz.
- **Reduced motion:** `[ui] motion = true` by default. `false` turns motion off. The macOS
  setting "Reduce motion" turns it off too, read through a new function in
  `oso-platform::window`. Linux and Windows read only the setting.

### Shadow

- **One shadow for every float:** down 10 pt, sigma 14 pt (today's prompt shadow), in the
  palette's `Shadow`. A light theme keeps its lighter shadow.
- Where the shadow reaches a web page that the float does not cover, the page's native view
  hides it, as it does today. Where the float covers the page, the shadow falls on the
  snapshot (ADR 0206, B3c).

### Performance

- No new pass. Each float gains one rounded box with a shadow, where the bordered ones had two
  square boxes. The shadow's quad reaches 3 sigma (42 pt) past the float, so a large completion
  float covers more fragments. That is on the GPU and is checked by `perf-remote`.
- Budget: key p99 while a float opens and is typed into must stay within `just perf`'s
  thresholds. A new perf scenario, "type into `M-x` from its first frame", is added to
  `crates/oso/examples/perf/`. That directory is protected, so it gets its own PR.

## Questions for the author (recommended answer first)

1. **Which frame wins?** (a) The prompt's rounded edge and shadow for every float, and
   completion's plain list kept inside (recommended). (b) Completion's 5 pt border for every
   float, rounded, with a shadow. (c) Leave completion as it is, and unify only menus, popups,
   hover and terminals on the prompt's look.
2. **Fills:** a lit `BgPrompt` for prompts, `BgFloat` for lists and menus, and the text's
   background for buffers and terminals (recommended); or `BgFloat` for every float.
3. **The selected row:** a rounded band inset from the edges (recommended), or the square bar
   across the panel.
4. **Motion:** 100 ms fade and 4 pt rise on open, none on close (recommended); or no motion
   at all; or romacs' 90 ms fade-out as well.
5. **Reduced motion:** `[ui] motion`, plus the macOS setting (recommended); or the setting only.
6. **Completion's size** (62% of the columns, 18 rows; romacs has 42% and 12): leave it out of
   this ADR (recommended). It is taste, and it can be tried alone with two constants.

### Answers (the author, 2026-12-13, through the orchestrator)

1. The prompt's rounded edge and shadow for every float, with completion's plain list kept
   inside.
2. Fills by role: `BgPrompt` for prompts, `BgFloat` for lists and menus, the text's background
   for buffers and terminals.
3. A rounded band inset from the edges.
4. 100 ms on open, none on close.
5. `[ui] motion`, plus the macOS setting.
6. Completion's size stays out of this ADR.

## Motion, as amended (the author, 2026-12-24)

The motion was built only after ADR 0258 (frames paced by the display), ADR 0301 (toasts) and
ADR 0323 (chips over a page), so the author decided it again.

- **On open:** 120 ms, ease-out cubic. Opacity goes from 0 to 1 and the float rises 4 pt into
  place, for floats and toasts alike. The first frame is drawn as if 8 ms had passed, about 19%
  there, so that the key's own frame shows something.
- **A key pressed during the motion does not end it.** The key takes effect in the next frame,
  and the float goes on from where it was. A motion that a key ended would jump on each fast
  `M-x`. Input still never waits.
- **On close:** floats still vanish at once. Only a toast fades, for 90 ms, and it is then only
  a picture: it takes no click and no key.
- **What opens with motion**, by the clock each shares:
  - The floats that take the keys: prompts and questions, `M-x` and completion with their
    preview, the date prompt, menus, buffer floats, the picture viewer, the questions float
    and the floating terminal.
  - The floats at point: the completion popup and hover.
  - Each alone: the key list, the search card, a message's toast, and the keys tell, which has
    the toast's motion both ways.
- **What never moves:** the composer, its pill and the mark of rows below (this replaces ADR
  0308's Q10), a header's notes and done words, a prompt or a search on the echo row or on a
  page's ask line, and a page's hints. The author reversed the composer's part on 2026-12-29: "The
  composer's light", below.
- **A float that takes another's place shows at once:** one whose clock's last float is still
  in the last frame, or was less than 200 ms ago. So a menu's next page, a prompt after a
  prompt and a popup that comes back between two letters do not flash.
- **Its cells are its own from the first frame,** for clicks, the input method and the pages it
  covers. Only the pixels move. A float that changes size or place while it opens does so at
  once, and its motion goes on. One that hangs from the frame's top edge stays joined to it.
- **Over a live page,** the whole float is held at opacity 0 until the page's snapshot is
  ready, for 150 ms at most (ADR 0206, B3c), and then opens. Chips over a page (ADR 0323) move
  by their views' opacity and place, and are not painted again: a message's and the keys tell's,
  as toasts. One fades only while its page stays selected in a frame of the same size.
- **Frames:** there is no deadline. Each frame of the motion that is presented asks for the
  next, which ADR 0258's gate draws at every second refresh ("A motion's frames, as amended").
  Counting the last, which shows the float in its place, an opening takes 7 frames at 100 Hz
  (measured; once in ten openings 8), and by calculation 8 at 120 Hz and 5 at 60 Hz. A frame
  that is not presented, as in a hidden window, ends the motion, so nothing spins.
- **Why every second refresh:** with a frame at every refresh, typing into `M-x` as it opened
  took 11.0 ms at p99, over its budget of 8 ms; at every second refresh it took 2.4 ms, as with
  no motion. The author chose this from the numbers, not by eye, and knew that it may look
  stepped at 60 Hz. Ending the motion at the first key was measured too: it took 7.1 ms, and
  9.7 ms in the worst of 5 runs. So a key still does not end it.
- **The look** is approved as built (the author, 2026-12-25, from a film). Over a live page the
  author judged it smooth too, from a run on a real page on the same day: at 100 Hz a chip moved
  every 20 ms, on a page that kept itself busy as well.
- **60 Hz is neither measured nor seen.** By calculation, a float there shows at 19, 72, 95 and
  99.9% of its opacity, then in place. If that looks stepped, a frame at every refresh at 60 Hz
  alone is an option. Its typing would have to be measured first, on such a display.
- **The rounded box is faded whole,** its shadow with its fill. Faded apart, the shadow would
  show through the half-there fill and darken it.
- **Off:** `[ui] motion = false`, which applies at once, also to a float that is opening; and
  macOS's "Reduce motion", read at start and each time the window gains the focus, with no
  observer. The call is a safe one of `objc2-app-kit`, so it needs no `unsafe`, only two more
  of that crate's features.
- **Captures** show floats in their places, and no toast that is fading.

### The composer's light (the author, 2026-12-29, amended 2027-01-01)

This reverses "What never moves: the composer" for one case: the person shows it again after hiding it (ADR
0308, "Called and put away, as amended"). The author chose it from six samples that could be played.

On 2027-01-01 the author asked for a slower light with an electronic feel, and chose it from eight more such
samples. This changes two things decided before: the 180 ms of 2026-12-29 are now 900 ms, and the light of
2026-12-30, all in the text's colour, now has a tail in cyan. What starts it, ends it and turns it off is as it was.

- **A light runs once round its edge,** clockwise from the top left, in 900 ms, with a tail of 27% of the edge.
  The box is whole and its text readable in the first frame, and nothing else moves or fades. So its first
  letter is never faint, as a float's is for some frames.
- **Hiding is at once,** as every float's.
- **When:** in the first frame that shows a composer which the frame before showed hidden, in a window on the
  same conversation. Not as a window opens, a session is switched to, oso restarts, or point comes to a
  composer in sight; nor for one hidden less than 200 ms ago.
- **Hidden and shown again as it runs:** the light ends as the composer is hidden. Shown within 200 ms, the
  composer has none, and not the rest of the first; shown later, it has a new one from the start.
- **A composer that changes size as it runs,** by a line more in its draft or by its window: the light stays on the
  edge as it is now, at the same part of its way. It neither starts again nor ends, and takes no longer.
- **Keys** neither wait for it nor end it; hiding the composer does. `[ui] motion = false` and "Reduce motion"
  turn it off, as every motion.
- **Its colours:** its front, the first 5% of the edge's length, goes into its tail's colour, a cyan (the author,
  2027-01-01). It is a pixel wider than the edge.
  - **In a dark theme** the front is in the text's colour, and the tail in the fill of a jump label's second key
    (`JumpLabelNext`), a bright cyan that every dark theme has, also those whose own colours have none. A borrowed
    theme that has a cyan of its own keeps that for its text.
  - **In a light theme** the front is `#00e5ff` and the tail `#00b4d8`, the same in each (the author, 2027-01-01,
    from pictures of three choices in the built app). The text's colour and a light theme's own cyan are too dark
    there to look like light: the first pictures showed a black front with a dark teal behind it. A white front,
    one of the other choices, cannot be seen on white paper.
  - A test holds them apart from the edge, in the accent or a shell command's pink, from the paper and from the text.
- **How it is drawn:** one rounded box more in the composer's panel, an edge alone, whose shader lights the part
  the light is on. The tail's colour is where a box has its shadow's, as a light has none. No pass is added,
  and nothing is shaped or laid out for it.
- **Frames:** at every second refresh, as above. By calculation 28, 46 and 55 at 60, 100 and 120 Hz, counting
  the last, which has no light.
- **60 Hz is neither measured nor seen.** There the light goes about 5% of the edge a frame, and its tail
  is over five times as long, so by calculation each frame's light covers most of the last one's. If it looks
  stepped, a longer tail costs nothing; a frame at every refresh at 60 Hz alone would have to be measured first.
- **Measured** (2027-01-01, on the author's Mac, quiet): typing into a composer from its first frame through the whole
  0.9 s, 420 keys with the light and 420 without. From a key to its frame shown, the median was 1.49 ms and p99
  2.52 ms with it, 1.72 and 2.07 ms without it; the budget is 8 ms. The UI thread's work was 0.40 ms a frame with it
  and 0.49 ms without it (medians). A showing drew about 39 frames more. Not measured: the GPU's own time, a 60 Hz
  display, and a window with the focus, as this one was shown without it.

It is built in these pull requests: the perf scenario; the renderer's opacity and offset for
each pane, with this amendment; the floats; the toasts; the chips over a page.

## Changes to accepted ADRs

- **ADR 0075:** the panel's look holds for every float, not for prompts only. Its sizes stay.
- **ADR 0076:156-158 and 168:** completion's panel is filled with `BgFloat`, framed by the
  shared edge, rounded, and shadowed. Its selected row is the rounded band. Its layout stays.
- **ADR 0117:227 and 770, ADR 0193:55, ADR 0138:2035 (hover), ADR 0238's popup:** each
  "completion's look" now means the shared style above.
- **ADR 0202:96:** the floating terminal now has the shadow it says it has. Until this lands,
  an erratum bullet there says the code draws none.
- **ADR 0241:** unchanged but for the motion. Its fill is the prompt role's fill.
- **ADR 0308, Q10:** the composer does not move (the author, 2026-12-24). Since 2026-12-29 a light runs round
  its edge as the person shows it ("The composer's light").

## REVIEW.md gates

- **`unsafe`:** reading "Reduce motion" may need an `unsafe` AppKit call in `oso-platform`,
  with a `// SAFETY:` comment. It is outside `oso-core`, but it is a gate.
- **Protected files:** the new perf scenario lives in `crates/oso/examples/perf/`.
- No dependency, process spawning, file writing, socket or channel change.

## Pull requests

1. **Erratum** on ADR 0202:96. This is docs only, and goes to `main`.
2. **One style:** `FloatStyle`, `FloatFill`, `Face::FloatEdge`, the rounded band, the shadow
   for every float. This is render and draw code only, and it changes each float's scene tests.
3. **Perf scenario** for typing into a float from its first frame. Protected path, own PR.
4. **Motion:** per-pane opacity and offset, the deadline, `[ui] motion`, and "Reduce motion" in
   `oso-platform`.
5. **Docs:** `docs/user/daily-use.md`, `docs/user/ui.md`'s floats section.

## Verification without window runs on the MacBook

- **Scene tests (fake atlas, no GPU)** for each float kind: one rounded box with the shared
  radius, edge and shadow, the fill of its role, and the rounded band. The `translucent_tests`
  pattern shows they stay opaque over a translucent frame.
- **Theme tests:** `FloatEdge` keeps 1.6:1 on every fill and 3:1 on the text's background.
- **Motion as a pure function** (as amended): opacity and offset at t = 0, 60 and 120 ms. With
  motion off, a float's first frame is its last.
- **On the Mac mini, with your OK:** `verify-in-app` screenshots of each float at 1x and 2x,
  read by me; `perf-remote` with the new scenario before and after PR 4; the e2e flows for
  prompts, completion, menus and the floating terminal.

## Consequences

- oso's floats read as one family, and floating terminals get the shadow ADR 0202 promised.
- Completion loses its strong 5 pt frame. On near-black the edge and shadow must carry the
  float, and that is a taste call to make from screenshots.
- Motion adds up to 8 frames per open. Typing never waits for them, and the system setting
  and `[ui] motion` turn them off.
- Floats over a page still sit on its snapshot. ADR 0206's option B would let the shadow fall
  on the live page, and it is not proposed here.

## Alternatives considered

- **An offscreen pass per float for a true fade:** text behind would not show through during
  the fade, but it costs a pass and a texture per float on every frame of the motion.
- **A fade-out on close:** symmetric, but the float would cover the buffer the closing key has
  just changed, and the frames would compete with that key's.
- **Stepped motion, as the flash has:** fewer frames, but three steps in 100 ms read as a
  stutter, not as motion. ADR 0258 has removed the cost that made the flash step.
- **A glow in the accent colour, as romacs has:** more striking, but it adds a second shadow
  per float, and it competes with the focus edge of ADR 0298.
