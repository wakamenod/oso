# 0328. A web page's window has a header row

- Status: Accepted (the author, 2026-12-20, from pictures of a draft): every choice as recommended
- Amended: 2026-12-23, "An update's progress"; 2026-12-25, by 0300 (the header is higher than its row, so a page has that
  much less besides the row, and its site is 1.2 times as large), and by 0315's "A chip says what waits, as amended" (the chip takes the
  place of `⚠ 2` and `⚠ Agent asks`; its word goes after the downloads' percent, its name before the site, and all of it where `⚠ 2` went);
  2026-12-26, by 0355 (a globe before whether the page is secure, which goes just before the site);
  2026-12-27, by 0361 (that a run failed, which goes last of all that can go)
- Date: 2026-12-20

## Context

Every window has a header row but one that shows a web page ([ADR
0314](0314-what-the-pane-header-shows-beyond-0300.md)). What a page's header would say is in chips
over the page ([ADR 0313](0313-a-page-pane-that-shows-its-state.md)): the whole page line at the top
right of the selected page, and the name at the top left of the others. The chips grew with each
amendment, from exceptions only to everything a header says. Four things are wrong with them:

- **They cover the page,** at the corners where many pages put their own menus and search.
- **They go when the page's view does.** While a float covers the page, or after a load failed,
  nothing on the window says which site it is or whether it is secure.
- **A page can paint one like them** beside the real one, as both are over the page.
- **An unselected page says less than it should:** one lent to an agent over `https` does not say
  `lent`.

A page is also dimmed while its window is not in use ([ADR 0298](0298-panes-as-cards.md)). oso keeps
its own dimmed text readable, colour by colour. It cannot do so for a page's: in the light theme,
grey text of 4.5:1 falls to 3.6:1.

The reason ADR 0314 gave against a header row was that the page is laid out again at each selection
if the row comes and goes, or loses a row for good if it stays.

## Decision

### The row is always there

Under `[ui] window_line = "header"`, a window that shows a page has a header row as any window has,
selected or not. The page starts under it, so nothing moves at a selection, and the page has one
row less. Only a window one row tall has none, as any window.

```
selected      ( https  github.com ) /org/repo/pull/12  Fix the parser ── ⚠ 2  loading 40% · page · ↓2 45%  120%  oso
not selected  ( https  github.com ) /org/repo/pull/12  Fix the parser ──────────────────────────────────────────────
not secure    ( not secure  127.0.0.1:8000 ) /docs  Counting words ──────────────────────────────────── page  oso
narrow        ( not secure  127.0.0.1:8000 )  Counting… ─ page
narrowest     ( not secure )
```

- **In the pill, what oso vouches for:** whose page it is (`agent`, `lent` or `read`), whether it
  is secure (`https`, `not secure`, `certificate refused`, `failed` or `ended`, all but `https` in
  the warning face), and its site. `https` is said on every page, so that nothing at the left moves
  at a selection.
- **After the pill, dim, what the page wrote:** its path, then its title.
- **At the right, oso's words about the window,** in the order of [ADR
  0326](0326-colours-by-role-and-the-selected-windows-edge.md): the frame's marks; the state, which
  is how far the page has loaded, where the keys go and the downloads; the position, which is the
  zoom; and where the window belongs, the space.
- **Before the pill, the warnings,** as in any header.
- **A window not selected** keeps its warnings, its pill, its path and its title.
- **While a prompt is open,** a page's header takes the look of a window not selected, as every
  window's does.
- **A page with no site to say,** as one withheld from agents, has its buffer's name in the site's
  place.

### What a narrow row drops

From the first to the last:

1. the space, the path, the title, the downloads' percent, the zoom;
2. the site, which leaves `…` in its place;
3. the downloads, how far the page has loaded, where the keys go, `Def`;
4. `● 3`, and then `⚠ Agent asks · C-c C-j` takes its shorter forms;
5. the warnings, `Agent`, whose page it is, the `…` of a missing site;
6. `⚠ 2`, `⚠ Agent`, `● REC`.

Whether the page is secure never goes; it is cut, with `…`, only where it has no room alone.

- **The path goes before the title,** as the site is in the pill: the title is what tells two pages
  of one site apart. Each is cut at its end first. Under `"modeline"`, where no site stands apart,
  the title still goes first.
- **A site shows whole, or `…` in its place** (ADR 0313, "A site is never cut, as amended").
- **What the page wrote never pushes oso's words away,** but for the space's name.

### What stays over the page

Under `[ui] messages = "toast"`, a message, the keys in progress and a one-row ask stay chips over
the live page ([ADR 0323](0323-a-selected-pages-tells-and-asks-on-its-overlay.md)), with
two changes: the warnings are in the header, and a message's chip starts at the page's first row, as
no status chip is above it. The status chip, the name pill and the chip over a page's picture go.

A window that shows the picture of a page another window has (ADR 0206, B3d) has the page's header.
"Shown in another window." is on its first row and the picture starts below that, so the picture
loses no row.

### A page is not dimmed

A web page has its own colours in every window, in use or not, under either layout. The picture a
float shows in its place is not dimmed either. Its header dims as every header does, and the selected
window's edge says which window has the keys. The picture of a page shown in another window keeps its
dim, which says that it is not live.

### Security

- **A page cannot draw on its header:** the header is in oso's frame, outside the page's view. A
  page can still paint a false header as its own first row, under the real one. It can also still
  imitate a message or an ask, as those stay over the page.
- **What the page wrote is bounded and dim, outside the pill:** a title that reads `https  bank.example`
  is after the real site, in the quiet colour. Cleaning it is unchanged (ADR 0206, V5).
- **Agents learn nothing new:** the agent channel's picture draws the text of windows, not their
  headers, and its screen says of a page only that it is one ([ADR
  0294](0294-the-screen-as-text-for-agents.md)). A test holds this.

### Dark colours

The author wants pages asked for their dark colours in a dark theme, after a trial. They are not in
this ADR.

## Changes to accepted ADRs

- **ADR 0313, "1. Layout of a page pane", Q1 and FQ1, and "The selected page's chip, as amended",
  "…, narrowed, as amended" and "The chip over a page's picture, as amended":** the header takes the
  place of the status chip, the name pill and the picture's chip. The order of giving way is above.
- **ADR 0313, "2. Dimming a page that is not in use":** a page is not dimmed.
- **ADR 0314, "2. A web page's window has no header row", the answer to Q7, and "A selected page's
  chip, as amended":** it has one. A page that comes to be selected is still not laid out again.
- **ADR 0300, "As built":** its passages on a selected page's gap and status chip.
- **ADR 0298, Q6:** its first answer holds again, now by choice: a page is not dimmed.
- **ADR 0323, sections 1 and 3:** where a message's chip starts, and where the warnings are.
- **ADR 0301 and ADR 0315:** where they say that a selected page has no header. What they decide for
  messages, asks and floats holds.
- **ADR 0206, B3d:** where the picture starts.

## Pull requests

1. The header, the layout and what goes with the chips.
2. No dim, which takes `ChildView::set_dim` out of `oso-platform`.

## REVIEW.md gates

The second changes the public API of `oso-platform`. No dependency, `unsafe`, process, file writing or
trust change, and the agent channel says what it said.

## Verification

- **Layout tests:** a page's window has the header other windows have, selected or not, in the
  tree and in the browser area, and a window that comes to show a page is not laid out again.
- **Header tests:** each part in its place and face; the order of giving way, width by width; a site
  whole or `…` at every width; no path or title moves a word of oso's; a title with marks that join,
  or from right to left; a page that failed says so and names its site.
- **In the running app,** in a window that is never shown, with pages from 127.0.0.1: dark and light,
  narrow, two pages side by side, a page in two windows, a page under a float, a failed load.

## Consequences

- A page has one row less. In a stack of small windows that is a large share of it, and a video does
  not fill its window.
- The security and the site stay in sight under a float and after a failed load.
- Nothing of oso's lies over a page unless something happens: a message, keys in progress or an ask.
- A white page beside dark code stays bright while its window is not in use.
- The code of two chips and of the one over a picture goes, and one drawing of a header is left.

## Alternatives considered

- **A row that comes with the selection:** the page is laid out again each time, and jumps.
- **The path and the title in the right group,** as a terminal's title is: a page changes its title
  when it likes, and each change would move oso's words along the row.
- **`https` left unsaid on a page not selected,** as the name pill did: the site would move at each
  selection.
- **Cutting a long site to its registrable domain:** oso has no list of public suffixes, and ADR 0253
  turned one down as a dependency.
- **Less dim, not none:** the pale text of a page is at its floor already.
- **The header's full look while a prompt is open:** a page would be the one window that keeps it.

## An update's progress, as amended

2026-12-23, with [ADR 0314](0314-what-the-pane-header-shows-beyond-0300.md), "An update's progress,
as amended": the header of a selected page says how far an update of oso's is, after the downloads.
In a narrow row its bar goes first of all, before the space, and the rest of it after the zoom,
before the site, which matters more.
