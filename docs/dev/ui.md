# User interface (M2)

This document describes the screen layout and visual behavior that M2
builds. The decision record is [ADR 0026](adr/0026-m2-ui-layout.md); the
themes are in [ADR 0027](adr/0027-theme.md) and
[ADR 0089](adr/0089-built-in-themes-switched-at-run-time.md). UI for later features is designed
before each feature is built.

## Layout

```
+--------------------------------------------------------------+
|              +--------------------------------+              |
|              | M-x: find_                     |  minibuffer, |
|              | > find-file                    |  menus       |
|              |   find-file-other-window       |  (top center)|
|              +--------------------------------+              |
| code code code code         | code code code code            |
| code code code code         | code code code code            |
| code code code code         | code code code code            |
| code code code code         | code code code code            |
| code code code code         | code code code code            |
|-modeline (active)-----------|-modeline (inactive)------------|
| echo area: one line for messages                             |
+--------------------------------------------------------------+
```

All floating UI uses the floating windows of
[ADR 0008](adr/0008-floating-ui.md). A prompt's float is a panel close to VS Code's Quick
Input ([ADR 0075](adr/0075-a-float-as-a-panel-attached-to-the-top-edge.md)), which opens
where the completion float does
([ADR 0241](adr/0241-the-prompt-float-opens-where-completion-does.md)).

`oso_core::frame` divides the frame into whole cells
([ADR 0057](adr/0057-frame-layout.md)). The modeline and the echo area take the
two bottom rows. A frame too small for all of it gives up the modeline first and
the echo area next. Under `[ui] messages = "toast"` there is no echo area ("Echo area"
below). The pixels left over go below the echo area and at the right edge,
in the background color, so no partly shown row or column is drawn
([ADR 0061](adr/0061-panes-clipping-and-layers.md)).

On macOS the OS window has no title bar to see: no title and no close, minimize or zoom
buttons, and the text area starts at the top edge. Command-drag anywhere in it moves it, and the
top rows take clicks as any other row does
([ADR 0196](adr/0196-a-macos-window-without-a-title-bar.md)).

## Windows

- The browser area holds web pages at the frame's right, 2/5 of its width at first, outside the
  windows `C-x 2` and `C-x 3` make, as Emacs's side windows are (ADR 0234). A link's page (`F`,
  a page's text, an address in a native session's reply), a page an agent shows, a page's new
  window, `W`'s file page and `browser-open`'s open there, each below the last, the rows shared
  evenly; with no room for one more, the page used least recently gives its window, and the echo
  area says `in place of *web: HOST*: no room for another page`. Nothing else changes, and the
  selection stays, but a page's new window and `browser-open`'s page are selected. The area
  shows pages only: `C-x C-f` or any other command that shows something else there shows it in the
  window selected last outside the area and selects it, and `C-x b` there lists web pages alone
  (ADR 0234, amended 2026-12-28). `C-x o` and `windmove` reach it, `C-x 1` outside it
  keeps it, `C-x 0` closes a page's window and selects another of the area's (amended
  2026-12-13), and on the last hides the area. `C-x 2` and `C-x 3`
  in it split its window inside the area, as in the tree, and `C-x 1` there makes the window the
  area's only one, the windows outside left alone (ADR 0234, amended 2026-12-07); a new page
  still goes below them all, across the area's width. A page killed with `C-x k`
  leaves its windows there: each shows the page it showed before, else this space's page used last,
  and closes with none. A page that closes itself closes its windows. A frame too narrow for its 24
  columns gives it none, and the echo area says so when a page opens.
- `C-c w q` (`window-toggle-side-windows`, in the web menu, ADR 0253) hides
  the area, keeping its windows, pages and rows, and shows them again as they were, the
  selection staying; hiding it from inside selects the window selected last outside. With
  nothing kept it shows the page buffer shown last, or says `No page to show`. On a page in the
  area, in a field or not, `C-S-h` widens it and `C-S-l` narrows it by 3 columns, as do `C-x }`
  and `C-x {` in it; on a page outside it they say `Not in the browser area`. The width is
  remembered as a share of the frame in `oso/browser-area` in the state directory, for each
  space and spaces off, and the next start (a space that never set one takes the last set);
  a resize of the frame keeps the share. The area keeps its 24
  columns and the tree its narrowest. Agents can neither toggle the area nor change its width.
- Each space, spaces off and no space keep their own browser area (ADR 0253), its pages, rows
  and whether it is hidden; a side's is empty the first time, and a closed space's goes with
  it. `oso-restart` and `oso dev`'s handoff carry every side's area as it was, but a file page's
  window (`W`), whose page is not carried; a quit forgets them, but their widths.
- A frame splits into windows stacked (`C-x 2`) or side by side (`C-x 3`), and the new window
  below or at the right is selected; `C-x 0` deletes the selected one, `C-x 1` the others, and `C-x o` selects the next: a session with what is docked in it is one, entered at the composer if it shows, or gone through side by side where it is the only one (ADR 0308). `C-x +` balances them, and
  `C-x ^`, `C-x }` and `C-x {` resize ([ADR 0112](adr/0112-window-splits.md)).
- Each window has its text area, its gutter and its modeline. Side by side windows are parted
  by a column with a thin line in its middle.
- A window that is not selected shows its cursors hollow, and no region, current-line band,
  isearch matches or flash. Its modeline is in the inactive face. Beneath a prompt, the window
  it came from keeps its region and band, its cursor hollow and its modeline inactive.
- With `[ui] pane_cards`, on by default, each tiled window is a card (ADR 0298): a rounded
  edge one device pixel wide just outside its gutter, text, docks, footer and modeline, in
  `Face::PaneEdge`, or 1.5 points wide in the theme's accent, `Face::PaneEdgeFocused`, for the card
  in use while there are two windows or more and oso's window has the focus. That one is drawn last,
  over the others (ADR 0326). A docked window is inside its host's card. Side by
  side windows draw no divider line. Once the window has a surface, the frame is laid out on
  its pixels (ADR 0298, PR 3): `[ui] pane_gap` points between cards and around the frame, 4
  points of padding inside each edge above and below and 8 at the sides, and each window's cells on a grid of its own,
  `WindowRegions::origin`. The renderer draws a pane at the origin of the cells it starts in,
  and every float at the origin its pane names, `Pane::origin`: its anchor's, its own
  window's or, for the editing area, the top-left window's (`Editor::float_origin`, ADR 0315,
  step 11), and a float at point its cursor's (`Editor::selected_origin`). Clicks, the wheel,
  the IME and a page's view go through the same origins (`FrameLayout::cell_at`, `grid_of`). A
  left drag in the gap after a card, or on a divider without cards, moves that window's edge by
  whole cells (`FrameLayout::gap_at`, `Editor::move_split`): only the edge between it and the
  unit after it in the innermost run of that way, in the tree or the browser area. The pointer
  shows the resize shape over the same places (`Editor::edge_areas`), and over the whole
  window while a drag goes on: the app gives them to the window after each event when they
  changed (`Window::set_pointer_areas`), as cursor rects on macOS, so the pointer's moves cost
  nothing, and under winit as the shell looks them up on each move. Follow-ups: a drag on the
  tree's edges with the side window and the browser area; and, without cards, a drag on the
  modeline between stacked windows. Tests without a surface keep the one grid.
- With `[ui] window_line = "header"`, the default since ADR 0300's PR 3, each window's status
  row is its first row, `WindowRegions::header`, above its gutter and text, and docked windows
  lie under the host's text. Stacked windows are parted by the lower one's header.
  `FrameLayout::tiled`, where floats go, then leaves the top row's headers out instead of the
  bottom row's modelines.
  `"modeline"` keeps the row at the bottom. The config's default is the header; oso-core's
  `WindowLine::default()` stays the modeline, so a test lays windows out as before unless it
  asks for headers, as the text-grid snapshots do.
- A window that shows a page has a header as any other, selected or not, so a page is never laid
  out again at a selection (ADR 0328). `app/draw/tiled/header/page.rs` fits it: a globe, the security and
  the site in the pill, the path and the title after it, and at the right the frame's marks, how
  far it has loaded, where the keys go, the downloads, an update of oso's, the zoom and the space. On a narrow page the
  parts give way whole, but for the path and the title, which are cut first; whether the page is
  secure never goes. The site there and in the modeline shows whole or as `…`, never in part, which
  could be another site's name (ADR 0313, "A site is never cut, as amended"). `Status` holds the
  whole page line under a header, and the line fitted to the row under a modeline.
- A window that shows a page's picture, as another window has its view, has "Shown in another
  window." on its first row and the picture below.
- What is over a live page is on an overlay view just above the page's view, which takes no event
  (`oso-platform`'s `window/appkit/overlay.rs`): under `[ui] messages = "toast"` the selected page's
  message, tell and ask line. A page is dimmed in no window, as its pale text would be hard to read
  (ADR 0328).
  After each frame, `app/draw/pages/dress.rs` reads them from the frame's statuses, and
  `app/browser/pages/dress.rs` draws the chips in oso's font (`dress/chips.rs`) and gives them to
  the page's `ChildView`.
- With two windows or more, each window not in use has its text, gutter, sign column,
  placeholder, footer, pictures and modeline dimmed `[ui] inactive_dim` of the way toward their
  paper, 0.12 by default (ADR 0298). In use are the selected window, or the one beneath a
  prompt or a buffer float, and the windows of its card: a dock and its host (ADR 0170). Each
  face keeps one contrast tier under its floor; faded text and floats are not dimmed.
- Prompts, completion, menus, the date prompt, the key list and buffer floats are centred on the editing area, the
  tiled area less the browser area, beside the Spaces pane while it shows, whichever window is
  selected. So they open in one place from every window, the Spaces pane and a session's composer among them, and
  leave a page live. Where that is too narrow, with fewer than 48 columns for a prompt or 68 for the
  others, asks take the whole editing area, then the tiled area; a buffer float takes the whole editing
  area with fewer than 86 (`Editor::float_anchor`, ADR 0315, "Asks beside the Spaces pane, as
  amended" and "Views beside the Spaces pane, as amended").
  A call's questions' float, and a prompt an agent or a page asks with, are placed on the window
  they are about (`FloatFamily::Request`), its gutter and text with its docks and footer, while it
  has 48 columns and 5 rows: from a composer, on the whole conversation (ADR 0310).
- The wheel scrolls the window under the pointer without selecting it, its gutter and
  modeline included. Over a divider, the echo area or the margins it scrolls the selected
  window, over a prompt's float the window under it, and over a float that shows a buffer,
  the completion popup or the description at point the float (ADR 0193, ADR 0269).
- A click on a window's text moves point there (ADR 0183), and a drag selects the region from
  it (ADR 0269). A float that shows a buffer takes a press over it as a window does and stays
  open; a press outside it closes it, and then acts beneath. The completion popup inserts a
  clicked row and scrolls its rows under the wheel; a press or a turn elsewhere inserts its
  previewed row first (ADR 0238). The description at point keeps a press over it.
- The completion popup puts the items the person put in before first, per major mode, by
  recency and frequency, after an exact match of the word (ADR 0295).

### Scrolling and the window's rows

Emacs's keys ([ADR 0190](adr/0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)):

- `M-r` goes to the start of the window's middle row, then its top row, then its bottom row on
  repeats. With N it goes to row N from the top, or from the bottom when N is negative (`C-u -` is
  the last), and a row past the text goes to the buffer's end. It leaves one cursor, grows a
  shown region and selects with Shift. Inside isearch, `M-r` still toggles regexps.
- `C-M-v` and `M-<next>` scroll the next window in `C-x o`'s order up a screen, and `C-M-S-v`
  and `M-<prior>` scroll it down. With N they scroll N lines. `M-<home>` and `M-<end>` take its
  cursors to its buffer's ends: they set the mark there first, and put the line in the window's
  middle. `C-M-S-l` recenters it as `C-l` does. Its cursors move into view, as `C-v` moves them,
  and the selected window stays selected. With one window they say "No other window to scroll".
  Of a session it is the conversation, also from its composer or its other docked lines. In a
  composer that shows its whole draft, `C-v` and `M-v` scroll the conversation too (ADR 0308, "Between the
  composer and the conversation, as amended").
- `C-x <` scrolls the text left by the window's width less 2 columns, and `C-x >` scrolls it
  right; with N, N columns. Going left stops once the widest row in view shows its end. Cursors
  move into view. A cursor on a line too short to reach the view goes to the line's end, and the
  view comes back to show the primary cursor. Nothing scrolls while the buffer wraps.
- A row whose line goes on past the window's right edge ends in a dim `›`, in `↩`'s face, over its
  last cell; with the cursor box in that cell, its character shows instead. In a window moved
  sideways, a row whose text is all to the left starts with `‹`, so it does not look empty. No
  column is kept for them, and a wide character half under one is hidden with it. They are only
  drawn: copying, search and what an agent reads of the screen see the text ([ADR
  0104](adr/0104-soft-wrap-drawn-in-view-rows.md), "A mark where a line is cut, as amended").
- `scroll-up-line` and `scroll-down-line` (no keys) scroll by one line, or N.

## Minibuffer and completion

- The minibuffer **opens where completion does**: centred across the text area, its top on
  the row where the completion float starts
  ([ADR 0072](adr/0072-floating-windows-the-minibuffer-and-questions.md),
  [ADR 0075](adr/0075-a-float-as-a-panel-attached-to-the-top-edge.md),
  [ADR 0241](adr/0241-the-prompt-float-opens-where-completion-does.md)). It is a panel in a
  fill of its own, clearly lighter than the text in the dark themes and darker in the light
  one, with the frame every float has (ADR 0299): rounded corners, a one-pixel edge and a
  soft shadow.
- It **opens with a short motion**, as every float that takes keys, a float at point, the key list,
  the search card and a toast do ([ADR 0299](adr/0299-one-float-style-with-motion.md), "Motion, as
  amended"): 120 ms, from faint and 4 points low into place. Its cells are its own from the first
  frame, and no key waits for the motion or ends it. One that follows another of its kind shows
  at once. A toast also fades out, in 90 ms. `[ui] motion = false` and macOS's "Reduce motion"
  turn it off; captures show floats in place. The values are constants in `app/motion.rs`.
  A session's composer has another: as the person shows it again, a light runs once round its edge
  in 900 ms, a bright front with a cyan tail, and the box and its text are whole from the first
  frame ("The composer's light").
- It takes **68 columns** ([ADR 0241](adr/0241-the-prompt-float-opens-where-completion-does.md), as
  amended), or what its anchor (ADR 0315) has 2 columns from each edge, with 2 columns of padding at
  its sides. Its width does not change while typing.
- The label has rows of its own, with 6 points of room above it (ADR 0299, as amended). Below it,
  after a row of padding, the answer is typed in a field with a thin accent outline, and the keys
  are on a row under it, the panel's last.

```
┌──────────────────────────────────────────────────────────────────┐
│fn main() {                                                       │
│    let text ╭──────────────────────────────────────╮zy dog";     │
│    let count│                                      │             │
│    let mut w│  Go to line:                         │t();         │
│    words.sor│                                      │             │
│    for (word│ [42█                 [Past the end]] │             │
│        print│  RET answer  C-g leave               │             │
│    }        ╰──────────────────────────────────────╯             │
│▯   if let Some(line) = longest_line(text) {                      │
```

- A float that does not fit below that row, such as a long question or a growing review
  draft, moves up as far as it must. In a frame of 16 text rows or fewer it reaches the top
  row, where it hangs from the window's edge as before: square at the top, with no padding
  row there, its bottom corners rounded.

- A typed text's answer grows with it to 3 rows, then scrolls, and shrinks again. A number's, a
  passphrase's and one on a page's echo row are one row and scroll sideways. A long label breaks
  after a space onto at most three rows. A message from a key typed in the prompt shows at the end of its row, in
  brackets, until the next key.
- A short frame moves the float up first, then gives up the keys' row, the padding below, then the row
  between the label and the answer, then the label's last rows: it keeps its first, the last of them cut with `…`. With one row
  of text, the label and the answer share it.
- The window beneath keeps its text and modeline, and its cursor is drawn **hollow**. The
  float may cover it, and the view does not move. The wheel scrolls it, and its cursors stay.
  The wheel scrolls another window too, whose cursors come into its view as without a
  prompt.
- Keys: `RET` gives the answer, `C-g` closes the prompt, `M-p` and `M-n` walk its history,
  and editing keys work as in any buffer. A history keeps 100 answers in memory, and an
  answer given again moves to the front. A prompt opened while a buffer that may hold secrets
  is shown keeps none.
- A prompt can open from a prompt, 8 deep. Only the innermost shows, its depth first: `[2]`.
- **Questions** show in the same float, with their keys, bold, as filled chips on the last row (ADR 0326, ADR 0354),
  each with what it does: `[y] exit  [n] stay`. Only `y` and `n` answer, and `w` where a question has a
  third answer (below); `SPC`, `DEL` and `RET` do not, unlike in Emacs, and any other key says
  `Answer y or n`. A held
  key answers once. `C-x C-c` and the close button ask before exiting with unsaved work, and
  `C-x C-s` asks before saving over a file that changed on disk.
- **A third answer**, `w` (`minibuffer::Third`, whose key is always `w`), comes after `n` on
  the few questions that have one: the label ends `(y, n or w)`, and another key says
  `Answer y, n or w`. `C-x C-c` with a session's turn under way or a job running in a shell
  names them, up to three each, and offers `[y] exit  [n] stay  [w] wait`. `w` exits once
  every terminal has been idle for 2 seconds; the echo area says what it waits for, and that
  `C-x C-c n` cancels, which works from a terminal too. `C-g` cancels where oso has the keys;
  a terminal sends it to its program (ADR 0120). If more is at risk once idle than the
  question named, or a review comment is not sent, nothing is asked: the wait stops and the echo area says why
  ([ADR 0133](adr/0133-keeping-terminals-over-an-update.md), step 5).
- **A passphrase** shows one `*` per character, keeps no undo and enters no history.
- `C-g` does one thing at a time: a pending prefix, then the region, then the innermost
  prompt.
- **Completion** ([ADR 0076](adr/0076-completion-and-m-x.md)) floats in the middle of its
  anchor's columns (ADR 0315): 44% of them, from 72 to 96, or 62% and at least 96 with a preview beside
  the list. It is as tall as the answer's row, the rows it has, up to **12**, a row below for its keys,
  and two rows for the room around them. Its top is a seventh of the anchor's rows down, or higher where
  12 rows need it (`frame::list_top`), so as the matches change only its bottom edge moves. While a list is on its way (a
  listing, a walk, a search, a server's answer, a worker's match) it keeps the rows it had and only
  grows, and with a preview beside the list it has all 12 while anything matches
  (`Editor::list_rows`). The other prompts open with their top on the same row (ADR 0241). The label, the answer, in bold, and a faint count such as `3/57` at the right end share
  the first row, with 6 points of room above and below it, no field around the answer, and a thin
  line under it; the candidates follow below the line, 10 points in from each side (ADR 0299, as
  amended). Every float has the same frame
  ([ADR 0299](adr/0299-one-float-style-with-motion.md)): rounded corners, a one-pixel edge
  derived from the theme's fills, and the prompt's shadow. Completion, the date prompt, menus,
  the popup at point and hover are filled a step above the text's background; buffer floats
  and floating terminals keep the text's. The selected candidate is a rounded band across
  the float, a little inside its edges, and its name is bold. A row that is text, as a search's, a kill's or a
  mark's is, has no name and stays regular (ADR 0354).

```
│Agenda   ╭────────────────────────────────────────────────────────────╮        │
│- budget │ M-x forw█                                              2/2 │        │
│         ├────────────────────────────────────────────────────────────┤        │
│- hiring │(forward-char  C-f   Move point N characters forward (ba…  )│        │
│- office │ forward-word  M-f   Move point to the end of the next w…   │        │
│         │ RET choose  TAB insert  C-g leave                          │        │
│         ╰────────────────────────────────────────────────────────────╯        │
│Decisions                                                                      │
│- keep the tokenizer                                                           │
```

- **Words on a float's edges** ([ADR 0315](adr/0315-where-floats-appear-and-how-they-are-answered.md),
  step 5): a title and a source cost no row of their own, each centred on the top edge, half on the
  float's row of padding along it and half past it. The keys are inside the frame.
  - **The keys:** the float that takes the keys names them on its last row, in bold, at the left, as
    they are bound where the person types: `RET answer · C-g leave` for a prompt,
    `RET choose · TAB insert · C-g leave` for a list, `C-c C-c keep · C-g leave` for a draft,
    `C-g leave` for a question, left of its answers, which keep their chips, and `? details · C-g leave`
    for an agent's, which `C-g` puts back to wait (step 7). While a question says something there, as
    `[Answer y or n]`, its keys come after that, as many as fit. A buffer float says `q close`, a call's
    questions' float `RET take · C-c C-c send · q hide` (ADR 0310), and the floating terminal `` C-` hide ``
    and `C-M-p move`. A key the person rebound shows as rebound, and a command no key runs is
    left out. The lists of
    pages, downloads and bookmarks share a mode and name their keys there by what each does in
    that list, `RET go  k close  q quit`, and nowhere in their text. `*usage*` says
    `g ask again  b breakdown  q close` there, and on a narrow float `q close` stays (ADR 0208). A space's list of pull requests
    ([ADR 0243](adr/0243-a-spaces-pull-requests.md)) names all eight of its keys, dim where one does
    nothing on what is chosen; on a narrow float keys leave from the end, and there `q close` stays.
  - **A view's title:** a buffer float's and the floating terminal's buffer name is on its top
    edge, at the left, in the selected header's pill (ADR 0300). A call's questions' float has no
    words on its edge: its title is on its first row, inside the frame, as its keys are on its last
    (ADR 0353), and it has neither where a short window would leave fewer than 3 rows between them.
  - **A request's source:** an agent's question and a page's question name their asker on a
    chip at the right of the top edge, `◆ Agent fix-ci` (the hosted session, when the
    connection is one's) or `◆ Page example.com`, in the accent of `⚠ waits on you`, and the whole edge takes that accent. The label drawn leaves out the `Agent:` or `Page … says:`
    it starts with, and keeps it where the chip has no room: the prompt's layout decides which,
    and the chip is drawn where it says (`Editor::prompt_source_chip`). An agent's chip gives its
    name up first. `get-state`, `screen` and the agent channel keep the label whole.
  - **A site in a page's question:** shows whole, or `…` in its place. A question that would not
    show its site whole is answered no, and oso says so, but for the one before a page is left
    (ADR 0315, "Where an asker has no room, as amended"). So does one that names the site an agent
    would act on, which closes if its window is made too small for it.
  - **A site elsewhere in oso's own words:** whole, or `…` in its place, too
    (`app/browser/sites.rs`). A notice is fitted as it is said, to the echo row or to the
    narrowest toast it may get; an address in a list or a completion is cut after its site, or is
    `https://…`; the key card's line keeps the path and gives up the site.
    A buffer named after a site, `*web: example.com*` or `*Page: example.com*`, is cut around it,
    `*Page: …*<2>`, wherever a buffer's name is cut (`site_in_name` in `minibuffer/cut.rs`).
  - **Where they go:** a title and a source only on an edge with a row of padding along it and room
    past it in the float's anchor, the keys only on a row of padding. A small frame gives that padding up first, and the words with it. Menus
    keep their `q quit` row, and the popup and hover at point say no keys.

- **Matching is orderless's:** words separated by spaces match in any order, each as
  literal text or a regular expression. An affix at a word's start or end picks one style:
  `!` must not match, `,` initials (`,sbk` for `save-buffers-kill-terminal`), `=` literal
  only, `^` at the start, `~` the letters in order, `&` the annotation, `%` migemo: romaji
  after it also matches its kana, and the words of a migemo dictionary, so `%kan` finds
  `かんじ.md`, and `漢字.md` with a dictionary. Kana a file name holds decomposed, as macOS
  writes them, match too ([ADR 0116](adr/0116-migemo-and-jumps.md)). The words of one
  pattern are shared by every `%` word of an input, in order, so a third or later word whose
  readings give many may match its kana alone. Case counts once the input has an upper-case
  letter. What matched is highlighted.
- **The order is vertico's:** the prompt's history first, then shorter, then alphabetical,
  with an exact match of the input on top. Typing never moves a candidate.
- **Each row** has the candidate, its shortest key after it, and what is said of it at the right
  end. For a command or a menu that is a summary, the docstring's first line, which only the selected row
  says, and every row while an `&` word is typed. For anything else it is a fact to choose by, on every
  row. Keys and facts are faint, but not on the selected row. A narrow row cuts what is said first, then
  drops it, then the key, then cuts the name.
- **The selected row** has a blue band with a bright bar at its left, and its name is bold.
- **Keys:** `C-n`/`C-p` and the arrows move (stopping at the ends), `M-<`/`M->` go to the
  first and last, `C-v`/`M-v` by a page, `TAB` puts the selected candidate in the answer,
  and `RET` gives the selected candidate, or says `No match`.
- **`M-x`** lists every command but those that read their key or belong to a keymap not active
  beneath it, runs the one taken with the prefix argument typed before `M-x` (its label says
  it, `C-u M-x`), and puts the one run last first, so `M-x RET` runs it again.
- A short frame gives up the room around the rows first, then the keys' row, then candidate rows.
- **A float that shows a buffer** ([ADR 0193](adr/0193-a-float-that-shows-a-buffer-and-a-date-prompt.md))
  has the completion float's looks, centred with a cap and a share of the frame, or centred
  at 62% of the width and at least 64 columns (`FloatPlace::CompletionPlace`), with rows of its owner's, fixed whatever its text, and a
  row of padding above its text for its name on the edge, and one below for its keys (ADR 0315). It is
  selected while it shows: its mode's keys, then `q` and `C-g` close it, `C-v` and `SPC`,
  `M-v` and `DEL` scroll it, and any other key, or a press of the mouse, closes it and acts
  beneath. The wheel over it scrolls it. A prompt, isearch or a menu hides it, and it comes
  back as it was.
- **The calendar** (`C-c w c`, [ADR 0253](adr/0253-a-browser-area-for-each-space.md)) is a web
  page in such a float, at the floating terminal's place and size, centred: 62% of the
  columns beside the Spaces pane, at least 100, and 62% of the rows. The page's view covers the float's text, and the
  pages beneath show their snapshots, as under any float; a prompt or a menu hides the view
  with the float. Its keys are the page's, then `C-g`, which hides it, and the web menu on
  `C-c w`, whose `c` hides it too; any other of oso's keys hides it and acts beneath.
- **enghi's task list** (`C-c n p`, [ADR 0191](adr/0191-local-tools-and-services.md), E3) is
  such a float, 28 rows at `FloatPlace::CompletionPlace`: the last action's result, a tab line
  with each list's count, 15 rows with `›` on the chosen one (lit as a chosen candidate) and
  `▶` on a task being worked on, then a rule and the keys. Its height is the same whichever
  list shows; a shorter frame shows fewer rows, and a narrower one cuts titles.
- **A date prompt** ([ADR 0193](adr/0193-a-float-that-shows-a-buffer-and-a-date-prompt.md))
  floats at the completion float's place: its label and answer on the first row, then a month's
  calendar centred under them, the month's name, the weekdays from Sunday and six weeks. Today
  is in the info's blue, the default in the warning's amber, and the selected day on the
  selected row's bar. The calendar follows what is typed (`2026-12-03`, `12-3`, `3`, `+3d`,
  `-1w`, `+1m`, `fri`, `.`, nothing for the default); input that names no date says
  `Not a date` and keeps it. `S-<left>` and `S-<right>` move a day, `S-<up>` and `S-<down>` a
  week, `M-S-<left>`, `M-S-<right>`, `<` and `>` a month, each writing the date into the
  answer. `RET` gives `YYYY-MM-DD`; there is no history.
- Beside a buffer that may hold secrets, a prompt neither reads nor records history, so its
  order says nothing of earlier answers.
- **Preview inside the popup.** For commands with a preview, such as `M-g d`, the popup
  splits: candidates on the left, a preview of the selected candidate on the right. `C-.`,
  `M-g i` and `M-s l` show the selected place in the window behind instead, and `M-g M-g` the
  line typed. A project's search, `M-.`'s and `M-?`'s lists of places and `C-x C-r` show the
  selected row there only on `C-M-n` and `C-M-p`
  ([ADR 0233](adr/0233-previews-in-the-window-behind-as-the-authors-consult.md)). Commands
  without a preview, such as `M-x`, use a single-column popup. Buffer switching previews in the window
  behind the popup instead, as consult-buffer does
  ([ADR 0232](adr/0232-c-x-b-previews-in-the-window-behind.md)).
- The preview is read-only, and it only renders already-open buffers or,
  for a project search, files read from disk that may not hold secrets
  ([ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)).

### Finding files (`C-x C-f`, `C-x C-w`)

[ADR 0087](adr/0087-finding-files-writing-under-a-new-name-and-large-files.md):

- The centred float, `Find file:` (or `Write file:`), starting at the directory the buffer stands
  in, the home directory as `~/` ([ADR 0141](adr/0141-the-directory-a-buffer-stands-in.md)): its
  file's, a listing's, a git status's or review's project root, a session's, a terminal's (where
  it started, then what its program last said through OSC 7), the side pane's row at point, else
  the one it was made in, else where oso started. A worker lists directories; the count shows `…`
  until it answers.
- Past 5000 names, a worker builds the list and matches each key; the rows shown stay and the
  count shows `…` until it answers, and `RET` or `TAB` meanwhile waits for it. Any other key
  drops that wait, a prefix too, and `C-g` then does nothing more
  ([ADR 0096](adr/0096-completion-on-a-worker-past-5000-candidates.md)).
- Segments before the last are prefixes, and the last one matches as in `M-x`: `~/P/S/o` reaches
  `~/Projects/SideProjects/oso`. `~/` or `/` typed after a `/` starts over, the text before drawn dim.
  Names starting with `.` show only when the last segment starts with `.`. `..` goes up by the
  name alone and `.` stays, as `expand-file-name` reads them, so `src/../docs/a.md` opens, and
  joins the recent files, as `docs/a.md`.
- A row is the name, then a file's age and, in a third column, its size; a lock after the name of
  one no one may write to; `→ target` for a link, with `· missing` where it leads nowhere; and for
  a directory its name and `/` alone. Where earlier segments match several directories, a row says
  which one it is in ([ADR 0330](adr/0330-rows-that-pick-a-file-or-a-buffer.md)). A directory has
  a folder's mark before its name, and every name starts after the room for one; a prompt that
  reads a directory has no marks.
- While what is typed names a directory (nothing after its last `/`), it is selected, as vertico's
  default does: `RET` lists that directory, as dired does, so `C-x C-f RET` lists the buffer's.
  `C-n` goes to the first name, `TAB` puts it in, and typing a name selects the first match.
- `TAB` puts the selected path in the answer. `RET` on a row enters a directory and opens a file,
  or the typed path when nothing matches (`(New file)`). `M-RET`, or `C-p` from the first row, takes
  the text as typed.
- A name typed whole after the last `/`, byte for byte, with no row moved to since, is what `RET`
  gives, as Emacs's `read-file-name` gives what is typed
  ([ADR 0252](adr/0252-ret-gives-a-name-typed-whole.md)): `C-x C-f sub RET` lists `sub/` at once,
  and `.` and `..` give the directory and the one above it, not the first dot file's row. A
  prefix (`su`), `C-n` or `C-p` then `RET`, or `TAB` still go into a directory's row.
- A file already open shows its buffer. A file of 2 GiB or more asks
  `big.iso is 3.2 GiB, all held in memory; open it? (y or n)`.
- `C-x C-w` writes the buffer under a new path, and the buffer then visits it. Before it writes over
  a file it asks `~/work/app/Makefile exists; write over it? (y or n)`: a long directory is cut in its
  middle with `…`, and the file's name stays.

### A project's files (`C-x p f`)

[ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md):

```
┏━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓
┃ …/… Find file in oso: rs█                                  ┃
┃▌a.rs                                                      ▐┃
┃ build.rs                                                   ┃
┃ lib.rs    src                                              ┃
┃ main.rs   src                                              ┃
┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛
```

- `project-find-file` opens the centred float, `Find file in oso:`, over the current buffer's
  project, its files as paths from the root, drawn name first, each after its icon, as `C-x b`'s
  rows are ([ADR 0355](adr/0355-marks-and-icons.md)). Outside a project the buffer's directory stands in,
  named after its last component, the directory it stands in for a buffer with no file; the home
  directory and `/` say `Not in a project`. From inside a prompt it says `Not in the minibuffer`.
- `C-u C-x p f` asks `Find file in directory:` first, with `C-x C-f`'s completion from the
  buffer's directory, and lists that directory as a project, named after its last component.
  It lists only directories and links, as Emacs's `read-directory-name` does: `RET` on a row
  goes into it, or gives it when its name is typed whole (ADR 0252), and on a link that leads elsewhere says `Not a directory: <path>`. What is typed
  is given once the listings that decide it have come, `RET` and `M-RET` waiting until then:
  `Not a directory`, `No such directory` or `Cannot read directory` when they say so. The home
  directory, one that holds it, `/` and a path with `..` in it are refused.
- The float opens empty and the list grows while the project is walked, every 50 ms. The count
  shows `…/…` until the walk ends, and `+` after it when it stopped at a limit: 100,000 files,
  32 MiB of paths and names, 1,000,000 entries read, or 16 MiB of ignore files.
- Rows come in the order of `M-x`'s: the files opened from this project's listing first, then the
  shorter, then by name. Each batch is matched against what is typed as it comes. The row
  selected stays selected as rows come, so `RET` during the walk takes the row shown. Past 5000
  rows a worker adds each batch, and `RET` waits only when it also matches a newer input.
- The files are those `rg --files --hidden` lists: hidden files too, less what `.rgignore`,
  `.ignore`, `.gitignore`, the root's `.git/info/exclude` and the global excludes leave out, read
  only inside the project. Nothing inside `.git`, `.jj`, `.hg` or a directory holding one, which
  is another project, is listed. Links are never followed: a link to a file under the root is
  listed, and so is one that leaves it.
- `RET` visits the file as `C-x C-f` does, so a file that may hold secrets opens as such a buffer.
  There is no preview. `C-g` stops the walk.
- The history is the project's own, in memory, and a listing beside a buffer that may hold
  secrets keeps none.

### Switching projects (`C-c p p`)

[ADR 0197](adr/0197-switching-projects.md):

```
┏━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓
┃ 3/4 Switch to project: █                                   ┃
┃▌~/src/app                                            open ▐┃
┃ ~/notes                                                    ┃
┃ ~/src/work/tool                                            ┃
┃ ~/src/oso                                             open ┃
┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛
```

- `project-switch-project` opens the centred float, `Switch to project:`, and `RET` opens the
  chosen project's root in dired. From inside a prompt it says `Not in the minibuffer`.
- The rows are roots from the home directory as `~/`, drawn name first, then `open` while a
  buffer's project is that root: first the projects oso knows (the open spaces', the sessions'
  and the open buffers'), then the recent files' projects, most recent first, then those found
  under `[projects] search-path`, the shallower first, then by path. The current buffer's project is last, so `RET` at once
  goes to the one before. A git worktree is not listed, only its main repository.
- The float opens with what the last scan found; the scan it starts adds the rest as it finds
  them, the count showing `…` until it ends and `+` if it stopped at a limit. A row found again
  takes its new annotation. Only a listed row is taken. `C-g` stops the scan.
- `C-c p f` is `C-x p f`.

### Searching a project (`M-s r`, `C-x p g`)

[ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md):

```
┏━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓
┃ …/… Search oso: fn !test█                                  ┃
┃ src/main.rs:1: fn main()                                   ┃
┃▌src/lib.rs:3: fn run()                                    ▐┃
┃ .env:2                                    may hold secrets ┃
┃ src/lib.rs:40:     xxxx fn                                 ┃
┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛
```

- `project-search` opens the centred float, `Search oso:`, over the same project as `C-x p f`,
  with the same outside-a-project rule, and `C-u` asks `Search in directory:` first.
- What is typed is what to look for. It is split at spaces into parts, and a line matches when
  every part does, in any order. A part matches as typed and, if it holds a character an
  expression reads, as that expression too, so `fn\s+main` and `^use` work. A part that is
  romaji, as isearch reads it, also matches its kana and a migemo dictionary's words, unless
  `[search] migemo = false` ([ADR 0116](adr/0116-migemo-and-jumps.md)). The words of one
  pattern are shared by every such part, in order, so a third or later part whose readings
  give many may match its kana alone. `=` before a part
  keeps it as typed, and `!` before one leaves out the lines holding it, its kana too. No other affix of `M-x`'s
  means anything here, and an affix is read only at a part's start, so `x =` and `done!` are
  text. Case is ignored unless an upper-case letter is typed.
- A search starts once a part that is not excluded has two characters, and each key starts a new
  one; the one before stops at its next file or block. A key that only narrows a search that
  ended without a limit looks again through the lines it found, without reading the files again:
  a part made longer at its end, a romaji one too while every kana form and word of the longer
  part holds one of the shorter's, as when typing `n`, `na`, `nam`, `name`.
- Rows come while the search runs, a file's together and in line order, at most every 30 ms, and
  never move once shown. Each is `path:line: text`, the path and line in the annotation's face and
  the matches in the match face. The text is at most 512 bytes of the line around its first
  match, `…` where the line goes on, with control and invisible characters boxed. The count shows
  `…/…` while the search runs and `+` once it stopped at a limit: 10,000 rows, or the walk's.
- It searches the files `C-x p f` lists, as they are on disk, and never a link. A line longer
  than 16 MiB skips the rest of its file, and a NUL byte stops a file, as `rg` stops at a binary
  one. A file whose name may hold secrets is searched, but its rows say `path:line` and
  `may hold secrets`, with no text.
- `RET` visits the file as `C-x C-f` does and goes to the line and the match's column once it
  shows, with the place before on the mark ring. `TAB` does nothing, as a row's text would
  replace what is looked for. `C-g` stops the search.
- The list takes the float's width, and moving the selection previews nothing. `C-M-n` or `C-M-p`
  draws the selected row's place in the window behind the float, as consult's `preview-key` does
  ([ADR 0233](adr/0233-previews-in-the-window-behind-as-the-authors-consult.md)):
  - An open buffer of the file is drawn from memory, unsaved edits and all, from the window's view
    if it shows the place, else with its line about halfway down.
  - Any other file is read from where the search found the line, around it, and drawn unwrapped
    and uncoloured with that line about halfway down. The modeline says `not open`. Once read, an
    open buffer of the very same file is drawn instead.
  - Either way, a hollow cursor sits at the match, its line is in hl-line's face, the match is in
    isearch's face and the other matches in view are in its other face. Those are the query's as
    it was at the press.
  - What is drawn stays as the selection moves and the answer is edited, until the next press or
    the prompt's end. Nothing opens, and the window itself, its cursors and its view do not move.
  - A row of a file that may hold secrets says `may hold secrets` beside the answer, and nothing
    of the file is read. A file gone, swapped for a link or no longer a regular file says
    `not read`.
- `C-u`'s `Search in directory:` and `Find file in directory:` list only directories and links,
  as Emacs's `read-directory-name` does. `RET` on a row goes into it, or gives it when its name
  is typed whole (ADR 0252). What is typed is given only
  once a listing says it is a directory, or a look says a link leads to one: otherwise the prompt
  stays open and says `Not a directory`, `No such directory` or `Cannot read directory`. `RET` and
  `M-RET` typed before that listing or look has come wait for it.
- The history, `project-search`, keeps what was typed, not the row, and a search beside a buffer
  that may hold secrets keeps none.

### A list of search results (`M-s o` in a project's search)

[ADR 0368](adr/0368-search-results-that-can-be-edited.md):

```
3 lines in 2 files for "needle" in oso

src/lib.rs
    3  fn needle() {

src/main.rs
   12      needle();
  140  // needle
```

- `M-s o` in `Search oso:` closes the float, with what was typed kept in its history, and shows
  `*search: oso*` in the selected window. It says `Searching…` until the lines are found. With less
  typed than a search needs, the prompt stays and says so.
- The first line counts the lines and files, and says `not everything was searched` past a limit or
  if a file could not be read. It and the numbers are in a git status's detail face, a path is in its
  headings' face, and the matches are in the match face.
- Files go by their paths, and a file's lines by their numbers. A number is set to the right in three
  cells, or as many as the highest takes, so all texts start in one column. Lines do not wrap.
- A line of up to 4 KiB shows whole, and a longer one in 4 KiB around its first match, with `…`. A
  line of a file that may hold secrets shows `may hold secrets`.
- The cursor starts on the first line found. `g` searches again and keeps the old lines until the new
  ones are there; the cursor then stays on its line, or on the one nearest to it in its file.
- `RET` and `C-o` on a path go to the file's first line found. `C-o` takes the next window, or splits
  the frame if it has one.
- `C-c C-p`, `C-x C-q` or `e` edits the lines in place: only their own text takes typing, and the
  modeline says `Editable Search`. The row of a changed line has the changed line's face behind it, over
  the current line's band. `C-c C-r` and `C-c C-u` give lines their text back and go on, `C-c C-k` gives
  all back and ends it, and `C-x C-q` ends it when no line changed; with one changed it says
  `Lines were changed; C-c C-c applies the changes, C-c C-k drops them`.
- With changes not applied, `g` and `M-s o` say `The list has changes not applied`, `C-x k` and quitting
  ask, and a restart is refused.
- `C-c C-c`, `C-x C-s` and `C-c C-e` put the changed lines into their files' buffers and save those. If
  some lines cannot be changed and some can, a question comes before anything changes: `2 of 5 lines
  can be changed, 3 cannot: apply the 2 lines?` `C-g` stops it while the files open.
- After it, the echo area says `Changed 2 lines in 2 files; 3 refused; 1 not saved, as the list says`.
  Lines that read as typed before it are counted apart: `Nothing changed; 3 read so already`. A changed
  line has `✓` at its row's start. A refused one has `!`, keeps what was typed, and has the reason on a
  row of its own below it. A file not saved says why beside its path. With a line refused the list
  stays in editing; else it is read-only again.
- `C-c C-z` takes back what the list's last apply changed, in every file, and saves them again. The echo area says
  `Took back 3 lines in 2 files`. If some cannot be: `2 of 3 lines can be taken back, 1 cannot: take the 2 lines back?` A
  line not taken back has `!` and its reason, such as `its file was edited since the change`, and the list stays
  read-only. With changes not applied it says `The list has changes not applied`, and while an apply still saves
  `The changes are still being saved`.
- `C-x C-w` in an edited list says `A list is no file: C-c C-c applies its changes`.
- `M-s o` in `Go to line:` (`M-s l`) lists that file's lines the same way, in `*search: lib.rs*`, under the
  file's name. With nothing typed it lists every line that is not empty. Its search reads the buffer, so
  `g` says `The file's buffer was closed: visit the file first` once that was killed. The prompt stays for
  a buffer with no file (`Only a file's lines can be listed`), and for a file that still loads or may hold
  secrets.
- `M-s o` in the float of a language server's places (`M-?`, several definitions or implementations) lists
  those the input leaves, in `*references: oso*`, `*definitions: oso*` or `*implementations: oso*`. The first
  line reads `12 lines in 3 files with references in oso`, then if so `; 2 places left out: their files may
  hold secrets` and `; not every place could be read`. A file outside the server's root stands last, under
  its whole path, and a change to it is refused. `g` says `Ask the server again with M-? at the name`. While
  the places have not come the prompt stays and says so.
- `M-s o` in the list of diagnostics (`M-g d`) or of a run's errors (`C-c c l`) does the same in
  `*diagnostics: oso*` and `*errors: oso*`, with what is said of a line under it:

  ```
  2 lines in 2 files with diagnostics in oso

  src/lib.rs
      3  pub fn unused() {}
         warning: unused function

  src/main.rs
     12  let x: u8 = "a";
         error: mismatched types
         warning: unused variable
  ```

  A message is in the colour of its severity (the faces of the marks on a line), starts where the texts do, shows its
  first line and takes no typing. The sixth and later ones are `and 3 more`, in the numbers' face. A line refused has
  its reason after them. An empty line, or one past the file's end, shows its number alone and cannot be edited.
  `g` in the diagnostics lists those the servers report now, narrowed as before; in a run's errors it says
  `Run again for its errors`.
- After applying a list of one file's lines, the echo area says itself why the file was not saved: `Changed 2 lines in 1
  file; not saved: it had unsaved changes before`.

### Searching the buffer's lines (`M-s l`)

[ADR 0154](adr/0154-consult-line.md), as consult's `consult-line`:

```
┏━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓
┃ 3/3 Go to line: need█                                      ┃
┃▌ 40: let needle = 1;                                      ▐┃
┃  97: needle()                                              ┃
┃   2: // needle                                             ┃
┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛
```

- `consult-line`, on `M-s l` and the `search` menu's `l`, opens the centred float, `Go to line:`,
  over the buffer the window shows. In a terminal it says to search in copy mode, `C-c C-t`.
- What is typed is read as `project-search` reads it: parts in any order, `=` and `!`, an
  expression where one reads, smart case, and romaji also matching its kana. Every key searches,
  one character too; with nothing typed, or only `!` parts, every line that is not empty is
  listed.
- The rows start at the cursor's line and go to the end, then round from the first line to the
  one before the cursor's, so the first row, which is selected, is the nearest match at or after
  the cursor. Each is the line's number, padded to the widest, in the annotation's face, then the
  line around its first match, as `M-s r` shows one. They come while the search runs and never
  move; past 10,000 the count says `+`.
- The window behind the float shows the selected row's match as the selection moves, as
  consult's does, from memory, with nothing of the window moved: from its own view while the
  match is in it, else with the match's line halfway down; a hollow cursor at the match, its line
  in hl-line's face across the window, the match in isearch's current face and the other matches
  in view in its other face. The list takes the float's width
  ([ADR 0233](adr/0233-previews-in-the-window-behind-as-the-authors-consult.md)). While a new
  search's first rows are on their way, the last match stays.
- `RET` leaves one cursor at the match, with the place before as the mark and the old mark on the
  ring. `C-g` closes the float; the cursor never moved.
- A buffer that may hold secrets lists its lines, but the window behind keeps its own place and
  the selected row says `may hold secrets`, and the history, `consult-line`, keeps nothing of
  what was typed.

### Buffers (`C-x b`, `C-x k`, `M-,`, `M-/`, `C-.`)

[ADR 0088](adr/0088-switching-and-killing-buffers.md), [ADR 0148](adr/0148-recent-files.md),
[ADR 0171](adr/0171-one-buffer-order-for-the-editor.md),
[ADR 0330](adr/0330-rows-that-pick-a-file-or-a-buffer.md):

```
┏━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓
┃ 1/4 Switch to buffer: █                                    ┃
┃▌todo.md ●      ~/notes                                    ▐┃
┃ forecast.rs    weather/src                                 ┃
┃ *web: docs.rs* web page · https                            ┃
┃ design.md      weather/docs · not open                     ┃
┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛
```

- `C-x b` lists buffers as consult-buffer does: those no window shows, the most recently used
  first, then those other windows show, then the current one, so `RET` goes back to the previous
  one. One order serves the whole editor: a buffer rises when the selected window shows it or its
  window is selected, but not for a step of `M-,` or `M-/`, and `q` sends the buffer it leaves to
  the end. A restart keeps the order. A name that matches nothing creates a buffer.
- In the browser area `C-x b` lists web pages only: this space's as above, the current one last,
  then the other spaces', whose rows say `web page · NAME` before the security. A name that is no
  page is refused, the area's window shows the selected page's title and address, and `RET` makes
  another space's page this one's too (ADR 0234, amended 2026-12-28).
- A row is the name, `●` when modified, then where the buffer is: its directory from the name of
  its open project on, or from `~/`. One with no file says what it is, as `terminal · weather` or
  `web page · not secure`. `&` matches the mode and the whole path, which the row then shows. A
  narrow row cuts the place, then the name, each in its middle, and a page's site never.
- Every row has an icon before its name, drawn as an image in a colour of its own
  ([ADR 0355](adr/0355-marks-and-icons.md)): the file's language by its name, as its mode is found, or
  a listing, a web page, a terminal, a session, or a list or log of oso's. A file of no language told
  apart has a quiet document. With `[ui] marks = "text"` there is none, and no room kept for one.
- The list takes the float's width, and the window behind the float shows the selected buffer
  where `RET` would leave it, as consult-buffer does, until `RET` or `C-g`; nothing of that window
  changes before `RET` ([ADR 0232](adr/0232-c-x-b-previews-in-the-window-behind.md)). A buffer
  that may hold secrets is never shown there: the window keeps the last one shown, and the row
  says `may hold secrets` too.
- A window comes back to a buffer where it left it: cursors, marks and scroll.
- Two files with one name show as `notes.md<work>` and `notes.md<home>`.
- `C-x k` reads a buffer, the current first, then those the window showed before, and asks before
  killing a modified one. `*Messages*`, `*Emergency Copies*` and `*Agent*` are kept. The window
  then shows the buffer it showed before, or the most recent other one.
- `M-,` and `M-/` go to the previous and next buffer in the window's order, skipping internal ones,
  and then through the others, the least recently used first for `M-,`. While the window keeps a place that a jump left, `M-,` goes back there first.
- `C-.` lists the mark ring, and the window behind the float shows the selected mark as the
  selection moves, its line in hl-line's face, as `M-s l` shows a match
  ([ADR 0233](adr/0233-previews-in-the-window-behind-as-the-authors-consult.md)).
- After the buffers, `C-x b` lists the recent files no buffer visits, each drawn name first and
  marked `not open`, its text still its path from `~/`; on their rows the window behind keeps the
  last buffer shown, `C-M-n` and `C-M-p` draw the file's first lines there, read with nothing
  opened, uncoloured and unwrapped, and `RET` opens one ([ADR 0148](adr/0148-recent-files.md),
  [ADR 0232](adr/0232-c-x-b-previews-in-the-window-behind.md)). A file that may hold secrets
  says `may hold secrets` beside the answer, and one that cannot be read, as one right in the
  home directory, `not read`.

### Recent files (`C-x C-r`)

[ADR 0148](adr/0148-recent-files.md): `Open recent file:` in the centred float, taking its width.
A row is the file's path from `~/`, drawn name first after its icon, as `C-x b`'s rows are
([ADR 0355](adr/0355-marks-and-icons.md)), then its place and `open` when a buffer
visits it ([ADR 0330](adr/0330-rows-that-pick-a-file-or-a-buffer.md)), the most recent first and
the current buffer's file last, so `RET` opens the one before. Only a listed file is taken. A file
that is gone says `~/notes/a.md no longer exists` and leaves the list.

Moving the selection previews nothing. `C-M-n` or `C-M-p` draws the selected row in the window
behind the float ([ADR 0233](adr/0233-previews-in-the-window-behind-as-the-authors-consult.md)):
- A file a buffer visits is that buffer where the window would be in it, as `C-x b`'s row shows
  it.
- Any other file's first lines are read and drawn, as `C-x b`'s file rows on the same keys, with
  nothing opened.
- A name that may hold secrets is never read, and says `may hold secrets`. A file gone says
  `not read`.
- What is drawn stays as the selection moves, until the next press or the prompt's end.

## Menus

Hydra/transient-style menus ([ADR 0117](adr/0117-menus.md)) float where completion does, their
top on its row (ADR 0315). Steps 1 to 3 are built: menus
from `config.toml`, the open menu with its float, and the built-in menus, and so is the key
list (step 6).

- A head closes the menu unless it says `stay`; switches (`[x]`/`[ ]`) stay and are read by the
  head that runs. A key the menu does not bind is refused with `x is not in this menu: q to quit`
  and drops the prefix argument. `C-g` first ends a half-typed head or the prefix argument, then
  closes one level of submenus; `q` closes one level too unless a head binds it.
- The float is completion's panel, its top on completion's row, or higher where it needs the room. Each key is
  bold, in the accent and on no chip, whatever it does (ADR 0117, as amended). A switch says `[x]` or `[ ]`. The title and
  the columns' titles are bold, with a thin solid rule under a column's. Notes are dim and aligned in a column, and a
  head that cannot run now is dim. The head `RET` runs is on the selected row's band. `C-u 5-` shows at the end of the title's row
  while it is typed.
- `C-u` and `M-1` to `M-9` begin a prefix argument for the next head, and `M--` and `M-0` go on it;
  plain digits are heads. Alone, `M--` and `M-0` zoom the frame, and the menu stays.
- A head that opens a prompt, a search or a replay closes the menu first; no menu opens in a
  prompt (`Not in the minibuffer`). A menu's key ends isearch, query-replace or the layer of
  `C-x TAB` and opens the menu; during a jump it ends the jump and does not run, as any key
  the jump does not bind. The input method is off while a menu is open, and the agent
  channel waits (`the person is in a menu`). `M-x open-menu` opens any menu by name.
- Built-in menus, each with heads only for commands oso has:
  - `toggles` on `C-c t`: whitespace (`w`), whitespace cleanup (`W`), the cursor flash, truncation, line
    numbers, the current line's band, highlighting, the theme pair, whose note names the
    theme drawn now, and spaces (`s`, [ADR 0194](adr/0194-spaces-on-and-off.md)). Each toggle shows `[x]` or `[ ]`, and every head closes the menu.
    On a page buffer `C-c t` is the list of the side's pages instead (ADR 0253).
  - `web` on `C-c w`, in a build with the browser only ([ADR 0253](adr/0253-a-browser-area-for-each-space.md)):
    the side's pages (`t`, every page with `C-u`), an address or a search (`w`), the bookmarks
    (`b`), the calendar in a float (`c`), and the side's area hidden or shown (`q`). `C-c b` is
    free.
  - `windows`: the arrows resize the window by 3 and stay, `=` balances and stays, `-` and `/`
    split, `d` kills a buffer, `0` deletes the window and `O` the others, `b` switches buffer,
    `,` and `.` go to the previous and next buffer and stay, `f` finds a project's file and `F`
    a file.
  - `jumps`: `t` the timed character jump, `l` and `h` a line, `e` a line's end, `n` a line by
    number.
  - `search`: `f` a project's file, `r` the project's lines.
  - `review`, on `C-c a V`, which `review-layout` on `C-c a v` opens too with `C-u`, or with no
    review ever left or saved
    (ADR 0122, ADR 0160): a review of each scope and the session's baseline, with each scope's
    count of files; see [Reviews](#reviews).
  - `space` on `S` in the Agents menu (ADR 0136): the space in front's repositories,
    instructions, directory and name, and closing and reopening one chosen.
  - `commit` on `c` in a git status (ADR 0127): its switches and kinds; see
    [Committing](#committing).
  - `push` on `P`, `pull` on `F` (with `- r` and `- m` from step 3a) and `fetch` on `f` in a
    git status (ADR 0127, step 2); see [Remotes](#remotes).
  - `stash` on `z` and `branch` on `b` in a git status (ADR 0127, step 3b), and `merge` on `m`
    (step 3c); see [Stashes and branches](#stashes-and-branches).
  - `log` on `l` in a git status and in a graph (ADR 0127, step 4), and `graph-filter` on `f`
    in a graph (step 4c); see [Graph](#graph).
  - `agents` on `C-c a` ([ADR 0143](adr/0143-agent-keys-on-c-c-a-and-an-agents-menu.md)), in
    every buffer and every terminal: the agent session commands, in groups Start (`c w r a`),
    Go to (`s b n d f`), Talk (`m @ e`), Space (`j z O`, `S` the space menu) and Session
    (`K P A v`, `V` the review menu). Outside a session's buffer, `P` and `A` are dim.
  `windows`, `jumps` and `search` have no key: `M-x open-menu` opens them, or a key in
  `config.toml`.
- `[menus.<name>]` in `config.toml` adds a menu, replaces a built-in one of the same name whole,
  or removes it with `false`. A removed menu's default key is then undefined. There are at most
  256 menus, the seven built-in ones among them even when removed. For example
  (`config/menus_tests.rs` loads this sample, and changes with it):

  ```toml
  [menus]
  search = false                    # removes the built-in search menu

  [menus.toggles]                   # replaces the built-in toggles; C-c t opens this one
  title = "Toggles"
  [[menus.toggles.groups]]
  title = "Aids"
  heads = [
    ["w", "global-whitespace-mode", "whitespace"],
    ["n", "global-display-line-numbers-mode", "line numbers", { stay = true }],
  ]

  [menus.buffers]                   # adds a menu
  title = "Buffers"
  [[menus.buffers.groups]]
  heads = [
    ["b", "switch-to-buffer", "switch"],
    [",", "previous-buffer", "previous", { stay = true }],
    [".", "next-buffer", "next", { stay = true }],
    ["w", { menu = "windows" }, "windows…"],
  ]

  [keys.global]
  "C-c w" = { menu = "windows" }
  "C-c b" = { menu = "buffers" }
  ```
- **The key list** (step 6): after a prefix key waits `[key-list] delay` (1.0 s) with no next
  key, a float where a completion's opens (ADR 0315: the same anchor and top, or higher where it
  would not fit) says what every key that may follow does, as the dispatcher would resolve it
  now. Its first row has the keys typed and what the prefix is for. Under it the entries are in
  groups, each under its title in bold, in columns: the keys of one command, bold in the accent
  and ending at one place, then a few plain words from `bindings/key_names.rs`, which has each command's group too. A command with no words
  there, on a key the person binds, shows its name under Other, where a group of one goes as
  well; with 8 entries or fewer, or with one group, there are no titles. A prefix or a menu ends
  in `›`, in `KeyListPrefix` (ADR 0326, as amended). `[key-list.labels]` gives any key's
  words in place of oso's.
  A further prefix replaces the list at once, and any other key goes on as usual and closes it.
  The float is as large as its entries; what does not fit the window goes on pages of one size.
  `C-h` after a prefix that does not bind it shows the list at once, and while it shows, its next
  page, past the last the first; its last row says `C-h next page, 1 of 3  C-g leave`. A macro
  records none of these keys. It is not shown with a prompt or a menu, during a replay or
  `describe-key`, while the keys in progress are withheld around a secret (ADR 0044), or in an
  anchor with fewer than 30 columns or 9 rows. Over a selected web page it is drawn, and the page
  is frozen while it shows. A toast goes over it. `[key-list] enabled = false` turns it off.

## Reviews

An agent's changes are reviewed in a review buffer ([ADR 0122](adr/0122-agent-review.md)),
`*review: <scope> <project>*`, opened from the `review` menu (`C-c a V`, or
`C-u C-c a v`) in the review layout (below): `D` since the session's
baseline, `w` uncommitted, `u` unstaged, `s` staged, `b` the branch against its base (`C-u b`
names it), `c` a commit, `r` a range `FROM..TO`, `p` a pull request by its number (step 12b),
and `B` takes a baseline, keeping the menu open. While the project is not trusted, `T`, "trust this
project…", closes the menu and asks `trust-project`'s question ([ADR
0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)); it is left out in no
project, and for a worktree a space's start chose.
Each head's note counts the files it would show, as they come; the line under the title names the
project and how long ago the baseline was taken. Only a trusted project runs git. For a file just
opened, whose repository is still being found, the line says so and the menu's keys wait for it.

- The buffer is one stream: a title, then each file's header (status, path, `+n −m`), its notes
  and its hunks, `-` and `+` lines on bands of their own. Files read later show `reading…`, and
  the modeline says `reading n/m` until every file is read.
- `n`/`p` go to the next or previous hunk, `N`/`P` to the next or previous file, each with a
  count; `g` reads the files again, those in view first; `q` goes back; `?` lists the keys.
- Comments show as cards under their line, a bar in the author's face, `You  #7` or
  `Agent  #12 · new` while unread, with replies further in. `c` comments on a line or a hunk's
  header, or replies on a card; `e` edits your comment; `k` removes your comment with its thread,
  which `C-y` yanks back as text, each comment after a line `You  #7` or `Agent  #12` (a thread
  the agent wrote in stays in oso's kill ring, off the clipboard); `r` resolves a thread or opens
  it again; `a` folds agent cards to their first line; `{`/`}` go to the previous or next comment.
  A file's header counts its comments, the agent's and the unread. Outdated comments show above
  the file's first hunk, and a file no longer changed keeps its comments at the end, under
  `no longer changed  <path>`.
- A comment is typed in a draft in the prompt float, which grows with its text to 10 rows and
  wraps: `RET` breaks a line, `C-c C-c` keeps it, `C-g` drops it into oso's kill ring, off the
  clipboard. It takes Japanese at once, as a buffer does. A draft that holds secret text, or whose line or comment is gone, is not kept: it
  stays open, and `C-g` keeps its text.
- An agent's comment counts as read once you have had it whole on screen, unfolded, after a key
  of yours.
- `C-c C-c` gathers your comments that were not sent, outside threads you resolved, in the
  order the review shows them, into `*review message*` (ADR 0122, step 12): a line saying what
  to do, the scope, then each comment's `## path  L42 (new)`, its hunk in a `diff` fence (cut to
  30 lines around the comment past 60), the comment it replies to, and `Comment: …`. The echo
  area names the session it goes to. The buffer is yours: an agent may read it, never change it.
  There `C-c C-c` pastes it into the session, as `session-send` does, not submitted, and `C-u
  C-c C-c` picks the session by completion; `C-c C-k` drops it and shows the review again. Once pasted, the comments it
  held are drawn dimmed, but any changed meanwhile; one message waits at a time.
- **In a space** whose orchestrator is recorded ([ADR 0163](adr/0163-reviews-in-a-space.md)),
  the message goes to the orchestrator unless `C-u C-c C-c` picked a session, its first line
  naming the review's worktree; with the orchestrator stopped, it stays, and the echo area names
  the key that resumes or starts it.
- `Q` (`review-ask`) reads a question in the prompt and sends it at once, submitted, to the
  space's orchestrator (outside a space with one, to the review's session): a line saying what it
  is, the review's scope and worktree, then `## path  L42 (new)` and the hunk at point, the lines
  the region spans or an unchanged line, in a `diff` fence, and `Question: …`. The orchestrator's
  terminal shows in the layout's slot, the review staying selected. It goes to the orchestrator
  only for a review of one of the space's repositories or worktrees. Claude Code's input box is
  read from the screen: while it shows, the question is pasted, with any text the box held, and
  Enter goes as a key of its own at least 150 ms later, once the screen has changed since the
  paste and still shows the box (within 2 s, else it stays unsubmitted and the echo area says
  so); with no box (a dialog, a picker, bash or memory mode), nothing is pasted. A refused question shows the terminal and says why; a stopped orchestrator
  is offered to be resumed (`y`), the question held for it two minutes, its file judged for
  secrets again before it goes.
- **Starting one in a space** whose orchestrator is recorded (ADR 0163): `review-layout`'s menu
  asks for the repository by completion over the space's trusted ones, only with two or more,
  then opens `review-start` (`p` a pull request, `w` a worktree by completion, `.` this
  checkout), whose line names the repository; `w` and `.` open the review menu for the worktree,
  its line and counts that worktree's. `w` is unavailable, saying why, while the repository has
  one worktree. `p` says "Finding #N's worktree…" and opens the review on the worktree its head
  is checked out in, else on the main checkout.
- `C-x k` closes the review, asking first while comments of yours that were not sent, or a draft,
  would be lost; a review not shown is shown before the question.
- **The review layout** ([ADR 0160](adr/0160-the-review-layout.md)): a review a person opens
  takes the frame as the review at the left, three fifths, and the slot at the right, two
  fifths. The slot shows one thing at a time: the source `RET` goes to, the side `M-RET` or
  `C-u RET` shows, the message `C-c C-c` makes and the session `Q` asks (ADR 0163), each in
  place of the last, except that the session goes below whatever else the slot shows but
  `*Messages*`, the slot split in halves (ADR 0169): a later `RET` changes the top, a later `Q` the bottom. `C-c a v` (`review-layout`) goes
  back from the slot to the review where the person left it, and in the review puts back the
  windows from before the layout, exactly, as `q` and closing the review do. The two panes take
  the layout's left, the files pane the review's left. The windows are found by name, so a slot
  deleted by hand comes back with the next jump; each space keeps its own layout, and a zoom
  nests inside it. A restart keeps the layout but not the windows from before it.
- **A pull request a commit at a time** ([ADR 0167](adr/0167-reviewing-a-pull-request-a-commit-at-a-time.md)):
  `M-n` and `M-p` in a pull request's review step through its commits, each reviewed alone in
  the layout's left with its message under the title; merges and commits that change nothing
  are stepped over. `l` shows the commit list above the review: the whole pull request, then a
  row a commit with `▶` for the one shown, `✓`/`◐` for its hunks viewed, `●N` for its comments
  not sent and `↑` for one not pushed; `RET` shows a row's review, `SPC` shows it and stays.
  `C-c C-c` in any of them sends the comments of the whole and of each commit, a group each.
  After a paste or `M-x review-checkpoint` records the head, the list's second row, once the
  head moves, reviews what changed since, its commits marked `new` (after a rebase by patch-id);
  a mark and `RET` there review a range of commits.
- In a restricted project the commands and the menu's heads say "Reviewing runs git, which this
  project is not trusted to run: M-x trust-project", and `M-x trust-project` in a review asks about
  the review's project.

## Directory listings

`C-x d` reads a directory and `C-x C-j` lists the one of the buffer's file, with point on the
file, in a listing buffer named after the directory, `crates/`, as Emacs's dired shows it
([ADR 0134](adr/0134-a-directory-editor.md)). Listing runs nothing and opens no file.

- The first line is the directory, the home directory as `~`. Each row is the mode as `ls -l`
  writes it, the owner and group only when someone else owns a row, the size as `ls -h` (`-` for
  a directory), the time as `ls` and the name, a link's target after `->`; directories first,
  then by name or, with `s`, newest first. Backups ending in `~` are left out. `(` shows names
  only. Each listing keeps its own order and details; a new one, or one moved in place with
  `RET` or `^`, starts by name. `C-u s` reads the listing's `ls` switches: `-t`, `-S`, `-X`,
  `-v`, `-r` and `--group-directories-first` order the rows, `-a`, `-B`, `-h` and `-l` change
  nothing, and any other is refused with `Not honoured: …`. The modeline says `Dired by name`,
  `Dired by date`, or the switches.
- Names are in faces by kind: directories, links, broken links, files someone may run, and pipes,
  sockets and devices; the details are dim. A line break in a name shows as `\n`.
- Each row has an icon right before its name, as in the lists: a folder for a directory, a link to one, `.` and
  `..`, else the file's by its own name, and a quiet document for a program or a file of no language told apart, a
  pipe, a socket or a device. It is drawn over three blanks of the text, so copying gives blanks, and `w` the name
  alone. It stays in a narrow window. With `[ui] marks = "text"` there is none and no blanks for one
  ([ADR 0355](adr/0355-marks-and-icons.md)).
- A large directory shows what it has read every 50 ms, under `reading… N entries so far`; one
  that cannot be read says why.
- `n`/`p` (and `SPC`) go by rows to the name, `RET` (or `f`) opens a file or lists a directory in
  the same buffer, `o` does it in another window, `C-o` shows it in another window and stays in
  the listing (`..` the directory above, with point on the one left), `^` lists the directory
  above with point on the one left, `j` reads a file's path from the listing's directory and
  goes to its row's name, setting the mark where point was (a path not in the directory listed
  moves nothing, as in Emacs), `g` lists it again, `w` copies the names at the cursors (`0 w`
  their absolute paths), `W` shows an HTML file in oso's browser, in the browser area, `q` shows
  the buffer before. `C-x k` kills a listing, and `C-x b` goes
  back to one.
- A shown listing is listed again within a second of its directory changing, each window's
  point on the name it was on.
- `C-x C-q` edits the names in place, as wdired: only the names take typing, and a mark, a
  detail, a link's target or a line break says `Text is read-only`. `C-n`/`C-p` go to the next
  and previous name, undo takes back what was typed, and `C-c C-k` or `C-c ESC` gives every
  name back (`Changes aborted`); `C-x C-q` again ends it when no name changed, and with one
  asks `Buffer <name> modified; save changes?`. `.`, `..` and a name shown escaped stay as they
  are. A link's target after ` -> ` is edited too. The modeline says `Editable Dired`.
  Meanwhile the listing is not listed again, and is once the editing ends.
- `C-c C-c` (or `C-x C-s`) renames each file whose name changed and points again each link
  whose target changed. A new name may go into a directory below, made if missing; `..`, an
  absolute path or an empty part is refused before anything runs, as are two rows to one name.
  An emptied name leaves its row, and an emptied target points the link at `/dev/null`, as in
  Emacs. Each file already at a new name is asked about (`File … already exists; rename to it
  anyway?`): `y` writes over it, `n` leaves the row, `C-g` renames nothing. Swaps and cycles
  work. A file with unsaved edits stops it. Then the listing is listed again; there is no undo.
- `W` (`browse-url-of-dired-file`) shows the file at point in oso's browser, in the browser
  area, as a page with no script that loads nothing else from the disk or the network, opens
  no window or download, is named `*web*` and is withheld from agents. Only a regular `.html`,
  `.htm` or `.xhtml` file opens, a link where it leads; a directory, a file that may hold
  secrets, or anything else says why not. A web link of it opens, as an ordinary page, only with
  `F` or from its text (`t`). A restart does not carry the page. A build without the browser
  says `W needs the browser`.
- `E` (`dired-do-open`) opens the marked rows, or the row at point or the next rows with a
  count, each in the app the system picks for it, at most 10 at once; with no mark, `.` and
  `..` open as folders in the system's file manager. A link is followed to where it leads. A
  document, picture, sound or video (`pdf`, `docx`, `png`, `mp4` and the other endings ADR
  0319 lists), or a folder, opens at once. Any other file waits for a question that names it,
  `Open setup.xyz in the system's app? oso does not know .xyz as a document, picture, sound
  or video, and its app may run code from it.`, or for several `Open 3 files of types oso does
  not know (a.zip, b.html, notes)?`; `y` opens them with the rest, `n` or `C-g` opens nothing.
  Never opened, even after `y`: a program's or a launcher's name (`.app`, `.command`,
  `.desktop`, `.exe`, `.lnk` and the rest of ADR 0319's list), an executable file (on macOS
  unless its name is a listed type's), a folder that may be an app (on macOS one with another
  ending or a `Contents` entry), a pipe, socket or device, and a path the system's opener
  cannot be given safely. The echo area says `Opened report.pdf`, `Opened 3 files`, or `Opened
  2 of 3;` and why the first did not. It is the person's only: agents never run it
  ([ADR 0319](adr/0319-e-opens-listed-files-in-the-systems-apps.md)).
- `m` marks the row at point and moves down, `u` unmarks and moves down, `DEL` moves up and
  unmarks, each with a count, or over the rows a shown region covers; `U` unmarks every row and
  `t` toggles every mark. A mark is a `*` before the row, in the warning's colour with the row's
  name, and the modeline counts them: `Dired by name  3 marked`. Marks stay over a refresh.
  `U` says how many marks it removed.
- As in dired, `C-n`/`C-p` and `<down>`/`<up>` go by rows to the name too, and Shift selects
  with them; `e` opens as `f` does; `>` and `<` go to the next and previous directory's row
  (`.` and `..` among them, no link), or say `No more subdirectories`; `M-}` and `M-{` (also
  `* C-n` and `* C-p`) go to the next and previous marked row, from the other end once past the
  last, saying `(Wraparound for next marked file)`. `* /` marks every directory's row and `* @`
  every link's, in the shown region if there is one, `C-u` unmarking them, and each says how
  many changed. `* m`, `* u`, `* DEL`, `* !` and `* t` are `m`, `u`, `DEL`, `U` and `t`. `?`
  names the main keys.
- `d` flags the row at point for deletion and moves down, as `m` marks: a `D` before the row, in
  a terminal's red with its name, and the modeline counts them (`1 marked  2 flagged`). A row
  is marked or flagged, not both: `m` on a flagged row marks it and `d` on a marked one flags it;
  `t` leaves flagged rows. `x` deletes the flagged rows after the question `D` asks, or says
  `(No deletions requested)`. `M-DEL` (also `* ?`) reads `*` or `D` and takes that mark off
  every row, `RET` every mark.
- `% m` (also `* %`) marks the rows whose names a regexp matches, in the shown region if there is
  one, `C-u` unmarking them, and says how many changed. The regexp is the one
  `query-replace-regexp` reads (`\.md$`, not Emacs's `\.md\'`), ignoring case unless it holds
  an uppercase letter.
- `C` copies and `R` moves the marked rows, or the row at point, to a path read from the
  directory of the next window's listing (`C-u`: this one's). `D` deletes them after a question
  that names them, and `+` makes a directory with its parents. Before writing over anything, a
  question names what is there. Past half a second the echo area counts what is done, and `C-g`
  stops after the file in hand.

## Git status

`C-x g` shows the git status of the selected window's project in `*git: NAME*`, as magit's
status buffer ([ADR 0127](adr/0127-source-control-and-github.md), step 1a). It runs git, so only in
a trusted project; a restricted one says "The status runs git, which this project is not trusted
to run: M-x trust-project".

- The first lines are the head, `Head:     main 1a2b3c4 Subject`, the upstream with ahead and
  behind, and `Push:` when git pushes elsewhere; then, while a merge, rebase, cherry-pick,
  revert or `git am` is stopped (step 3a), what it is, such as `Rebasing: main onto 1a2b3c4, 2
  of 5; stopped at 5d6e7f8 Subject`, and a line naming its keys (see
  [What is stopped](#what-is-stopped)). Then the sections in magit's order, each
  `Heading (N)`: unmerged paths, untracked files, unstaged changes and staged changes. A file's
  row is its status letter, its path (a rename as `old -> new`) and its lines added and removed.
  Then the commits (step 2): `Unpushed to origin/main`, `Unpulled from origin/main`, at most
  256 each, and the 10 `Recent commits`, each row a short id and a subject; `RET` on one opens
  its review. They are read from what the last fetch left: a refresh fetches nothing.
- The sections' headings are bold and 1.2 times larger. The branch checked out is bold. Labels, a file's status letter, counts and
  a subject's last `(#123)` are quiet, and commits' ids faint
  ([ADR 0354](adr/0354-strength-weight-and-size-of-osos-own-text.md)). A graph and the pages of pull requests
  and issues look the same, with their headings at the text's size.
- The branch, each heading and each file have an icon, drawn over blanks of the text, so that copying gives blanks. The
  numbers of lines stand in one column past the longest path, in the narrowest window that shows the status. A path too
  long for that has its numbers right after it and no bar, and the others keep the column. Past the column, a bar of up to 12 cells says how large a change is beside the largest: filled for
  lines added, an outline for lines removed. A window without room for it has none. `[ui] marks = "text"` turns the icons
  and the bars off ([ADR 0355](adr/0355-marks-and-icons.md)).
- `TAB` on a file shows its hunks under it, as git's patch has them, in the diff faces; on a
  section's heading it folds the section (`…`); on a hunk it hides its file's hunks. A file that
  may hold secrets, an untracked or unmerged file and a submodule show why they have no hunks
  instead, and stage as a whole.
- `s` stages and `u` unstages what each cursor is on: a section's files, a file, or a hunk alone;
  a region stages each heading it holds. `S` stages every unstaged change of tracked files,
  `C-u S` also every untracked file listed, and `U` unstages every staged one. A write to the index has no time limit, and `C-g` stops it; it
  is refused while a commit runs. `$` shows the log of git's runs. A region inside a hunk
  stages or unstages only the lines it holds (step 1c). A hunk git no longer accepts is
  refused, which reads the status again and says so. A hunk's changed lines mark the words that
  changed, on the refined backgrounds.
- `k` discards what each cursor is on, lines too, after a question that names it: unstaged
  changes from the work tree, staged ones from the index and the work tree, untracked files
  deleted (at most 100 files and 64 MiB). Each file is kept first as one of git's objects for
  two weeks, but one that may hold secrets, which the question says; `M-x git-discarded` lists
  them in `*git discarded: NAME*`, where `RET` writes one back after a question, keeping what
  the file holds then; `g` reads the list again and `q` leaves it. An unmerged path, a
  submodule, a staged rename, a file with unsaved edits, a file with more than one name or for
  its owner's eyes only, more than 1000 files kept, and a discard while a commit runs are
  refused, before the question.
- `n`/`p` go to the next and previous heading, `M-n`/`M-p` to the next and previous of the same
  depth, `^` to the section holding point's. `RET` visits the file, at the line a hunk's line
  shows. `g` reads it again, `q` shows the buffer before, `?` lists the keys. `C-x k` kills a
  status, and `C-x b` goes back to one.
- It is read again when it becomes shown, on `g`, after each staging, and when a file of the
  repository is saved while it shows, each window's point kept on what it was on. What an agent
  does reads nothing: its save, or a status its command left shown, says `stale: g reads it
  again` in the modeline until the person's next key in it.

### Committing

`c` in a status opens the commit menu (step 1b): `- n` `--no-verify`, `- s` `--signoff` and
`- e` `--allow-empty` flip their switches, then `c` commits, `a` amends, `e` extends the last
commit with what is staged and keeps its message, and `w` rewords it alone. With point on a
commit of Unpushed or Recent commits, `f` makes a `fixup!` commit of what is staged for it at
once, and `s` opens a message for a `squash!` one (step 2); oso does not rebase, so `git rebase
-i --autosquash` in a shell folds them in.

- A commit, an amend and a reword open `*commit: NAME*`: the message, then `#` lines with the
  branch and the staged files, which are left out. Past 50 characters on the summary, past 72
  on a body line, and a second line that is not empty, show in the warning's colour. `C-c C-c`
  commits, `C-c C-k` cancels, and `M-p`/`M-n` bring back the last 20 messages committed or
  cancelled.
- git runs the repository's hooks, with no time limit: the echo area counts the seconds, `$` in
  the status shows `*git log: NAME*` with what git and its hooks wrote, and `C-g` there or in the
  status, or `k` in the log, stops it (`SIGTERM`, then `SIGKILL` after 5 s). A commit that fails
  keeps its message and says `commit failed (hook pre-commit): $ shows the output`, adding `;
  C-c C-f asks the session to fix it` when an agent session runs in the worktree.
- The worktree's agent session (step 6a): `C-c C-d` in the message pastes it a request for a
  draft, which it gives back with `draft_set`, above the `#` lines, the person's own text kept
  below as `#` lines. `C-c C-f` in a failed commit's message, or `F` in the log, pastes it the
  failed run's output to fix. Each paste shows the session, not submitted: the person reads it
  and presses Enter there.
- Nothing staged, an amend before the first commit, an empty message, a second message while
  one is open, or a second commit while one runs, is refused before git runs. `C-x C-c` and
  `oso-restart` ask while git commits.
- A hook gets oso's allowlist of variables, `XDG_CONFIG_HOME`, `SSH_AUTH_SOCK`, `GNUPGHOME` and
  `GPG_AGENT_INFO`,
  and the names `[git] pass_env` lists, passed on from oso's own environment; `PATH`, `LD_*`,
  `DYLD_*` and git's own `GIT_*` are refused there.

### Remotes

From a status (step 2), each run as a commit's: no time limit, the repository's hooks, `$` for
its output and `C-g` to stop it, one at a time; the echo area shows git's progress, and the
status is read again after.

- `P` opens the push menu: `- f` pushes with `--force-with-lease`, after a question that names
  the commits it would drop there, and `- n` skips the pre-push hook; then `p` pushes the branch
  to where git pushes it (`@{push}`), `u` to its upstream, and `e` elsewhere, read as
  `REMOTE/BRANCH`. With no push target or no upstream, a prompt asks for the remote, and `u`
  sets the one picked as the upstream. Never a plain `--force`. A plan that comes back once the person
  has left the status, or opened another prompt, opens nothing and says to press `P` again.
- `F u` pulls the upstream, fast-forward only; a branch gone apart from it is refused. With the
  pull menu's `- r` it rebases onto the upstream (`git pull --rebase`), and with `- m` merges
  it, a fast-forward when it can be and else a merge commit with git's message (`git pull
  --no-rebase --ff --no-edit`); both on is refused (step 3a). A pull that stops on a conflict
  says so, and the status shows it stopped. `F p` pulls the same way from where `P p` pushes,
  and is refused, setting nothing, when the branch has no push target; `F e` from a
  `REMOTE/BRANCH` read in a prompt over the remote branches the repository tracks, which takes
  one not fetched yet as typed, with the switches the menu had when it opened; a list that comes
  back once the person left the status says to press `F e` again. A remote whose name starts
  with `-` is refused: `git pull` would hand it to `git fetch` as an option
  ([ADR 0225](adr/0225-pull-from-the-push-target-or-elsewhere.md)).
  `f u` fetches the upstream's remote and `f a` every remote, pruning what each deleted.
- git runs with no terminal: a password, a passphrase or a key it cannot get fails at once, and
  the echo area says to set up a credential helper or `ssh-agent`, or to push from a terminal.
  The proxy variables (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY`, either case) are
  passed on.

### What is stopped

While a merge, rebase, cherry-pick, revert or `git am` is stopped (step 3a), from a pull or a
terminal, the head says what and where, and the conflicted files are under Unmerged paths:
`RET` visits one with its markers, and `s` stages it once resolved.

- `C-c C-c` (`git-continue`) goes on: `git rebase --continue` and the like, with the
  repository's hooks and the message git prepared, as a run of its own. It is refused while
  unmerged paths are left, naming `s`.
- `C-c C-s` (`git-skip`) skips the commit it stopped at, or `git am`'s patch, after a
  question that names the commit; a merge has no skip.
- `C-c C-k` (`git-abort`) aborts, after a question that says what goes and where `HEAD` goes
  back to.
- A `y` runs only for the status it was asked over, and only if what is stopped is still what
  the question was asked over: the same commit, branch, start and step.
- A bisect is shown only: `git bisect reset` in a shell ends it.
- While one is stopped, the commit menu's heads and a pull are refused, naming `C-c C-c` and
  `C-c C-k`; staging, discarding, pushing and fetching stay.

### Stashes and branches

From a status (step 3b), each run as a commit's, with the repository's hooks and `$` for its
output.

- **Stashes** show after the staged changes, `Stashes (N)`, each row `stash@{N} On BRANCH:
  message`, every stash of the repository, as the worktrees share them. `RET` on one opens its
  review, the changes it holds against where it was made. `z` opens the stash menu:
  - `z` stashes the changes after a prompt for its message, empty for git's own, and `- u`
    takes the untracked files too; `i` stashes the staged changes alone (`--staged`, step 3c),
    refused with `- u` or while a file has unstaged changes too, and `x` stashes them all but
    keeps the staged ones (`--keep-index`);
  - `a` applies the stash at point and keeps it, `p` pops it, and `k` drops it after a question
    that names it. With point on none, a prompt asks which.
  - A stash is acted on by its id: an apply gives git that id, and a pop or a drop finds git's
    own `stash@{N}` for it just before git runs, so that one another worktree pushed meanwhile
    does not take its place; one gone is refused. A prompt's answer names a stash it listed. The
    echo area names a stash by its subject. One that does not apply cleanly leaves its files
    under Unmerged paths, and a pop keeps it.
- **Branches:** `b` opens the branch menu, each head reading its branch in a prompt, local
  branches before the remotes':
  - `b` checks one out; a remote's makes a local branch that tracks it.
  - `c` makes a branch and checks it out, and `n` makes one only: first where (`HEAD`, a branch,
    or any revision typed), then its name.
  - `m` renames one, the branch checked out first.
  - `k` deletes one: a branch merged into its upstream, or `HEAD` with none, goes at once; one
    that is not asks first, naming the commits only it holds, or saying oso could not tell, and
    goes only if it has not moved since. One checked out in another worktree is refused, naming
    `worktree-remove`; the one checked out here is not listed.
  - A prompt opens only while the person is still in that status with no prompt open; else the
    echo area says to ask again. A branch or a start picked goes to git as the ref listed, a
    remote's in full.
- **Merging** (step 3c): `m` opens the merge menu, each head reading a branch in a prompt, as
  `b b` lists them, but the one checked out; the run thread then plans it, and a question names
  the branch, its commit, how many commits it brings and where it goes:
  - `m` merges it with a merge commit (`git merge --no-ff`), its message `Merge branch 'NAME'`
    (`Merge remote-tracking branch 'REMOTE/NAME'`, and ` into BRANCH` but into `main` or
    `master`); a conflict stops it, as a pull's merge does.
  - `s` squashes it into the index (`git merge --squash`) and commits nothing: `c c` commits it.
    A conflict leaves its files under Unmerged paths, with no merge to abort.
  - git is given the commit the question named, not the name. A branch already in `HEAD` is
    refused before the question; once the branch or `HEAD` moved since it, the merge is.
- **Tags** (step 3c): `t` opens the tag menu, each head reading a tag in a prompt, newest first,
  then, for a remote, the remote when there are several; a question names the tag, its id and
  the remote, and only its `y` acts:
  - `k` deletes a local tag, giving git the id the question named, so that a tag that moved
    since is not deleted.
  - `p` pushes a tag to a remote, never forcing over another of the name there.
  - `K` deletes a tag from a remote, any name typed: oso reads the remote's id first and leases
    it, so that a tag that moved there since is not deleted.
- While something is stopped, checking out, making a branch to check out, merging, applying and
  popping are refused, naming `C-c C-c` and `C-c C-k`.

### Graph

`C-x v l`, or `l l` in a status, shows `*graph: NAME*`: the branch's commits in git's
topological order, children before their parents, one row each (ADR 0127, step 4).

- A row is the lanes in box-drawing cells, each lane in a colour of its own, the commit as `●`;
  then the short id, the refs on it (`HEAD`, branches, remote branches, tags), the subject, the
  author and the date, `YYYY-MM-DD`.
- The `l` menu, in a status or a graph: `l` the branch checked out, `a` every ref, `o` another
  ref, read in a prompt over the branches, `HEAD` first, or any revision typed.
- In a graph: `RET` reviews the commit at point, `w` copies its id, `a` shows every ref or the
  branch again, `g` reads it again, `n` and `p` move a line, `q` leaves it.
- What a graph's keys do with a commit (step 4b): `m` marks it, and `RET` with two marked reviews
  the range between them; `c` checks out the branch on its line, asking which if there are
  several, or the commit, detached, after a question; `b` makes a branch there and `t` a tag,
  `C-u t` an annotated one; `C` cherry-picks the marked commits, oldest first, or the one at
  point, and `V` reverts it, each after a question. A merge's revert is refused. While
  something is stopped, `c`, `C` and `V` are refused, and a pick or a revert that stops is the
  status's to go on with.
- It reads 2,000 commits at a time, the next as point nears the end, up to 50,000, then says a
  narrower scope shows the rest. At most 16 lanes are drawn, `┄` past them.
- Its filters (step 4c), each read over every commit of the scope, not only those shown: `/`
  asks for a message's pattern; `f` opens the filter menu, `m` the message, `a` the author, `s`
  a string a commit adds or removes (`-S`), `g` a pattern a changed line matches (`-G`), `d`
  since and `u` until a date, `YYYY-MM-DD` or `N days|weeks|months|years ago`; `i` the message
  not matching, `n` no merges and `c` any case, which stay in the menu; `x` clears them all. A
  prompt opens holding its filter's value, and an empty answer clears it; the menu shows each
  value. The heading names each filter set, its value in gold, as is what the message's and the
  author's patterns match in a row; the modeline counts them; with none matching, a line says
  so. A graph filtered by anything but dates draws one lane, as a file's log does. Filters stay
  through a new scope until cleared. A search of the changes may take up to a minute a page;
  any newer read stops it.

### Annotation

`C-x v g` shows `*annotate: NAME*` for the current file, as Emacs's `vc-annotate` (ADR 0209):
each line of the buffer's text as it is now, after columns in Emacs's shape, `HASH (AUTHOR DATE
LINE) `: the commit's first 8 hex digits, the author as wide as the widest, at most 12 cells,
the date, `YYYY-MM-DD`, and the line's number, right-aligned; a name column after the digits
too when a line came from another name of the file. A line no commit has says `(uncommitted` where its author and date
would be. `C-u C-x v g` annotates a revision read in a prompt.

- Each line's own text takes its commit's age, eighteen steps from red, the newest of the
  file's commits, to blue, the oldest; `uncommitted` and its lines' text are magenta. The
  columns keep the text's own face. A dark theme draws the text in the colour, a light theme
  fills the cells of the text alone, as Emacs's, behind the current line's band.
- `RET` goes to the same line in the file, saying when the lines may differ; `v` hides or shows
  the columns; `g` reads it again; `q` leaves it.
- Revisions (step 2): `p` and `n` the previous and the next revision that changed the file,
  following renames, with a prefix argument that many; `a` the revision before the line's
  commit; `j` the line's commit; `w` the buffer's text again; each in the same buffer, point on
  the same line, the modeline saying `at ID`. `L` shows the graph from the line's commit, `d`
  and `=` review it filtered to the file, `D` review all its files.
- `l` (step 4) shows the file's log in the project's `*graph: NAME*`: the commits that changed
  it from the line's commit, newest first, following its renames, under `Commits of NAME from
  ID, following its renames`, in one lane, point on the line's commit. The graph's keys work on
  its rows; `a` shows every ref instead.
- `f` (step 3) shows the file as the line's commit holds it in `*NAME at ID*`, read-only and
  highlighted as its name says, at the line's line there; past 8 MiB or binary it says so. The
  buffer goes once no window shows it.
- Once the file's buffer changes, the modeline says `stale: g reads it again`, and the person's
  save reads it again while it is shown. A revision's annotation says `at ID`.
- Pull requests (step 5a), through `gh`: the status's head says `PR:       #12 TITLE  open,
  approved  ✓ 12 ✗ 1 ● 2`, `stale` if it is not the commit checked out. `N` opens the pull
  request menu: `v` shows `*pr: NAME*` (its state, branches, description, checks, review
  threads, unresolved first, and the conversation), `k` the same at its checks, `o` opens it in
  the browser after the echo area shows its address, `l` lists the open ones. In those buffers
  `RET` visits a thread's file at its line, shows a check's address, or shows a listed one; `o`
  opens, `w` copies an address, `g` reads it again, and `r` reviews the pull request (ADR
  0122, step 12b), `*review: pull request #N <project>*`, the echo area saying `Reviewing #N,
  its head commit shows · BRANCH · TITLE` (or `checked out here, so the work tree shows`, or the
  worktree the review menu's `p` opens it in), and `Fetching #N's commits from REMOTE: closing the review stops it` while it fetches.
- Making and merging (step 5a-2): `N c` opens `*pull request: BRANCH*`, the branch's commit's
  message or its commits' subjects above the template, its first line the title; `C-c C-c` makes
  it, asking first to push a branch with no upstream or ahead of it, `C-c C-k` cancels, `M-p`
  and `M-n` walk the messages kept. `- d` makes a draft, `- b` reads the base. `N m` opens the
  merge menu: `s`, `m` or `r` after a question naming the pull request, its base, the method and
  its head; `- d` deletes the branch on the remote.
- Each worktree's open pull request (step 5b-2) shows on its `*Worktrees*` row and beside its
  branch in the `*Spaces*` tree, as `PR #12 open, approved ✓ 3 ✗ 0 ● 1`.
- In `*pr: #N*` (step 6b), `x` sends the check on the line to an agent session, `X` every
  failing one with the logs of at most 8 Actions jobs, `c` the review thread on the line and
  `C` every unresolved one, through `*review message*`: GitHub's words under a line saying they
  are data, quoted or fenced, the comments of others than you and the repository's owners,
  members and collaborators left out and counted, as a fork's logs are; `C-c C-t` there takes
  them in above the end of what GitHub said.
- Issues (step 5b-1): `C-x v i`, or `N i`, shows `*issues: NAME*`; `RET` shows `*issue: #N*` with
  its comments; `w` opens `*Brief*` for a worktree session on `issue-N-SLUG`, the issue's text
  under a line telling the agent it is data; `o` opens it, `y` copies its address, `g` reads
  again.

## Echo area

- A single line at the bottom of the frame shows messages such as "Saved"
  and errors, including caught command panics, until the next key.
- An error is drawn after a circle with "!" (`✕` as text) in the error face. It says that something went wrong: a save
  that did not happen or that the disk did not confirm, an operation that gave back an error, a caught
  panic (`Editor::error`, `CommandError::failed`). A refusal such as "End of buffer", an undefined key
  and mistyped input are messages. An error's words are in the text's colour, as every message's are. The mark
  is only drawn: the control socket and the agent channel read the line as before
  ([ADR 0301](adr/0301-errors-that-look-like-errors-and-messages-as-toasts.md)).
- A notice (`Editor::notice`) is news from the background that no key of the person's caused: a
  session is done, failed, needs input or is ready for review; a request no longer waits for them;
  or an agent did something that asked them nothing. It goes from the line, or as a toast, after
  5 s or at the next key, whichever is first (`app/notice.rs`), and `*Messages*` keeps it. The 5 s
  count only while oso's window is in front and not hidden and no keys in progress show in its
  place, and start again once it is back in sight. Then `get-state`'s `echo` and the agent channel
  say nothing, as after a key. An error, a refusal and the answer to a key stay until the next key.
  `Editor::notice`'s doc comment has the rule a line must meet; in doubt it is a message
  ([ADR 0301](adr/0301-errors-that-look-like-errors-and-messages-as-toasts.md), "Notices go by
  themselves, as amended").
- The minibuffer no longer lives there, so the line is for messages only, and for
  what is being typed: `C-x-` or `C-u 5-`, in bold, which comes ahead of any message (ADR 0354).
  After a prefix key's keys comes what it is for, in the quiet colour: `C-x-  Files, buffers, windows`,
  the key list's title, where the row holds it whole (`app/draw/echo.rs`, ADR 0301). `get-state`'s
  `echo` has the keys alone.
- Under `[ui] messages = "toast"` the frame has no echo area, on one grid or as cards, and the
  windows take its row. `Editor::set_toasts` takes the setting and lays the frame out again when
  it changes ([ADR 0301](adr/0301-errors-that-look-like-errors-and-messages-as-toasts.md), B2).
  What the line would say shows in the selected window, or in the buffer float that holds the
  keys:
  - A message is a toast, one float at the top right, under the header, or at the bottom right
    while the cursor is under that. Its text is in the scaled font, in a box placed in points off
    the cells (`app/draw/toast/place.rs`, `PaneRows::Boxed`); on the cells in the base font where
    its anchor is too low. It is at most 40% of the window's width and at least 30 columns, and two rows at most, or as many as there are,
    wrapped after a space and cut with `…`; two rows are made as even as they can be. An error
    keeps half; oso's own words that two rows of 40% do not hold take up to half, so none is cut
    more than before; what is at point (`Editor::echo_at_point`), a diagnostic or a link's
    target, keeps to 40% (`app/draw/toast/width.rs`). One shows at a time, until the next key,
    or a notice's 5 s, as the line. An error's toast has an edge and a circle
    with "!" (`✕` as text) in the error face.
  - A done word (`Editor::done`, `Editor::echo_done`, `Editor::done_unlogged`) shows dim in the
    selected window's header, left of its right group, or in place of the project and the space
    where the blanks do not hold it (`app/draw/tiled/header/done.rs`), and a toast where neither
    does. It goes after 1.5 s or at the next key, whichever is first (`app/done_word.rs`); the
    echo area keeps it until the next key. In a buffer float or over a page it is a toast as any
    message. `Editor::done`'s doc comment has the rule a word must meet; in doubt it is a
    message (ADR 0301, as amended). A window with fewer than 34 columns
    or 5 rows gives the editing area instead. A jump's line shows as a message does. From a
    conversation or its composer, the toast and the search card are on the conversation's text
    above the composer, so neither covers the draft (ADR 0315, as amended).
  - Keys in progress and an undo's progress are the keys tell, a toast at the bottom left, or at
    the top left while the cursor is on that row. What a prefix key is for comes after its keys, as
    on the line, where one row holds both. The key list says the keys itself while it
    shows, with no tell.
  - isearch and query-replace read in the search card, one row at the window's bottom, or at its
    top while the primary cursor is on the last row; an input method composes there, and a
    message leaves it. In a narrow window isearch's label gives way to what was typed.
  - Over a selected web page the toasts are native chips on the live page, which open and fade
    as toasts do ([ADR 0299](adr/0299-one-float-style-with-motion.md)). An ask of one row, as
    find in page, and a search read on the ask line, a chip at the page's bottom. On a page
    under 48 columns the line cuts a label and names no keys, and a question it does not hold
    whole is a float
    ([ADR 0323](adr/0323-a-selected-pages-tells-and-asks-on-its-overlay.md)).
  - `get-state`'s `echo`, the agent channel and what is withheld around a secret buffer are as
    with the line. Below, "the echo area" is also what stands for it under toasts.
- Every message is also appended to the `*Messages*` buffer, which `C-h e` shows, and until
  `C-x b` leaves. What a command says while a secret buffer is shown stays out of
  `*Messages*` and the log, and goes from the line once the window moves on. An
  undefined key and "Quit" reach only the line
  ([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)).
- `C-h l` shows the last 300 keys oso received in `*Lossage*`, each with what it ran, and
  `C-h k` reads a key sequence and says in `*Help*` what it runs, without running it. Keys typed
  where secrets may be show as `<hidden>`, as do characters sent to a terminal
  ([ADR 0150](adr/0150-view-lossage-and-describe-key.md)).
- `C-h b` lists in `*Help*` the keys of the keymaps active now, one section a keymap, the one
  that takes a key first at the top: the minor modes', the major mode's, the user's
  `[keys.global]` and the global keymap. A key a keymap above takes is marked shadowed in the
  one below, and one the user leaves undefined says so. `C-h m` lists the major and minor modes'
  keys with each command's summary; `?` runs it in a review, its files pane, a pull request's
  commit list, a git status and `*pulls: SPACE*`, whose float it closes, and `h` in Dired
  ([ADR 0284](adr/0284-describe-bindings-and-describe-mode-from-the-live-keymaps.md)).
- `C-h f` reads a command's name and shows in `*Help*`, selected, the keys that run it here and
  its documentation; `C-h w` says those keys in the echo area; `C-h a` lists in `*Apropos*`,
  not selected, the commands whose names match a word, two of a list of words, or a regexp,
  each with its keys and summary. The keys come from the keymaps active now and the menus
  they open, the user's among them; commands the host hides are not there
  ([ADR 0290](adr/0290-describe-function-where-is-and-apropos-command.md)).

## Emergency copies

After a crash, oso offers what it saved ([ADR 0064](adr/0064-recovering-an-emergency-copy.md)). Nothing
takes a key from the person:

- A notice in the echo area and `*Messages*`: `notes.txt has an emergency copy, from 12 min ago: C-h r`.
- `[emergency copy]` first on the modeline of a buffer whose file has one, until it is answered.
- `C-h r` shows `*Emergency Copies*`, one row per copy, the newest first, and goes back from it.

```
3 emergency copies.  v look  = compare  r recover  d delete  g refresh  q back

todo.txt        12 min ago  panic    1234 B  file unchanged   /home/me/notes/todo.txt
plan.txt        2 days ago  exit      420 B  not open         /home/me/notes/plan.txt
1a2b3c4d5e6f…   3 days ago  ?          88 B  unknown          /state/oso/emergency/1a2b3c4d5e6f7a8b-1790000000-77-0.txt
```

- A row starts with the file's name, taken from its path, as a window cuts a long row at its edge. Names line up, and take at most 32 cells. The whole path comes last.
- `v` or `RET` shows the copy's text, read-only, and `=` a line diff with its file. `q` goes back.
- `r` shows the text, and `r` again there puts it in the file's buffer as one undo step. Nothing is
  written until `C-x C-s`, and the copy goes once that has reached the disk.
- `d` says what it does, and `d` again deletes that copy for good. Held down, a letter here answers once.
- A copy of a file not open needs `oso PATH` or `C-x C-f`, which starts at the row's path.

## Header and modeline

- Each window has its own status row: its header, its first row, by default, or its modeline,
  its last row, under `[ui] window_line = "modeline"`
  ([ADR 0300](adr/0300-a-pane-header-in-place-of-the-modeline.md)). Both say what `Status`
  holds; only the tip crate's drawing differs (`app/draw/tiled/header.rs`,
  `app/draw/tiled/modeline.rs`). The selected window's row is drawn active, and segments
  about the frame, such as `Agent`, show only there
  ([ADR 0112](adr/0112-window-splits.md)).
- The header ([ADR 0300](adr/0300-a-pane-header-in-place-of-the-modeline.md),
  [ADR 0314](adr/0314-what-the-pane-header-shows-beyond-0300.md)):
  - At the left, the warnings, then a rounded pill: the modified mark (`●`, or `%` while
    read-only, drawn as a lock where marks are images), the name and the mode, dimmed. The
    selected window's pill is in `Face::Modeline` on `BgMode`, its name bold (ADR 0354); another's is on `BgFloat`, its
    words quiet, in `Face::Prompt` (ADR 0326).
  - Under cards the name, a page's site, is 1.2 times as large, and the header has room over its row
    (`FrameLayout::header_room`), pixels of the card in which a click is on the row. The row, the pill and the name
    are placed in it by `app/draw/tiled/header/name.rs` (ADR 0300, "A roomier header with a larger name, as amended").
    Without cards the name is one of the row's words, as in a modeline.
  - The icon of what the window shows is before the name and as large, from `app/draw/icons.rs`, as in the lists
    (`app/draw/tiled/header/icon.rs`, ADR 0355). It counts with the name's cells, so a narrow row cuts the name and keeps
    it. A web page's is before whether the page is secure, and goes before the site does.
  - At the right, the frame's marks, then groups two blanks apart, ` · ` between the parts of one
    (ADR 0326): the state (the server's and its counts, a terminal's or a session's note, what
    waits, how far an update of oso's is); the position and the region's size; where the window belongs (the project,
    `restricted` and the space, a project and a space of one name said once); the encoding (`Shift_JIS CRLF`) unless
    it is `UTF-8 LF`; and `Def`. The state is quiet, and the position and where the
    window belongs are faint (ADR 0354). While a language server starts, `lsp` is faint and its letters light
    up in turn, 375 ms each and after 10 s a second each, unless `[sessions] spinner = false`. A hairline, the cards' edge face or the divider's, runs between
    the left and the right.
  - A narrow row drops an update's bar, the encoding, what waits, the space, the project, the
    note (cut at its end first), the mode, the server's state, the region's size, the position and
    the update, in that order, then cuts the name in its middle, keeping its extension (`minibuffer::cut_middle`).
  - An update of oso's (ADR 0212): `dist-31 ━━━━━─────── 42%` while it downloads, and
    `⠹ dist-31 verifying 3/4` or `installing 2/4` after, its mark turning as `*Spaces*`' does
    and drawn as the same two arrows (ADR 0355). The
    bar's filled part and the mark are green, as what runs is (ADR 0326). The app gives it to the
    drawing (`app/browser_update/shown.rs`), so `Status` and get-state say nothing of it. A
    modeline ends with it, without the bar.
  - A window not selected keeps its warnings, its pill and its error and warning counts.
  - A window that shows a page has a header of its own parts and order (ADR 0328); see "Windows"
    above.
- The region's size, `2L 7c`, while the selected window's region shows: the primary region's
  lines touched and characters, from the rope in logarithmic time (`Status::region`). It
  follows the position in the header and the state in the modeline, so a narrow row loses it
  before the position. get-state's `modeline` says it; the agent channel's does not
  ([ADR 0294](adr/0294-the-screen-as-text-for-agents.md)). Where the state says no position, it says
  nothing.
- M2 contents:
  - a warning when the file contains bidirectional control characters
  - a warning when the file changed on disk while the buffer has unsaved
    changes, or when the file is gone from disk
    ([ADR 0083](adr/0083-reloading-files-changed-on-disk.md))
  - a warning when an emergency copy of the file waits for an answer
  - buffer name and modified marker
  - loading progress, while a file is loading
  - line and column, plus the cursor count when there are several cursors
  - major mode
  - encoding and line endings
- The warnings come first, so that no name can push them off the row. A long name is
  cut to what the rest leaves.
- A buffer that may hold secrets shows `secret` for the line, the column and the cursor
  count, and a file not yet judged shows none of them.
- A frame of two rows has no modeline, and its warnings go first on the echo row; with no
  echo row, as under toasts, it keeps its status row. A frame of one row has no place for them
  ([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)).
- The project, after the name: its root's last component, cut to 24 cells, then
  `restricted` in the dim face, as `Agent` is, while the record of trusted projects
  does not trust it, also while that record is unread or refused. A buffer in no project
  shows neither ([ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)).
  `M-x trust-project` asks "Trust ~/src/oso? Its code may run through language servers,
  formatters and git hooks (y or n)", with the verbs `trust` and `keep restricted`. `y` records
  the root in `trusted-projects`, beside `config.toml`, says `Trusted ~/src/oso` and drops
  `restricted`. A review, a git status, a graph, an annotation, a pull request and the list of them
  take the project they are of. `M-x untrust-project` takes the line out without asking and says
  `~/src/oso is restricted again`.
- The space in front, after the project, in the selected window's alone: its display name,
  cut to 20 cells, in the dim face, as `restricted` is
  ([ADR 0159](adr/0159-space-new-starts-the-orchestrator-and-display-names.md)).

## Cursor

- A **box** cursor that does **not blink**. It covers its character's
  cells: two for a full-width character, the whole escape for `\xFF`, one
  on a tab (built in M1-6).
- With multiple cursors, every cursor but the primary is drawn as an outline of its box in
  a dimmer colour, the theme's prompt colour, over the glyph as it is; the primary keeps its
  filled box ([ADR 0091](adr/0091-multiple-cursor-keys-and-m-y.md)).
- After a large jump or scroll, the cursor position flashes briefly
  (beacon-style, [ADR 0097](adr/0097-visual-aids.md)).

## Point by number

Emacs's keys ([ADR 0190](adr/0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)):

- `M-g c` (`goto-char`) reads N in "Goto char: " and goes to character N, counting from 1, with
  one cursor left and no mark set. Characters are Unicode scalar values, as Emacs counts them;
  one inside a cluster (a combining mark, the `\n` of a `\r\n`) goes to the cluster's start.
- `M-g TAB` (`move-to-column`) reads N in "Move to column: " and moves every cursor to display
  cell N of its line, from 0. A column inside a tab or a wide character goes past it, and one past
  the line's end stops there.
- A numeric prefix argument stands in for either prompt. Both grow a shown region and select with
  Shift.
- `M-g g` (`goto-line`) reads N in "Go to line: " and goes to the start of line N, a line before
  the first to the first and one past the last to the last
  ([ADR 0072](adr/0072-floating-windows-the-minibuffer-and-questions.md)).
- `M-g M-g` is the author's `consult-goto-line`
  ([ADR 0233](adr/0233-previews-in-the-window-behind-as-the-authors-consult.md)). As digits are
  typed, the window behind the float shows that line, with line numbers while it reads, as
  `consult-goto-line-numbers` does. Its cursor is drawn hollow there and the view recentres when
  the line is out of it; the window itself moves nothing until `RET`. `N:COLUMN` goes COLUMN
  characters into the line, at most to its end. Other text says `Enter a number.`, shows the
  window's own place, and `RET` leaves the prompt open. A numeric prefix argument gives the line
  with no prompt.
- `C-x C-n` (`set-goal-column`) makes the cursor's display column the buffer's goal column:
  `C-n` and `C-p` then go to it on every line, even from a line's end. `C-u C-x C-n` clears it.
  A restart does not carry it.
- `C-<left>`, `M-<left>`, `C-<right>` and `M-<right>` move by words, as `M-b` and `M-f`;
  `C-<home>` and `C-<end>` go to the buffer's ends, as `M-<` and `M->`. macOS may keep the `C-`
  arrows for Mission Control and Spaces.

## Themes

[ADR 0089](adr/0089-built-in-themes-switched-at-run-time.md):

- Four themes of oso's own: `dark` (near-black, the default), `light`, `dusk` (dark grey) and
  `amber` (near-black under warm text). Thirteen with a palette of others, two of them light:
  the guide's table names them ([ADR 0376](adr/0376-themes-from-free-palettes.md)).
- `M-x load-theme` picks one through a completion. It opens on the current theme and draws the
  frame in the theme selected; `RET` keeps it, with the font it names, and any other way out draws
  the theme from before ([ADR 0291](adr/0291-load-theme-previews-the-selected-theme.md)). `<f5>`
  (`toggle-theme`) switches between `dark` and `light`, or the pair `[theme] pair` names in
  `config.toml`.
- The choice is remembered across starts, and wins over `[theme] default` until that name
  changes ([ADR 0108](adr/0108-the-user-configuration-file.md)). oso does not follow the OS's
  dark or light appearance.
- The app's own appearance is the theme's kind, dark or light, so web pages with dark colours use
  them in a dark theme, and open ones follow a switch
  ([ADR 0329](adr/0329-web-pages-follow-osos-dark-or-light-theme.md)).
- A switch redraws once. In oso's own themes, text that is read keeps 7:1 contrast and secondary
  labels 4.5:1. In one with a palette of others, code keeps the palette's colours: at least 3:1 on
  the background, and on each band no less than the theme's own floor. In every theme, a
  question's label has a colour no buffer text has.

## Paragraphs, sentences and pages

Emacs's keys ([ADR 0190](adr/0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)):

- `M-}` and `C-<down>` go to the end of the paragraph, `M-{` and `C-<up>` to its start, and
  `M-h` marks it. A line of only spaces, tabs and form feeds separates paragraphs, and one that
  starts with a form feed starts one. In Markdown, a heading or a fence line is a paragraph of
  its own. Forward stops at the first separating line after the paragraph, back at the last one
  before it.
- `M-e` goes to the end of the sentence, `M-a` to its start; `M-k` kills to its end, and
  `C-x DEL` back to its start, appending to a kill just before. A sentence ends at `.`, `?`, `!`
  or `…`, with any closing quotes and brackets, before one space or a line's end; at `。`, `！`,
  `？` or `．` with no space after; and at its paragraph's end.
- `C-x ]` goes to the next page, `C-x [` to the start of this one, and `C-x C-p` marks it. A page
  ends at a form feed at a line's start.
- They take a count, and a negative one goes the other way. They move every cursor, grow a
  shown region, select with Shift, and stop at the buffer's edge with no message. `M-h` and
  `C-x C-p` put the old mark in the ring and show the region; again, or while a region shows,
  they move the mark on.
- macOS keeps `C-<up>` and `C-<down>` for Mission Control while its shortcuts are on; `M-{` and
  `M-}` always reach oso.

## Mark and region

As Emacs with `transient-mark-mode` and `shift-select-mode`
([ADR 0071](adr/0071-mark-and-region.md)):

- The region is shown only while it is active: from `C-SPC` (or `C-@`), `C-x C-x` or `C-x h`, or a
  motion with Shift, until an edit, `C-g`, `C-SPC C-SPC` or another buffer in the window. A region
  from a motion with Shift ends with the next motion without it.
- It is a background colour only, the theme's `region`: text keeps its own colour,
  and boxes, the cursor and a preedit's underline are drawn over it. A row whose line break is in
  the region is filled to the window's right edge.
- `C-u C-SPC` and `C-,` go back through the mark ring, 16 marks. `M-<` and `M->` set the mark where
  the cursor was, and the echo area says "Mark set".
- With several cursors, each has its own mark, and all regions show or none. Regions that come to
  overlap merge into one.
- During a composition the region stays, and the preedit pushes it as it pushes the text.
- `M-@` (`mark-word`) sets every cursor's mark N words on, where `M-f` would go, and shows the
  region; again at once, or while the region shows, it marks N more words, away from the cursor
  with no prefix argument ([ADR 0190](adr/0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)).
- A global mark ring, as Emacs's, keeps 16 places: a mark set in another buffer than the newest
  place's adds one. `C-x C-SPC` and `C-x C-@` (`pop-global-mark`) go to the newest with one cursor,
  in its buffer, and put it last, so that repeating them goes round. The places follow edits, a
  killed buffer's go, and a restart does not carry them. `get-state` lists them but those in a
  buffer that may hold secrets, and none while one is shown.

## Zapping

As Emacs's `zap-to-char` ([ADR 0190](adr/0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)):

- `M-z` reads a character, ending as soon as one is typed, and kills at every cursor up to and
  through the Nth next one (backward with a negative N). `M-x zap-up-to-char` stops before it,
  passing one right at the cursor first.
- A lowercase character matches either case, an uppercase one only itself. A kill ends at a
  display cluster's edge, so a letter goes with its combining marks.
- A cursor that finds none kills nothing, and the echo area says `Search failed: "x"` once the
  others have killed. A zap reads at most 4 MiB across its cursors; past that, "Count too large".
- A zap right after a kill appends to it. A character yanked into the prompt from a secret is
  refused. The agent channel gives the character as text, as a `Change`.

## Registers

As Emacs's text and point registers ([ADR 0288](adr/0288-text-and-point-registers.md)):

- `C-x r s` (or `C-x r x`) reads a register's name, one character, and keeps the region at
  every cursor there; with a prefix argument it deletes it too. `M-x append-to-register` and
  `prepend-to-register` add to a register's text. Nothing goes to the kill ring.
- `C-x r i` (or `C-x r g`) inserts a register's text at every cursor, a piece each if it was
  copied with as many cursors, the mark before it and the cursor after, or the other way round
  with `C-u`. A shown region is replaced.
- `C-x r SPC` (or `C-x r C-SPC`) keeps the primary cursor's place, which follows the buffer's
  edits; `C-x r j` goes back to it, with one cursor, pushing the mark. A killed buffer's place
  says "That register's buffer no longer exists".
- `M-x list-registers` lists them in `*Registers*`, in another window.
- Text is never copied to a register from a buffer that may hold secrets. `C-x r w`, `C-x r f`
  and `C-u C-x r SPC` say that oso keeps no window or frame layout in registers. Registers are
  kept until oso exits, and a restart does not carry them.

## Transposing

As Emacs's transposes ([ADR 0190](adr/0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)):

- `C-t` swaps the characters around the cursor and moves on; at a line's end it swaps the two
  before it. A character is a display cluster, a letter with its combining marks.
- `M-t` swaps the word the cursor is in, or the one before it, with the next, and `C-x C-t`
  the cursor's line with the one above, or on the first line the first two. Point goes after
  both. A last line with no line break gets one.
- With N, they drag the thing before point past N more (back with a negative N); with 0, they
  swap the thing after or around point with the one after or around the mark, and point and
  the mark go with them. `C-M-t` drags sexps the same way.
- At the buffer's edge `C-t` says "Beginning of buffer" or "End of buffer"; with no two things,
  "Don't have two things to transpose". They work at every cursor, and a cursor whose swap
  would take text another's moved swaps nothing.

## Case

As Emacs's case commands ([ADR 0214](adr/0214-case-commands-and-c-i-as-tab.md)):

- `M-u`, `M-l` and `M-c` put the word after point in upper case, in lower case, or capitalize
  it, and point goes past it. With N, N words; with a negative N, the words before point, and
  point stays. Words are `M-f`'s, so `fooBar` is two. `M-c` inside a word titles the character
  at point. In isearch `M-c` toggles case folding, and on a web page it copies.
- `C-x C-u` and `C-x C-l` put the region in upper or lower case, with no question, and
  `M-x capitalize-region` capitalizes each word in it. Point and the mark keep their places;
  with no mark, "No mark set in this buffer".
- Case is Unicode's, with no locale. A character may become several (`ß` to `SS`, `ﬁ` to `FI`),
  title case keeps digraphs and ligatures to one capital (`ǆ` to `ǅ`, `ß` to `Ss`), and a capital
  sigma at a word's end becomes `ς`. Japanese has no case and stays: point moves, and nothing is
  edited. Full-width Latin letters change.
- They work at every cursor as one undo step, and only what changes is replaced, so cursors
  and marks keep their places. Past 16 MiB of text, "Too much text to change case".

## Expressions

As Emacs's motion by balanced expressions
([ADR 0190](adr/0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)):

- `C-M-f` and `C-M-b` (`C-M-<right>`, `C-M-<left>`) move over a sexp: a string, a bracket group
  (`()`, `[]`, `{}`, and a tag in HTML, XML, a Vue template and the HTML around PHP or in a Blade template) with what it holds, or a run of letters, digits and `_`
  (and `$` in JavaScript, Groovy and PHP, `-` in CSS, SCSS, Terraform, HTML, XML and YAML, `-`, `$` and `.` in Bash, Makefiles, Dockerfiles
  and Justfiles, `'` in Haskell and OCaml, and most punctuation in Emacs Lisp, so that
  `use-package` and `string=` are one sexp). `C-M-n` and `C-M-p` move over bracket
  groups only. `C-M-u` (`C-M-<up>`) goes back up out of a group, `M-x up-list` forward out of
  one, and `C-M-d` (`C-M-<down>`) down into the next. Past the last sexp, point goes to the
  buffer's edge.
- In OCaml ([ADR 0378](adr/0378-ocaml.md)) `begin`, `struct`, `sig` and `object` with their `end`, and `do` with its `done`, are bracket groups too, but not in a comment or a string.
- In a Blade template ([ADR 0372](adr/0372-blade.md)) a directive with an end is a group up to that end, as `@if` to its `@endif`, and
  each `{{ }}`, `@php` block and other directive is one sexp. Inside one, a motion stays in its PHP, and `C-M-u` goes out of it.
- `C-M-k` and `C-M-DEL` kill sexps, appending to a kill just before. `C-M-SPC` (or `C-M-@`) sets
  the mark a sexp on and shows the region; again, or while the region shows, it moves the mark
  on. `C-M-t` drags the sexp before point past the next; `C-u 0 C-M-t` swaps the sexps at point
  and the mark.
- Strings and comments are as the highlighting says; with none (Fundamental, a
  buffer that may hold secrets, past 12 MiB (2 MiB in Markdown, 64 MiB in CSV), or before the first report),
  each line is read on its own.
- The echo area says Emacs's words: "Containing expression ends prematurely", "Unbalanced
  parentheses", "Don't have two things to transpose", and "Count too large" for a scan that would
  read more than a key may. Then the cursor stays.
- They work at every cursor, take a count (negative goes the other way), keep a shown region,
  and select with Shift.
- The diagnostics are on `M-g n` and `M-g p` (and `M-g M-n`, `M-g M-p`), as Emacs's `next-error`, but while a failed run
  leads, when the keys go by its errors ([ADR 0361](adr/0361-running-builds-and-tests.md)). A jump that wraps says so at once, before the
  diagnostic's line: `Wrapped · rust-analyzer: unused import`; one that does not leaves the line
  to the wait at point (ADR 0138, as amended).
- macOS may take `C-M-SPC` (Emoji & Symbols) and `C-M-d` (Look Up) before oso sees them.

## Squeezing blanks

As in Emacs ([ADR 0115](adr/0115-indentation.md)), at every cursor:

- `M-SPC` (`cycle-spacing`) makes the spaces and tabs around the cursor one space. Right after itself
  it takes them all away, then puts back the text and the cursors. A count leaves that many, and a negative one
  takes the line breaks too. Any other command, a count, or a changed text or cursor starts the cycle again. Each key
  undoes alone. `M-x just-one-space` is the first step only.
- `M-\` (`delete-horizontal-space`) deletes them, with a prefix argument only those before the cursor.
- `C-x C-o` (`delete-blank-lines`) leaves one of several blank lines, deletes a lone one, and on
  another line deletes the blank lines after it.
- A full-width space is text, and folded text is never touched. In a buffer where only some text
  can be edited, a run that reaches past it changes nothing, and the echo area says "Text is read-only".
- macOS gives `Cmd-Space`, which is `M-SPC`, to Spotlight unless that shortcut is off.

## Indentation in block comments

In a `/* */` comment, a line that starts with `*` lines up under the comment's start. Any other line
moves as far as the line the comment opens on, so that a drawing or a list keeps its shape and the comment
stays by its code. `TAB` on such a line alone leaves it, and `RET` goes where the line before is
([ADR 0115](adr/0115-indentation.md)). In C and C++, stars and new lines go as cc-mode puts them
([ADR 0215](adr/0215-indenting-ruby-c-c-plus-plus-and-bash.md)).

## Indentation in Python

In Python a line's indentation is what it means, so oso offers a place and never moves a line that
starts a statement ([ADR 0347](adr/0347-python.md)):

- `RET` goes one level in after a `:` that ends a statement, back to the block around after
  `return`, `pass`, `break`, `continue` or `raise`, and otherwise where the statement before starts.
  Before a line's text, it moves the line down and keeps its indentation.
- In a bracket that ends its line, what it holds goes one level in and the closer back out. In one
  with more after it, the lines line up with what comes first.
- An `else`, `elif`, `except`, `finally` or `case` that no block at its place can take goes, as
  `RET` leaves it, to the nearest that can.
- `TAB` puts the line at the deepest level it could have, then one level out each time, and from
  column 0 at the deepest again. A line already at a level goes to the next one out.
- `DEL` in a line's indentation goes back to the level before. In the text, in a string, with a
  count or with a region shown, it deletes as everywhere.
- `C-M-\` and `[save] indent` set only the lines that go on with a statement, and empty the blank
  ones.

## Indentation in Haskell

As in Python, a line's indentation is what it means, and often several places are right. oso offers one
and never moves a line that has text ([ADR 0375](adr/0375-haskell.md)):

- `RET` goes one level in after `do`, `of`, `where`, `let`, `\case`, `then`, `else`, `in`, `=`, `->` and
  `<-`, on with the line after an operator, and otherwise to the column of the block's items, as another
  one is the most likely. Text after the cursor goes on with its item, one level in. Before a line's
  text, it moves the line down and keeps its indentation.
- In a bracket, a line goes under the line before, or under what comes first in it; the closer goes
  under the opener, or back to the line of one that ends its line.
- `TAB` goes through the places the line could take, and from the last to the first again. For `where`,
  `then`, `else`, `deriving`, `|` and `=` the likeliest comes first; for others the deepest.
- `DEL` in a line's indentation goes one place outwards. In the text, in a string or a comment, with a
  count or with a region shown, it deletes as everywhere.
- `C-M-\` and `[save] indent` only empty the blank lines.
- In a literate file (`.lhs`) all of this counts from behind a line's `>` and the one blank after it, and
  reads the code alone. `RET` on such a line starts another with the same `>`. In prose a new line keeps
  the indentation of the line before, and `TAB` goes to the tab stops. `[modes.literate-haskell]` has the settings.

## Indentation in dune's files

By oso's own rules, as `dune format` writes ([ADR 0378](adr/0378-ocaml.md)):

- A line in a list goes one column in from the innermost open bracket, whatever an `.editorconfig` says, and with spaces alone. `[modes.dune]` takes no `indent-size`: the configuration's report says so.
- A line that starts with `)` stands under the bracket it closes. The new line of a `RET` goes one column in, also right before a `)`.
- Strings that start with `"\|` or `"\>`, one a line, stand under the first of them, and so does a `)` below them.
- A line inside a string keeps its indentation.

## Indentation in SCSS

By oso's own rules ([ADR 0386](adr/0386-scss.md)):

- A line in brackets, those of a map among them, goes one level, two columns, in from the line that opened the innermost one; a closer goes back to that line.
- A value or an at-rule's head that goes on past its line goes one level in from the line it starts on, and so does the value of a map's key that ends its line.
- The lines of a list of selectors stand together.
- A line inside a string keeps its indentation, and one inside a comment follows the comment's.

## Indentation in GraphQL

By oso's own rules, as Prettier writes ([ADR 0388](adr/0388-graphql.md)):

- A line in brackets goes one level, two columns, in from the line that opened the innermost one; a closer goes back to that line.
- A line that starts with `|`, `&` or `@` goes one level in from what it adds to.
- A description's lines keep their indentation.

## Indentation in LaTeX

By oso's own rules ([ADR 0389](adr/0389-latex.md)):

- What an environment holds goes one level, two columns, in from its `\begin`, and the `\end` back to it. Text outside every environment stays where it is, and `document` counts as none.
- An environment whose first line stands flush with its `\begin` keeps its lines flush. The first line is the first that is neither blank nor a comment.
- A line deeper than the first one stays as much deeper; an `\item` stands with the first one.
- Text as it stands with its `\end`, lines in a formula over several lines, and lines in braces or a `[` that an earlier line left open keep their indentation.
- A save leaves `.sty` and `.cls` files alone; `TAB` and `RET` do not.

## Indentation in Perl

By oso's own rules, four columns a level ([ADR 0391](adr/0391-perl.md)):

- A block's lines go one level in from the statement that opens it, and its `{` and `}` with that statement.
- In a list or a hash whose bracket ends its line, the first element goes one level in from that line, and the others keep their distance from it.
- Any other line that goes on with a statement keeps its distance from the statement's first line; one that stands no deeper goes one level in.
- The lines of heredocs, quoted texts, `format`s, POD and what follows `__END__` keep their indentation, and so do a comment at column 0 and a loop's label.
- A list whose first element stands at column 0, though its bracket's line does not, is a program's table and stays.

## Indentation in Terraform's files

By oso's own rules, as `terraform fmt` writes ([ADR 0387](adr/0387-terraform.md)):

- A line in brackets goes one level, two columns, in from the line that opened the innermost one; a closer goes back to that line. Nothing else moves a line.
- A heredoc's lines, its last word among them, keep their indentation.
- The `=` of arguments below each other are not lined up.

## Indentation in opam's files

By oso's own rules ([ADR 0378](adr/0378-ocaml.md)):

- A line in brackets goes one level, two columns, in from the line that opened the innermost one.
- A line that starts with a closing bracket stands with the line that opened it. `RET` right between a pair opens a line between.
- A value that starts on the line below its field, or goes on after a sign such as `&`, goes one level in from the field.
- A line inside a string or a comment keeps its indentation.

## Indentation in OCaml

By oso's own rules, as `ocamlformat` writes ([ADR 0378](adr/0378-ocaml.md)):

- One level, two columns, in after `=`, `then`, `else`, `struct`, `sig`, `begin`, `do` and an open
  bracket. After `in` a line goes under the `let`, and after `;` under the statement.
- The body of a `match` arm goes two levels in from its `|`, or one where an arm before it in the same
  `match` has it so.
- After `if … then … else` on one line, an early way out, the next line keeps the column.
- In a chain, what follows `>>= fun x ->` stays below the operator. After any other `fun x ->` it goes
  one level in.
- After what may be complete `RET` keeps the column, as nothing in OCaml ends a statement for sure.
- `RET` leaves a line that starts with `|`, `;`, `end`, `done`, `in`, `do`, `then`, `else`, `with` or
  `and` in its place. Typing the word moves nothing; a typed `)`, `]` or `}` does.
- A line in a string or a comment keeps its indentation, and a comment's lines move with the line it
  opens on. So does a generated file's `# 12 "parser.mly"` keep its own.

## Indentation in SQL

By oso's own rules, the same in every dialect ([ADR 0348](adr/0348-sql.md)):

- A query's clauses (`SELECT`, `FROM`, `JOIN`, `WHERE`, `GROUP BY` and the like) go at its
  statement's column, and every other line that goes on with a statement one level in.
- A bracket that ends its line, a `CASE`, and in a routine `BEGIN`, `IF` and the loops take what
  they hold one level in. In a bracket with more after it, the lines line up with that.
- `RET` leaves a line that starts with a clause's or a block's word, such as `FROM` or `END`, in its
  place.
- A line in a string or `COPY`'s data keeps its indentation, and every line of a block comment moves with
  the line it opens on. The code in `$$ … $$`
  is indented as code.

## Indentation in XML

As in HTML, two spaces a level unless EditorConfig or `[modes.xml]` says otherwise, but for this ([ADR 0362](adr/0362-xml.md)):

- An attribute's line lines up with the first attribute if that is on the tag's first line, and goes
  one level past the tag's line otherwise. A `>` or `/>` that starts a line goes back to the tag's.
- A line of text keeps its indentation, and so does every line in an element with
  `xml:space="preserve"`, in a CDATA section, an instruction or a value; a comment's lines move with the line
  it opens on. A new line in a text goes one level in.
- What a property list's `<plist>` holds goes at its own column.

## Indentation in Vue

As in HTML, two spaces a level unless EditorConfig or `[modes.vue]` says otherwise, but for this ([ADR 0367](adr/0367-vue.md)):

- A script's and a style's lines start at their tag's column, and the template's go one level in. A style with `lang="scss"` goes by SCSS's rules ([ADR 0386](adr/0386-scss.md)).
- A directive's value and a `{{ }}` over several lines go one level in from the line they start on, by TypeScript's
  rules. Another attribute's value keeps its lines.
- A part with a name of its own, as `<i18n>`, or in a language oso does not read, as Pug, keeps its lines.

## Indentation in PHP

By PSR-12 and its successor PER, four spaces a level unless EditorConfig or `[modes.php]` says otherwise ([ADR 0366](adr/0366-php.md)):

- Each step is one level: what a bracket holds, a statement's next lines, a chain's calls, a `case` from its `switch` and its lines
  one more, and what an `if (…):` holds. A `&&` or `||` in a condition's parentheses goes where the first condition is.
- The code of a `<?php` starts at the column of the line the tag is on.
- The HTML around it, and the lines of a string or a heredoc, keep their indentation, when a save indents the whole file too.

## Indentation in Blade

As in HTML, four spaces a level unless EditorConfig or `[modes.blade]` says otherwise, but for this ([ADR 0372](adr/0372-blade.md)):

- What a directive holds goes one level in, up to its end. An `@else` and its kin go to the directive's column, and a `@case` one level in from its `@switch`, its lines one more.
- A project's own directive holds lines if its `@end…` is in the text.
- An element that a branch opens or closes alone, as in `@if ($link) <a> @endif`, moves nothing outside the branch.
- PHP over several lines goes by PHP's rules, from the line that its `{{`, `(`, `:name="` or `@php` is on.
- `RET` after an `@endif`, an `@else` or their kin puts that line in its place first.
- The lines of a `{{-- --}}`, a `<pre>`, and an attribute that is not PHP keep their indentation.

## Indentation in Java

As the language server's formatter writes at its default settings, four spaces a level unless
EditorConfig or `[modes.java]` says otherwise ([ADR 0356](adr/0356-java.md)):

- A block's lines go one level in, a `case` one from its `switch` and its lines one more, and a body
  with no braces one from its `if`, `else` or loop.
- What goes on with a statement goes two levels in, once however often it goes on, and so does what
  `(`, `[` or an array's `{` holds. Arguments are not lined up under the first one: `TAB` on a line
  lined up by hand moves it.
- A `case` typed after another's lines stays where it is until `TAB`.
- A line in a text block keeps its indentation; a new one takes the line before's.

## Indentation in C#

As .NET's own formatter writes at its default settings, four spaces a level unless EditorConfig or `[modes.csharp]` says
otherwise ([ADR 0390](adr/0390-csharp.md)):

- A block's lines go one level in from the statement that opens it, and its `{` and `}` with that statement, whether the `{` ends
  a line or has its own. So do the elements of an initializer, an `enum` and a `switch` expression.
- A `case` goes one level in from its `switch`, and its lines one more. A body with no braces goes one level in, and what an
  attribute is on goes with the attribute.
- Any other line that goes on with a statement, or stands in `(` or `[`, keeps its distance from the statement's first line; one
  that stands no deeper goes one level in.
- A `{` typed first on its line goes at once under the statement or the value it belongs to, but not in a string or a comment, nor with
  `electric-indent-mode` off.
- The lines of a string, a directive and a `goto`'s label keep their indentation.

## Indentation in Kotlin

As Kotlin's official conventions say, four spaces a level unless EditorConfig or `[modes.kotlin]` says
otherwise ([ADR 0359](adr/0359-kotlin.md)):

- Everything goes one level in, where Java has two for what goes on with a statement: a block's lines, what a
  bracket holds, a value on the line after its `=`, a chain's `.` and `?.`, and a body with no braces.
  Nothing is lined up.
- A property's `get` and `set` go one level in from it, and what an annotation on its own line is of goes to
  the annotation's column.
- `TAB` on an annotation above a `get` moves it to the property's column, as the `get` is not read yet.
- A line in a raw string keeps its indentation; a new one takes the line before's.

## Indentation in Groovy

As Gradle's own examples, four spaces a level unless EditorConfig or `[modes.groovy]` says otherwise
([ADR 0363](adr/0363-groovy.md)):

- Everything goes one level in, as in Kotlin: a block's or a closure's lines, what a bracket holds, the
  further lines of a statement, and a body with no braces. Nothing is lined up.
- A statement goes on after a `,` or an operator at a line's end, and before a `.`, `?`, `:`, `&&` or `||` at
  the next one's start. A line that starts with `+` or `-` starts a statement of its own.
- A `case` goes one level in from its `switch`, and its lines one more.
- After a label, as a test's `when:`, a statement stays at the label's column or one level in, whichever it is written at; from
  any other column it goes to the first statement's. A new line goes under the statement before it, or under the label.
- A line in a string over lines keeps its indentation; a new one takes the line before's.

## Library classes in Java and Kotlin

`M-.` on a name from a library opens its class in a read-only buffer named for its file and its module or
jar, `ArrayList.java (java.base)` or `ConsoleKt.class (kotlin-stdlib-2.5.0.jar)`, in the colours of the
language it is in ([ADR 0356](adr/0356-java.md), [ADR 0359](adr/0359-kotlin.md)):

- The text is the library's source, or where it has none, what the server makes of the compiled class,
  which its first line says. Control and invisible characters show as in a file. Over 1 MiB it is not shown,
  and the echo area says its size and the bound.
- `M-,` goes back and `C-M-,` forward again. `M-.` and `C-c C-d` work in the class, and `M-.` goes on to
  other classes. Kotlin's server goes on from a Kotlin class alone, not from a Java one.
- **`M-?` in a class lists where the project uses the name at point,** never where libraries do. So does `M-?`
  in a file, and `lsp-find-implementation` lists the project's own. From inside a class, Kotlin's server finds
  the uses of Kotlin's classes, not of functions or of Java's.
- What changes or completes text says that a library's class is only read.
- A description, in a class or a file, names where a class is from by words, with no address.
- The buffer is oso's own, as a review's side is: `C-x b` does not list it, and a restart does not bring it
  back. A class keeps one buffer, and the 64 gone to last stay.
- Once its server ended, the text stays, `M-,` is as in any buffer with no server, and an
  ask says that the server is gone. A new jump from a file makes it work again.
- An agent reads none. Its `M-.` that leads to a class says so and shows nothing.

## Recipes in a Makefile

`make` takes a line after a rule for shell code only if it starts with a TAB, so oso keeps that TAB
whatever `[modes.makefile]` or EditorConfig says
([ADR 0349](adr/0349-makefile-dockerfile-and-justfile.md)):

- `RET` after a rule's line, or a recipe line's, starts one with a TAB. After a `\`, the new line
  copies the indentation of the one before. After `.PHONY:` and its kin, and `target: VAR = x`, it
  starts at column 0.
- `RET` on a line that holds only the TAB takes it away and starts at column 0: the way out of a
  recipe.
- `TAB` on a recipe line that lacks its TAB, or on a blank line in a recipe, puts it there in place
  of the spaces. Everywhere else in the file it changes nothing.
- `M-i` inserts a TAB. `C-x TAB` moves what follows a line's first TAB, and gives a line that has
  none only spaces.
- `C-M-\` and `[save] indent` put a TAB in place of the spaces before a recipe line. A line at
  column 0 stays there, as it may be meant to be outside the recipe. So does a line that `make` reads
  itself with spaces before it: a call such as `$(error …)`, a variable alone, or any line with a
  rule's `:`, as `curl https://…`. `TAB` still puts a TAB before those.
- A `define`'s body, directives, assignments and conditionals stay as they are, and so does every
  line under a `.RECIPEPREFIX` within 64 KiB above it.

## Indentation in Objective-C

As in C++, but for what follows, four spaces a level unless EditorConfig or `[modes.objc]` says otherwise
([ADR 0364](adr/0364-objective-c.md)):

- The parts of a message or of a method's head line up by their colons, and a value that goes on under its start. When the
  first part starts a line of its own, the next ones go to its column. A new line starts under the first part's name.
- A block's lines go one level in from the line it starts on, and so do those in `@{` and `@[` at a line's end.
- A `case` goes one level in from its `switch`, and its lines one more.
- `@interface`, `@property`, a method and `@end` go to column 0, whatever is left open above them, and `@private` to its `{`'s
  column.

## Indentation in a Dockerfile

By rules of oso's own ([ADR 0349](adr/0349-makefile-dockerfile-and-justfile.md)), four spaces a level:

- `RET` after a line that ends in `\`, or in the backtick that `# escape=` names, goes one level in.
  Later lines take the line before's indentation, and the next instruction is at column 0.
- `TAB`, `C-M-\` and `[save] indent` move an instruction to column 0 and a line it goes on over from
  column 0 to one level. A deeper line stays, and so does a comment between them.
- A heredoc's text stays as it is, and `RET` in it copies the line before's indentation.
- Past 64 KiB from the file's start, `TAB` leaves a line as it is and `RET` copies the line before's.

## Indentation in a Justfile

`just` refuses a recipe that mixes spaces and TABs, so oso copies a recipe's own indentation byte for byte
([ADR 0349](adr/0349-makefile-dockerfile-and-justfile.md)):

- `RET` after a recipe's header goes one level in, four spaces. In a recipe, the new line copies the
  indentation of the line it leaves.
- `TAB` takes a recipe's line to the indentation of the recipe's first, and leaves a deeper one. A blank
  line under a recipe goes in too. A line with text at column 0 goes in only directly under the header,
  while the recipe has no body, as it may be the next recipe's header.
- In brackets, a line is one level in from the line that opened them, and the closer is level with it.
  `C-M-\` and `[save] indent` move only these lines.
- A string's or a backtick block's text stays as it is.
- Past 64 KiB from the file's start, `TAB` leaves a line as it is and `RET` copies the line's own.

## Comments

As Emacs's `newcomment.el` ([ADR 0224](adr/0224-comment-commands.md)):

- `M-;` (`comment-dwim`) with the region shown comments its lines, or uncomments them if every
  line with text is commented. With none, on a line with code, it goes to the line's comment, or
  adds one a space after the code; on a blank line it indents as the mode's rules say (Markdown,
  YAML, LaTeX, Makefile, Dockerfile and Just keep the line's blanks) and starts a comment. In a `.cabal` file it comments a line with text whole,
  or uncomments it, as `--` after a value is a part of the value. In a literate Haskell file the comment goes behind the `>`, and prose has none. `C-u M-;`
  kills the line's comment (`comment-kill`), and `M-3 M-;` the comments of three lines.
- `C-x C-;` (`comment-line`) toggles the line, or N lines, and moves to the next; with the region
  shown, its lines, and point stays. `M-x comment-region` and `M-x uncomment-region` always
  comment or uncomment.
- The markers are the mode's: `//` (Rust, Go, JavaScript, TypeScript, TSX, C, C++, Swift,
  Dart, Java, C#, Kotlin, Groovy, Objective-C, PHP, SCSS), `#` (Ruby, Bash, Python, TOML, YAML, Makefile, Dockerfile, Just, opam, Dotenv, Terraform, GraphQL, Perl), `%` (LaTeX), `;;` (Emacs Lisp), `;` (dune), `--` (Lua, SQL, Haskell, Cabal), or around each line `/* */` (CSS), `(* *)` (OCaml, ocamllex, Menhir)
  and `<!-- -->` (HTML, XML, Markdown). In a Vue file each line takes those of its part, a script's, a style's or the template's, and a region its
  first line's ([ADR 0367](adr/0367-vue.md)). The HTML around PHP takes `<!-- -->` too, and there each line of a
  region goes by what is on it: `//` goes after a `<?php` that its line does not end, and a tag alone stays
  ([ADR 0366](adr/0366-php.md)). A Blade template takes `{{-- --}}`, `//` in its PHP and `<!-- -->` in an `@verbatim`, and a region leaves
  the lines alone that a block of PHP starts or ends on, as `@php` ([ADR 0372](adr/0372-blade.md)). They go at the region's least indentation with one space after; uncommenting takes
  the marker and one space. JSON, Fundamental mode and the text buffers have none: "No comment
  syntax is defined in this mode".
- Each cursor changes its own lines, and regions that overlap are decided together; it is all
  one undo step. `M-x comment-or-uncomment-region` toggles a region not shown.

## Pairs

As Emacs's `electric-pair-mode`, on by default
([ADR 0218](adr/0218-brackets-and-quotes-typed-in-pairs.md)):

- `(`, `[` and `{` bring their closer, the cursor between, but not before a letter, digit or
  `_`, nor after `\`. `"` pairs in every mode that pairs but LaTeX; `'` only in TOML, CSS, SCSS,
  HTML, XML, Vue, PHP, Blade, YAML, C, C++, Objective-C, Go, Java, C#, Kotlin, Groovy, JavaScript, TypeScript, Ruby, Bash, Lua, Dart, Python, Makefile, Dockerfile, Just, SQL and Dotenv, never after a
  letter or in a comment; `` ` `` in Markdown, Go, JavaScript, TypeScript, Ruby, Bash, Makefile, Dockerfile, Just and Haskell, in a Vue file's scripts, in PHP, a Blade template's too, but not the HTML around it, and in a commit's,
  a pull request's and a review's message, a session's composer and a brief. No quote pairs
  inside a string, next to the same quote, or before a letter.
- `RET` before the `)` or `]` an opener brought goes where the next argument does, if a `,` or an operator
  asks for one: `f(a,|)`. Else the closer goes under its opener's line, and `RET` in `f(|)` opens a line
  between ([ADR 0115](adr/0115-indentation.md)).
- A closer typed right before the one an opener brought steps over it. `DEL` between an empty
  pair deletes both. An opener typed over the region wraps it.
- In OCaml, `*` typed right between `(` and `)` makes `(* | *)` ([ADR 0378](adr/0378-ocaml.md)), but not in a string.
- In a Blade template, `SPC` right between `{{` and `}}`, or `{!!` and `!!}`, puts a space on both sides; at `{!!|}` it brings the `!!` too.
  `DEL` right after takes them back, and a closer typed over them leaves just what was typed ([ADR 0372](adr/0372-blade.md)).
- Each cursor decides for itself, and one key is one undo step, joined with the typing around it.
- Not in a terminal, a buffer oso writes, a read-only buffer or a prompt, nor with a count or
  an input method's commit of other text. `M-x electric-pair-mode` turns it off and on;
  `[editing] auto-pair = false` starts with it off.

## Multiple cursors

As multiple-cursors.el ([ADR 0091](adr/0091-multiple-cursor-keys-and-m-y.md)):

- `C->` and `C-<` add a cursor at the next or previous occurrence of the region, or of the
  word at point, which the first key selects; a string from a word matches whole words only,
  and case always matters. The new cursor's region covers the match, and it becomes the
  primary. There is no wrap: past the end the echo area says "No more matches".
- `C-M->` and `C-M-<` skip: they move the last (first) cursor on to the next occurrence. `C-u -`
  before `C->` or `C-<` removes the cursor at that end.
- `C-c C-<` puts a cursor on every occurrence in the buffer, and `C-x SPC` one on each line from
  the mark's to the cursor's, at the cursor's column.
- A window has at most 1000 cursors. A key that would pass it adds none, and `C-c C-<` says how
  many occurrences there are.
- A far occurrence is found on a worker thread, and the echo area says `Searching…` meanwhile.
- `C-g` first hides the regions, then leaves the primary cursor alone.

## `M-y`

As consult-yank-pop ([ADR 0091](adr/0091-multiple-cursor-keys-and-m-y.md)):

- `M-y` reads the clipboard as `C-y` does, then lists the kill ring in the centred float,
  the newest first, each text once. A row is the first 1 KiB of a kill, a line break drawn
  as `⤶` in the annotation's face, and says how many lines and pieces it has. The list takes the
  float's width.
- As the selection moves, the window behind the float draws its buffer with the selected kill
  put where `RET` would put it, as consult-yank-pop's preview does
  ([ADR 0233](adr/0233-previews-in-the-window-behind-as-the-authors-consult.md)):
  - at each cursor, a piece each when there are as many, or in place of what a yank just
    inserted, in the region's face, with a hollow cursor after it;
  - the text after it keeps its colours; the gutter numbers the lines drawn, with no
    diagnostics' signs;
  - from the window's own view while the cursor is in it, else with its line halfway down;
  - at most the first 1 MiB of a kill.
  Nothing is edited: the buffer, its undo, the window's cursors and view and all an agent reads
  stay as they are, and `C-g` leaves them so. A read-only buffer draws nothing.
- A kill from a buffer that may hold secrets is listed with only its line count, no text, and
  nothing drawn behind; anything typed hides it. It is never compared with another kill. Nothing
  is drawn behind a buffer that may hold secrets either.
- `RET` yanks the kill picked as `C-y` would, in place of what a yank just inserted, and
  puts it first in the ring.
- In a prompt and in isearch, `M-y` right after a yank puts the next older kill in its place,
  passing secret ones.

## isearch

- `C-s` and `C-r` search for the literal string as it is typed, or migemo's pattern for romaji
  (below), with smart case: case matters once the string has an uppercase letter, and `M-c`
  turns that around for the search ([ADR 0082](adr/0082-isearch.md)).
- All matches in view are highlighted in a muted amber, and the current match in a strong one.
- The search string is shown in the echo area, with the count anzu-style: `I-search: foo [3/17]`,
  `[?/…]` while a worker counts, and `[searching…]` while it looks for a far match.
- `C-s`/`C-r` go on to the next match, and round the end after `Failing I-search`. `DEL` goes back
  a step, `C-w` adds the word after the match, `C-y` the newest kill, `M-p`/`M-n` go through the
  search history, and `RET` ends the search there and pushes where it began onto the mark ring.
- `C-g` first takes away a failing part, then goes back where the search began, and keeps no
  string. Any other key ends the search as `RET` does and runs; so does a prompt that opens over it
  or another buffer in its window, and a click, which then moves point. The wheel scrolls with the
  search on.
- `M-%` ends the search and replaces its string from the match on, reading only the replacement,
  with the search's case; `C-M-%` takes the string as a regexp (query-replace, below).
- `C-M-s` and `C-M-r` search for a regexp in the `regex` crate's syntax, one line at a time, and
  the line says `Regexp I-search:`; in any search they repeat it, as `C-s` and `C-r` do. `M-r`
  turns a search from literal to a regexp or back. A regexp still being typed says
  `[incomplete input]` and a wrong one `[Invalid regexp: …]`, and the cursor stays at the last
  match. Regexps have their own history ([ADR 0116](adr/0116-migemo-and-jumps.md)).
- A string of lowercase letters, `'` and `-` is romaji, and migemo searches for it with its kana
  too: `ka` also finds `か`, `カ`, `ｶ` and `ｋａ`, and an unfinished end every kana it can start,
  so `kan` finds `かな` and `かん`. The line then starts `[migemo]`. Any other character, an
  uppercase letter among them, searches literally, and so does a string with a letter that starts
  no spelling (`struct`). A regexp's search never uses it. `M-m` turns it off or on for the rest
  of a search, and `[search] migemo = false` starts every search with it off
  ([ADR 0116](adr/0116-migemo-and-jumps.md)). With a dictionary the person names in
  `[search] migemo-dictionary` (C/Migemo's `migemo-dict` or an SKK file, in UTF-8), it also
  finds the words whose reading starts with the kana: `kanji` finds `漢字`. oso ships none. The
  file is read at the first search that would use it, and until it is in, searches find kana;
  `*Messages*` then says `Migemo dictionary: 137,025 readings`, or why it was not read.
- Japanese can be typed after `かな`, and the search looks for it on each commit, as a literal string;
  `DEL` takes a commit back ([ADR 0158](adr/0158-japanese-in-prompts-and-review-drafts.md)).
- Only the primary cursor searches; the others stay. `C->` and `C-<` end the search with the
  match as the region and add a cursor at the next or previous match, and `C-c C-<` puts one on
  every match, with the search's string and case
  ([ADR 0091](adr/0091-multiple-cursor-keys-and-m-y.md)).

## Jumps

- `M-j` (`avy-goto-char-timer`) reads a string on the echo row, `Jump: ka`, and highlights its
  matches in view as isearch's other matches. A romaji string matches by migemo, as isearch's
  does, unless `[search] migemo = false`. `DEL` takes a character away. Half a second after
  the last key, or at `RET`, each match shows a label; with no string yet, it waits
  ([ADR 0116](adr/0116-migemo-and-jumps.md)).
- `M-g f` (`avy-goto-line`) labels each line's start in view at once, and a digit that no label
  takes, typed before any of a label, opens `goto-line` with it. `avy-goto-end-of-line` labels each line's end and has no key but `e` in the `jumps` menu. `M-j` in
  isearch (`avy-isearch`) labels the search's matches in the selected window, and ends the search
  at the one chosen, as `RET` does.
- Labels show in every tiled window, nearest the window's cursor first, over the first cells of
  each target in two faces of their own: the key to type next, and the keys after it. A label is
  cut at the row's end and at the next label. Typing a label's keys jumps; its first key keeps the
  labels that start with it. At most 4096 are labelled, and the echo row then says how many
  there were.
- The primary cursor jumps and the others stay. A jump into another window selects it. With a
  region shown, the jump extends it; otherwise the place left is pushed onto the mark ring.
  `C-u` keeps to the selected window.
- At the labels, an action's key acts on the label typed next instead of going there, as avy's
  dispatch keys: `SPC` sets the region from the cursor to it; `W` copies its whole line and `K`
  kills it, and the cursor stays; `Y` copies it and `T` kills it, and each yanks it at every
  cursor as `C-u C-y` does; `w`, `k`, `y` and `t` do the same with the expression there, as
  `forward-sexp` finds it, or say `No expression there` where none starts on that line; `c` adds
  a cursor there, and the primary stays. What is typed of a
  label stays, another action's key takes the place of the first, and the echo row shows the one
  armed: `Jump to a line  [kill line]`. While a string is read, these keys are characters of it.
  An action is one undo step in each buffer it changes; in a read-only buffer it says so and does
  nothing (ADR 0116 step 6).
- `C-g` ends a jump with nothing moved, before anything else it would do. A key that is not a
  label, `DEL` and `RET` among them, says `No such candidate` and does not run; while the string
  is read, a key the jump does not bind ends it silently. A change to the text or a scroll under
  the labels ends the jump, saying which, and the next key types nothing; while the string is
  read, its matches are found again.
- Labels are drawn over everything in their cells, the text of the rows beside them too, and
  under floats. A keyboard macro replays a jump as it was recorded, labels and all.
- `[jump] keys` sets the label keys, `asdfghjl` by default: 2 to 32 distinct printable ASCII
  characters, none of `W K Y T c`. `[jump] timeout` sets the wait in seconds, 0.1 to 5, 0.5 by
  default.

## Defuns

As Emacs's ([ADR 0190](adr/0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md),
step 3):

- `C-M-a` and `C-M-<home>` (`beginning-of-defun`) go back to the start of a defun, at its first
  line's first non-blank character; `C-M-e` and `C-M-<end>` (`end-of-defun`) go past the end of
  the defun point is in, or of the next one, to the start of the line after it. A count repeats,
  and a negative one goes the other way. Past the last defun, the cursor goes to the buffer's
  edge with nothing said, as in Emacs.
- A defun starts on a line that begins one in the buffer's mode, at any indentation, outside
  strings and comments where the highlights say: in Rust an item (`fn`, `struct`, `enum`,
  `union`, `trait`, `impl`, `mod` with a body, `const`, `static`, `type`, `macro_rules!`) after
  `pub`, `async`, `unsafe`, `extern "…"` or `const`; in Go `func`, `type`, `var` and `const` at
  the line's start; in JavaScript and TypeScript `function`, `class`, `interface`, `export` and
  `const f = (…) =>`; in Swift `func`, `class`, `struct`, `enum`, `extension` and `protocol`
  after their modifiers; in Dart `class`, `mixin`, `enum`, `extension` and `typedef` after
  theirs, and a function, method, getter or constructor whose line ends with its body's `{`
  (not one with a `=>` body or over several lines); in Java `class`, `interface`, `enum`,
  `record` and `@interface` after modifiers and annotations, and a method or constructor whose
  line ends with its body's `{`; in C# `class`, `struct`, `interface`, `enum`, `record`, `delegate` and `namespace` after
  their modifiers, and a method or constructor with a modifier ([ADR 0390](adr/0390-csharp.md)); in Kotlin `class`, `interface`, `object`, `typealias` and `fun`
  with a name, after modifiers and annotations, `companion object`, and `constructor` and `init`
  with nothing before them; in Groovy `class`, `interface`, `enum`, `trait`, `record` and `@interface`, a method
  with a type, `def` or a modifier before its name, a constructor, and a block that opens at the line's start, as
  `dependencies {`; in Objective-C `@interface`, `@implementation` and `@protocol`, each to its `@end`, the methods in
  them, and what C has; in C and C++ a line at the line's start
  that begins with a name, not a
  `namespace`, `extern`, `using` or `template` line, a label, or one ending with `,` or `\`; in
  Ruby `def`, `class` and `module`, after `private` and its kin, ending before the next of its
  level or above; in Bash `function NAME` and `NAME()`; in Lua `function`, after `local` or
  `global`, ending as Ruby's; in Python `def`, `async def` and `class`, ending by indentation; in Haskell a declaration at the line's start, a
  function's signature and all its equations as one ([ADR 0375](adr/0375-haskell.md)); in OCaml an item of a structure or a signature, `let`, `and`, `type`, `module`, `val` and their kin, but no `let` of an expression ([ADR 0378](adr/0378-ocaml.md)); in a `.cabal` file a section at the line's start, and in an opam file a field too; in a Makefile a
  rule that may have a recipe and in a Justfile a recipe, both at the line's start and ending as Python's; in a Dockerfile `FROM`, ending before the next; in SQL a statement that starts with `CREATE`, ending at its `;` outside brackets and `$$ … $$` ([ADR 0348](adr/0348-sql.md)); in Emacs Lisp and dune's files `(` at the line's start; a CSS rule's line that ends with `{`; a
  TOML `[table]`; a YAML key at the line's start, and a JSON key at the top level; a Markdown heading; a LaTeX `\section` and
  its kin, and `\begin{…}`; in Fundamental, `(` or `{` at the line's start.
- In the languages of braces a defun ends after the braces from its first `{`, or at a `;`
  before any, or before a blank line or the next defun if there is neither. A section ends
  before the next of its level or above, a Python block after its last line, before the first
  line of code indented no deeper than its head (one in brackets or after a `\` goes on, and a
  comment ends nothing), a Haskell declaration before the next at the line's start that is no equation of its
  function, an OCaml item before the next or after its `;;`, a LaTeX environment at its `\end`, and a JSON key after
  its value. A defun indented under another, such as a method in an `impl`, is held by it:
  between two methods `C-M-e` goes past the next, and after the last past what holds them.
- Every cursor moves, and Shift selects. The mark is set where the cursors were, with "Mark
  set", unless a region shows or the key repeats.
- `C-M-h` (`mark-defun`) leaves one cursor at the start of the defun point is in, or of the one
  after it, with the comment just above it (and in Rust, Swift and C# its attributes, in Dart, Java, Kotlin and Groovy its annotations, in Python its decorators), and the mark past its
  end, and shows the region. A count marks that many; repeated, or while a region shows, the
  mark goes on past the next defun.
- `C-M-l` (`reposition-window`) scrolls so that the defun point is in starts at the window's
  top, its comment with it, unless point would then be below the window: then point's line is
  at the bottom.
- With no highlights (Fundamental, a buffer past 12 MiB, 2 MiB in Markdown, 64 MiB in CSV, or
  before the first report), a head inside a string or a block comment that spans lines is taken
  as one. A defun's head must be among the first 512 bytes of its line. A key reads at most 4 MiB, about
  25 ms; past that it stops at the last defun it found whole and says "Count too large".
- In Rust, Go, JavaScript, TypeScript, TSX, C, C++, Ruby, Bash, Emacs Lisp, Lua, Dart, Swift, Python, Java, C#, Kotlin, Dockerfiles, Makefiles and Justfiles the highlighter's definitions
  query finds the defuns once a buffer is highlighted whole (step 7): a class's methods with no
  keyword, an `impl`'s items, functions held in variables, C's functions and types with a body,
  C++'s namespaces, classes and methods, named in full when defined as `Box::run`, and Ruby's
  `def self.x` (ADR 0192); Emacs Lisp's `defun`, `defmacro`, `defvar`, `defcustom` and their kin
  at the top level, and Lua's functions declared or assigned (ADR 0228); Dart's types,
  extensions, functions and members, with a `=>` body, a body on the same line or none too, each
  from after its annotations (ADR 0343); Python's classes, methods and functions, each from its `def`, `async` or `class`
  (ADR 0347); Java's types, methods, constructors and annotation elements, each from after the
  annotations it starts with (ADR 0356); C#'s namespaces, types, members but its fields, and local functions, each from
  after its attributes (ADR 0390); Kotlin's types, objects, functions and constructors, and the properties
  of a file or a class, each from after its annotations and context parameters (ADR 0359); a Dockerfile's stages, named by their `AS` or their image, and a Makefile's rules, named by their targets, and `define`s, and a Justfile's recipes (ADR 0349); and Swift's types, protocols, extensions, functions,
  initializers, subscripts and computed properties, each from after its attributes (ADR 0346), and its previews, `#Preview`
  by its name and a `PreviewProvider` by its type's (ADR 0360). OCaml's items are found in its tree so too, each `and` as one of its own (ADR 0378). SQL's reader gives
  its tables, views, indexes, functions, procedures, triggers and types, each to its `;`
  ([ADR 0348](adr/0348-sql.md)), and XML's the elements with a `name`, `id` or `key`, whatever its prefix, and
  a property list's own keys, each to its end tag ([ADR 0362](adr/0362-xml.md)), and Groovy's types, methods, a build
  file's blocks and tasks and a Jenkinsfile's stages ([ADR 0363](adr/0363-groovy.md)), and Objective-C's classes, categories and
  protocols, their methods, and C's functions and types ([ADR 0364](adr/0364-objective-c.md)). The keys go by those, and stop where the lines
  would; until the first whole report, and in every other mode, by the lines.
- `M-g i` (`imenu`) lists the buffer's defuns in the centred float, in the buffer's order, with
  the selected one shown in the window behind the float, as `C-.` shows the marks
  ([ADR 0233](adr/0233-previews-in-the-window-behind-as-the-authors-consult.md)). In the languages above a
  row is the line, the kind (`fn`, `method`, `type`, `interface`, `module`, `impl`, `macro`,
  `const`, in Kotlin, Rust and Emacs Lisp `var`, and in SQL `table`, `view`, `index`, `trigger`, in XML `element`, in Groovy, `.cabal`, dune's and opam's files `block`, in opam's also `field`, and in Swift and Kotlin `preview`) and the name; elsewhere it is the line and the text of the line a defun starts on.
  `RET` goes there with one cursor and sets the mark where the cursor was. A buffer that may
  hold secrets is never parsed, so it is listed by its lines, and it is never shown behind:
  the selected row says `may hold secrets`.
  With none it says "No definitions".

## Previews of a Swift or Kotlin file

`M-x preview-open` lists the file's previews in the other window ([ADR 0360](adr/0360-previews-beside-the-code.md),
steps 3 to 7) and draws the chosen one below the list.

- With one window, that is split, to the right if it has 80 columns or more, else below. The selection stays in the code.
- In Swift a preview is a `#Preview`, or a type that is a `PreviewProvider`. In Kotlin it is each `@Preview` of
  a function, by its own name, or by the function's if it has none or one that is computed.
- **Google's annotations that stand for several previews** have a row for each, as `ProfileCard · Light` and
  `ProfileCard · Dark`: `@PreviewLightDark`, `@PreviewDynamicColors`, `@PreviewScreenSizes` and `@PreviewFontScale`. `RET`
  goes to the annotation. If the project's version of one has other names, the row says that there is no picture of its
  name.
- **An annotation of the project's own** that has `@Preview`s or Google's annotations on it has a row for each of those,
  as `ProfileCard · Small`. They join the list once oso has found the annotation's definition in the project's `.kt`
  files; `g` looks again. In a very large project a line below the rows says if not all of it was looked through.
- **An annotation from a library** whose name has `Preview` in it is one row, `ProfileCard · @BrandPreviews`, until the
  function is drawn. Then each of its previews has a row, by the name that its picture has. In a restricted project it
  stays one row.
- A row is a preview's name, or `—` if it has none, and its line at the right. The list follows the code as it is typed.
- The chosen preview has the colour of a list's selected row. It is the one the cursor is in, or in the
  annotations of, else the last one; in a Kotlin function or on an annotation with several, its chosen one stays, else
  its first is chosen.
  With the list selected, it is the row the cursor is on. One that the grammar loses for a moment, as while a bracket is
  open, stays in mind and comes back; if it is gone when the file is saved, the row it was on is chosen.
- In the list, `n` and `p` choose the next and the previous one, `RET` goes to it in the code and `q` closes the window.
- **A Compose preview is drawn** by Google's `android` program, which the person installs, in a trusted project. Before a
  project's first drawing oso asks, once each run of oso, as that builds the project and runs its code.
- **A SwiftUI preview is drawn** on macOS, with the person's Xcode, from a copy of the app that oso builds in a folder of its
  own. It needs a trusted project and an Xcode project in the file's folder or above. A Swift package with none is listed,
  not drawn yet, and the window says so.
- **Before the first SwiftUI drawing** oso asks, once each run of oso for each folder with an Xcode project. With one
  scheme file the question names that scheme. With several, or none, oso asks for the scheme, and picking it is also the
  yes. The one `swift-bind-xcode` was given comes first, and `M-RET` takes a name as typed. If the scheme gives no app with
  the preview, `g` asks for another. If the person typed or moved while oso looked for the schemes, nothing opens, and `g`
  asks.
- It is drawn at `preview-open`, when it is chosen, after each of the person's saves, and at `g`. `C-g` ends a drawing. After
  three failures in a row only `g` draws. Below the list it says what there is: `Not drawn yet · g draws it`, `Drawing…`,
  `old · drawing again…`, or `Not drawn` and why.
- **After a save, a SwiftUI picture can come sooner,** from the saved file built alone. It is marked `being checked` until the
  build of the whole app has drawn it too, and can be wrong until then. If that build fails, the picture gets fainter and
  the reason stands above it. `C-g` leaves it marked `not checked · g draws it`, and `g` waits for the whole build.
- What an agent changes, or what changes on disk, draws nothing: the picture gets fainter, marked `old: the code changed ·
  g draws it`.
- **A small SwiftUI view is shown at its own size.** `z` shows the whole screen it stands on, marked `whole screen · z goes
  back`, and `z` again the view alone. It holds for all previews of the list. A Compose preview has its own size only.
- **`d` shows the SwiftUI previews of the list in dark mode,** marked `dark · d goes back`, and `d` again the light ones.
  Nothing is drawn for it. For Compose it names the annotation to write, `@PreviewLightDark`.
- **`i` shows the SwiftUI previews of the list as on an iPhone,** marked `iPhone · i goes back`, and `i` again as on the Mac.
  Each look has its own pictures. An app that does not build for the Mac is shown so by itself, marked `iPhone`. With `d` or
  `z` too, the mark names each, as `iPhone · dark`.
- **`t` shows the iPhone's previews with the largest text size that iOS has,** marked `iPhone · largest text`, and `t` again
  with the usual one. Each preview is drawn once at each size. With the Mac's look it says to press `i` first, and for
  Compose it names the annotation to write, `@PreviewFontScale`.
- **`m` picks another iPhone or an iPad** from a list, the iPhones first, and shows the previews on it, marked with its name, as `iPhone 17e ·
  i goes back`. Each has a simulator of its own, made after the same question; `made` stands beside those that are there. Only
  one is on at a time.
- **`l` shows an iPad's previews in landscape,** marked `iPad (A16) · landscape`, and `l` again in portrait. A list begins in
  portrait, and `l` holds for every iPad picked in it. Each preview is drawn once each way. An iPhone is shown in portrait alone.
- **An iPhone's are drawn in a simulator of oso's own,** which shows no window. Before oso makes it, it asks once, and says that
  it takes about 2 GB. While the drawing waits for it, the window says `Starting the simulator… C-g ends it`. It is shut down 10
  minutes after the last drawing, once no window shows the list, and at oso's exit.
- **`still changing`** stands last in that row if the view did not come to rest within 2 s, as one with a clock never does. The
  picture is then of one moment.
- `s` saves the picture that is shown as a new PNG file.
- `M-x preview-delete-simulator`, on macOS, deletes every simulator that oso made for previews, after a question. It never
  touches the person's own.
- There is one list. Run in another file, `preview-open` lists that one. A restart does not bring it back.
- Agents do not see it.

## query-replace

- `M-%` reads the string and its replacement in two prompts, which take Japanese as the prompt
  for a file's name does; an empty string takes the last pair, which the first prompt offers
  ([ADR 0113](adr/0113-query-replace-keyboard-macros-and-whitespace-cleanup.md)).
- It runs from the cursor to the end of the buffer, or within the regions shown, with smart
  case, and the replacement takes the match's case while case folds.
- The echo area says `Query replacing foo with bar: [3/17] (? for help)`, and the matches in
  the scope are highlighted as isearch's are. Beside the line are its first keys, in the look of a
  float's: `y replace  n skip  ! all the rest  q stop`. Those that do not fit go from the end.
- At each match: `y`/`SPC` replace, `n`/`DEL` skip, `!` the rest, `.` this one and end, `,` this
  one and stay, `^` back, `u` undo the last replacement, `q`/`RET` end, `?` the keys. `C-g` ends
  it keeping what it replaced, and any other key, or text, ends it and runs.
- The whole session undoes as one step.
- `C-M-%` replaces a regexp's matches, in the `regex` crate's syntax, one line at a time, with
  `$1`, `${name}` and `$0` in the replacement. A regexp that does not compile keeps the prompt
  open, saying why.

## Keyboard macros

- `C-x (` or `<f3>` starts recording, with `Def` on the modeline; `C-x )` ends it; `C-x e` or `<f4>`
  ends a recording and runs the last macro, and `e` right after runs it again. `C-u N` runs it
  N times, and `C-u 0` until something stops it
  ([ADR 0113](adr/0113-query-replace-keyboard-macros-and-whitespace-cleanup.md)).
- A macro holds the keys typed and the text an input method commits. A passphrase prompt
  drops the recording, as does typing in a buffer that may hold secrets, and `C-g` with
  nothing else to do drops it too.
- A replay never answers a question: it does not start while one is asked, and it stops
  before typing into one.
- A replay runs a few milliseconds at each turn, so frames keep coming. A command's error, an
  undefined key, a failing search, a question or a passphrase prompt stops it, and `C-g`
  does. What it changed in a buffer undoes as one step.
- Keys a terminal sends to its program are not recorded ([ADR 0120](adr/0120-the-terminal.md)).

## Terminals

[ADR 0120](adr/0120-the-terminal.md); step 4a so far.

- `M-x terminal` switches to the shell terminal still running that was selected last, or starts
  one; with `C-u`, it always starts one. A session's `*claude: NAME*` buffer is never the one it
  switches to, so from a session it gives a shell
  ([ADR 0156](adr/0156-terminal-switches-only-to-shells.md)). Buffers are `*terminal*`, `*terminal*<2>`
  and on. `char` in char mode, `exited N` once the program ends, and then the program's title
  in quotes follow `Terminal` in the modeline. An ended terminal keeps its last screen.
- It starts `[terminal] shell` (an absolute path), else `$SHELL` if absolute, else the account's
  shell, else `/bin/sh`, in the selected buffer's project root, else the directory it stands in
  (from a terminal, the one that terminal started in), else the home directory. A restricted project opens one too: what runs in it is the person's.
  `*Messages*` says `Started <shell> in <dir>`.
- `[terminal] login = true` (the default) starts it as a login shell (`-l`). With `false`, the
  shell is interactive but not a login shell, and starts with oso's own environment: from the
  Dock that is the GUI's short `PATH` (`/usr/bin:/bin:/usr/sbin:/sbin`) unless its startup files
  set one. bash then reads `~/.bashrc` and not `~/.bash_profile` or `~/.profile`; zsh reads
  `~/.zshenv` and `~/.zshrc` but not `~/.zprofile`; fish reads `config.fish` either way.
- The environment is the process module's allowlist, `SHELL`, `TERM=xterm-256color`,
  `COLORTERM=truecolor`, `TERM_PROGRAM=oso`, `TERM_PROGRAM_VERSION`, `SSH_AUTH_SOCK`, and the
  names `[terminal] env` lists, passed on from oso's own environment. `PATH`, `LD_*`, `DYLD_*`
  and the names a terminal sets itself are refused there, and reported.
- `[terminal] scrollback` keeps 0 to 100,000 lines above the screen, 10,000 by default; the
  library frees them a page at a time, so a few hundred fewer may be kept. The wheel scrolls
  them; the next key sent to the program goes back to the bottom.
- **Semi-char mode**, the default, sends every key to the program but `C-x` and `M-x`, the
  `C-c` prefix, `C-q`, `C-y`, the zoom's `M-=`, `M-+`, `M--` and `M-0` (ADR 0324) and every key
  with Super (ADR 0143), and every key while a prompt, a
  search or a key sequence of oso's is open. `C-c C-c` sends `C-c`; `C-c C-t` is copy mode and
  `C-c M-d` switches to char mode, as ghostel's
  ([ADR 0203](adr/0203-terminal-copy-mode-as-the-authors-ghostel.md)); `C-c a` opens the Agents menu; `C-c` and any other key sends both, the global and the user's `C-c` bindings among them: in a terminal, `C-c` is the
  terminal's. `C-q` sends the next key as it is, oso's own among them. Text the input method
  commits goes as a key does.
- **Char mode** sends every key as it is, `C-c` among them, but `M-RET`, which comes back to
  semi-char mode, and `` C-` ``.
- **Copy mode** (`C-c C-t`, [ADR 0203](adr/0203-terminal-copy-mode-as-the-authors-ghostel.md))
  freezes the screen and scrollback into `NAME (copy)`, read-only, shown in the terminal's
  place, with the modeline's mode `Copy`: soft-wrapped rows joined into their line, trailing
  spaces dropped, at most 64 MiB of the newest rows (the echo area says how many older ones were
  left out). It looks as the terminal does
  ([ADR 0268](adr/0268-terminal-copy-mode-in-the-float-and-with-the-terminals-look.md), step 2):
  each cell's colors, background, dim, inverse, hidden, underline and strike as the grid draws
  them, a line's trailing background out to the window's edge, its rows broken at the
  terminal's column, no gutter and none of the visual aids, and the terminal's modeline with
  `Copy` in place of its mode, its buffer still named `NAME (copy)`. A session's terminal's copy
  takes session mode's keys, which act on its session; one that sends the program something
  leaves copy mode first. The point is at the terminal's cursor if the view showed it, else at the view's
  top. Every text command works there. `q`, `C-g`, `C-c C-t` and `C-c C-j` go back to the live
  terminal at its bottom; `M-w` and `C-w` copy the region and go back; `RET` and a typed
  character go back and are sent. The program keeps running meanwhile. On a full-screen
  program's alternate screen, the copy holds that screen only. Agents read the copy only while
  they may read its terminal and its program reads no password. `C-s` enters it and opens
  `M-s l` there: `RET` stays in the copy at the line picked, `C-g` goes back to the terminal;
  `C-r` stays the program's. `C-SPC` enters it with the mark set at the cursor, `C-c M-p` at the input of the prompt before, and a mouse drag, released,
  with the cells dragged over as the region; a click enters nothing. In the copy, `C-a` goes to a
  prompt's input on its line, else the line's start, and `C-c M-p` and `C-c M-n` between
  prompts, where the shell marks them with OSC 133 (else the echo area says it marks none).
  A program's OSC 8 links are underlined in the terminal and its copy. `C-c RET` in a terminal
  enters the copy on the newest link the view shows; in the copy, point on a link shows its
  target and `C-c RET` opens it, or copies what does not open, saying why. Command and the
  pointer over a link show its target, and a Command-click opens one already shown, before any
  report to the program ([ADR 0120](adr/0120-the-terminal.md), "OSC 52 writes and links, as
  amended"). From the floating terminal, the copy shows in the float, in the terminal's place, at its place and
  size, and the window beneath is not touched; going back shows the terminal there again
  ([ADR 0268](adr/0268-terminal-copy-mode-in-the-float-and-with-the-terminals-look.md)). There
  the float takes a tiled window's keys, with `` C-` `` and `C-M-p` over them; isearch and jumps
  run in it, and a prompt hides it until it closes. `` C-` ``, a press outside it, or a command
  that shows another buffer beneath or selects another window hides it and drops the copy.
- Keys are encoded on the terminal's thread against the program's modes, in xterm's forms, or
  the kitty keyboard protocol's once the program pushes it, so `S-RET` reaches a program that
  reads it. `M-` is sent as Alt, with an `ESC` before the key. `C-i`, `C-m` and `C-[` are sent
  as a tab, a carriage return and an escape, so `C-[` leaves vim's insert mode, and under the
  kitty protocol as keys of their own ([ADR 0214](adr/0214-case-commands-and-c-i-as-tab.md)).
- `C-y` pastes the newest kill, or what another app put on the clipboard; `C-u N C-y` the Nth.
  Control characters but tab and new line are removed first, and line breaks of every kind
  become new lines. With bracketed paste on, the text goes between its brackets. With it off,
  each new line is sent as `RET`, and text of several lines asks `Paste N lines into a program
  that may run them?` first; `keep` drops it.
- The input method composes at the program's cursor, and its candidate window opens at that
  cell even while the program hides the cursor; the committed text goes to the program.
- The PTY takes the size of the window that last selected the terminal; other windows showing
  it clip or pad the same grid.
- `C-x k` on a terminal whose program still runs asks first, as `C-x C-c` does for every such
  terminal. Under `oso dev`, a running terminal holds the restart, until terminals are handed
  over: run long-lived programs in an oso that is not rebuilt.
- The agent channel reads no terminal's text, types nothing into one, and never selects one:
  switching to a terminal, or to a list with keys of its own such as `*Spaces*`, is the
  person's.

## Input method (IME)

- Preedit text is drawn **inline at the cursor, underlined**, and pushes the
  text after it along its row. It is never written to the buffer
  ([ADR 0051](adr/0051-m2-plan-decisions.md)). The segment being converted has a
  thicker underline, as in other macOS apps. With several cursors, the preedit shows at
  the primary one, and the commit goes to every cursor
  ([ADR 0069](adr/0069-macos-input-method.md)).
- The cursor box goes where the input method's caret is: usually just after the
  preedit, on the text it pushed.
- The OS candidate window is placed just below the cursor, as in other macOS apps.
- Each commit undoes as one step. A commit of `（` or `「` is typed as it is: only a key or a
  commit of one ASCII bracket or quote pairs ([ADR 0218](adr/0218-brackets-and-quotes-typed-in-pairs.md)).
- The IME is switched off automatically in a jump, query-replace's answers, a menu,
  the list of emergency copies and a question, since those use single keys, and in the prompts
  that read a number or a passphrase. In isearch and in
  a prompt that reads text or completes one (`C-x C-f`, `M-x`, a session's note, a stash's
  message and the others), the input source switches to ASCII when it opens and back when it
  closes, and choosing a Japanese input mode there, by `かな` or the menu bar, turns the IME on
  for that prompt or search; `英数` turns it off again
  ([ADR 0106](adr/0106-the-input-source-turns-japanese-on-in-a-file-name-prompt.md),
  [ADR 0158](adr/0158-japanese-in-prompts-and-review-drafts.md)). A review comment's draft has
  the IME on as a buffer does, with the input source left as it was. On macOS, `terminal` and
  the floating terminals' keys switch the input source to ASCII when they show a shell, and
  never switch it back; moving onto a terminal that is already open leaves it as it is
  ([ADR 0336](adr/0336-a-terminal-opens-with-ascii.md)). In isearch the preedit and
  the candidates are on the search's line, after the string, in a read-only buffer too, and a
  composition is dropped if the search ends under it. The IME is
  also off while a prefix key (`C-x`) or a prefix argument (`C-u`, `M-5`) waits for the
  next key, in read-only buffers and in buffers that may hold secrets. It goes off only
  once a composition has ended.
- `SPC` types a half-width space with a Japanese input source too. Option-Space
  (`s-SPC`, `insert-full-width-space`) types a full-width one.
- Option keys stay Super with a Japanese input source. Pressed during a composition, an
  Option key ends it and what was being composed is lost.

## Visual aids

On by default, each toggled by an `M-x` command for every buffer, which a prefix argument
turns on (positive) or off (zero or negative) as Emacs's minor modes do, and from the
toggles menu on `C-c t` ([ADR 0097](adr/0097-visual-aids.md), [ADR 0117](adr/0117-menus.md)):

- **Whitespace** (`global-whitespace-mode`, `C-c t W`; `C-c t C` cleans it up):
  - a full-width space shows as `□`, a tab as a dim `»` in its first cell, and the other
    non-ASCII spaces (such as U+00A0) as a dim `·`;
  - trailing spaces and tabs get a fill, except on a line with a cursor, in a diff, whose
    empty context lines each keep a space
    ([ADR 0334](adr/0334-a-diff-mode-for-unified-diff-files.md)), and in a CSV or TSV file, whose blanks are its
    fields' ([ADR 0384](adr/0384-csv-and-tsv-as-a-table.md));
  - half-width spaces are not marked;
  - the marks show in a session's conversation while a call's block is at its end, also with this off
    ([ADR 0182](adr/0182-a-native-sessions-requests-in-its-conversation.md)).
- **Current line** (`global-hl-line-mode`): a band across the text area on the primary
  cursor's row, behind the region and isearch's matches.
- **Cursor flash** (`beacon-mode`): after the cursor moves 5 or more rows, a command
  scrolls the window as far (`C-v`, `M-v`, `C-l`, `M-<`, `M->`), or another buffer or window
  is shown, a band from the cursor to the window's edge holds for 150 ms, then fades out in
  two steps by 0.4 s. The scrolling that follows the cursor and the wheel do not flash. The
  next key ends it.

**Highlighting** (`global-font-lock-mode`, the same argument) is on by default
([ADR 0111](adr/0111-tree-sitter-highlighting.md)). It colours comments, strings, keywords,
types, functions, constants, macros, and Markdown's headings, links and markup, in each
theme's syntax colours, at 7:1 on the background, the current line's band and a float. Under
the region, isearch's matches, trailing whitespace's fill and the cursor flash, text is drawn
in the text's colour. The colours are provisional, until the author's own syntax theme.
Dusk's are pale tints or the text's own, so it looks nearly plain. Off, it drops every buffer's
highlights. A buffer's language is its major mode, from the file's name
on a visit and on `C-x C-w`, and set by hand with `rust-mode`, `markdown-mode`, `toml-mode`,
`go-mode`, `typescript-mode`, `tsx-mode`, `javascript-mode`, `html-mode`, `css-mode`,
`json-mode`, `yaml-mode`, `c-mode`, `cpp-mode`, `ruby-mode`, `bash-mode`, `dart-mode`, `python-mode`, `makefile-mode`,
`dockerfile-mode`, `just-mode`, `java-mode`, `csharp-mode`, `kotlin-mode`, `groovy-mode`, `objc-mode`, `haskell-mode`, `literate-haskell-mode`, `ocaml-mode`, `dune-mode`, `opam-mode`, `dotenv-mode`, `scss-mode`, `terraform-mode`, `graphql-mode`, `perl-mode`, `ocamllex-mode`, `menhir-mode`, `cabal-mode`, `xml-mode`, `vue-mode`, `php-mode`, `blade-mode`, `csv-mode`, `latex-mode`,
`swift-mode` and `fundamental-mode` (`M-x`, no keys),
which refuse an internal buffer. Go, TypeScript, TSX and JavaScript are highlighted too (ADR
0147), and HTML, CSS, JSON and YAML (ADR 0157): an HTML page's `<script>` is JavaScript, or
JSON when its `type` says so, and its `<style>` CSS, up to 16 KiB an element. C (`.c`) and
C++ (`.cpp`, `.cc`, `.h` and the like; a `.h` whose first 16 KiB have a line of Objective-C's, as `#import` or
`@class`, is Objective-C's, [ADR 0364](adr/0364-objective-c.md)) are highlighted too (ADR 0192), and so is their code in
Markdown fences tagged `c` or `h`, and `cpp`, `c++`, `cc`, `cxx` or `hpp`; Ruby (`.rb`,
`Gemfile`, `Rakefile` and the like), a string's `#{…}` drawn as code, in fences tagged `rb` or
`ruby`; and Bash (`.sh`, `.bashrc`, and zsh's files), in fences tagged `sh`, `bash`, `shell`,
`shellscript` or `zsh`: a double-quoted string's text is a string and the code in its `$(…)`
and `${…}` is code, while a heredoc is a string throughout, with its commands and variables
drawn. Emacs Lisp (`.el`; not `.el.gz`) and Lua (`.lua`) are highlighted too, and so is their
code in fences tagged `emacs-lisp` or `elisp`, and `lua` (ADR 0228): in Lisp the special forms,
common macros and definers at a list's head are keywords, `:keywords`, `nil`, `t`, numbers and
characters constants, and a definition's name a function's or a variable's; an unclosed long
string or comment in Lua runs to the end, as Lua reads it. They have no mode command. LaTeX
([ADR 0389](adr/0389-latex.md)) is highlighted, and in fences tagged `latex` or `tex`: `\begin`, `\end` and the sectioning commands as keywords, an environment's name as a type, other commands as functions, math as a constant, `verbatim` and its kin as strings, a title as a heading, and what a command names, as a label or a file, as a link. OCaml (`.ml`, `.mli`, `.ocamlinit`, and a script whose `#!` line runs `ocaml` or `ocamlrun`; [ADR 0378](adr/0378-ocaml.md)) is highlighted, and in fences tagged `ocaml` or `ml`: an `.mli` file by a grammar of its own. There
`C-c C-a` (`ocaml-find-alternate-file`) goes from `tide.ml` to `tide.mli` in the same directory and back, or says that there is none. dune's files (`dune`, `dune-project`, `dune-workspace`, that with an ending as `dune-workspace.dev`, `dune.inc` and `*.dune`) are
highlighted, and in fences tagged `dune`: a stanza's first word is a keyword, that of a list in it a property, a word with `:` before it a constant and `%{…}` a macro. opam's files (`opam`, `*.opam`, and these with `.template` or `.locked` after) are so too, and in fences tagged `opam`: a section's word is a keyword, a field's name a property, `true` and `false` constants and `%{…}%` in a string a macro. Lexers and parsers (`.mll`, `.mly`) are highlighted too: the OCaml in their braces as OCaml, up to 64 KiB a piece, `$1` and `$startpos` as macros, their own words as keywords, and a rule's name as a function's. Haskell (`.hs`, `.hs-boot`, `.hsc`, and a script whose `#!` line runs
`runghc`, `runhaskell`, `stack` or `cabal`; [ADR 0375](adr/0375-haskell.md)) is highlighted, and in fences tagged `haskell` or `hs`; what follows an `#else` or `#elif` up to its `#endif` stays plain. Of a literate file (`.lhs`, `.lhs-boot`) the code is highlighted so, on lines that start with `>` and between `\begin{code}` and `\end{code}`: the `>` is drawn as a comment, the two words as keywords, and the prose is plain. After the first 4,000 pieces of code (a line with a `>` is one), the rest is plain. Cabal's files (`.cabal`, `cabal.project` and `cabal.project.local` and the like) are highlighted, and in fences tagged `cabal`: a section's word is a keyword
and its name a function's, a field's name a property, and a value plain but for what is in quotes. Vue (`.vue`, [ADR 0367](adr/0367-vue.md)) is highlighted by its parts,
each in its language, and in fences tagged `vue`, with the code in each `{{ }}` and directive up to 4 KiB; after the first 1,000 `{{ }}` in a file, they are read as HTML; its keys
follow the part the cursor is in, which starts and ends at a `<script`, `<style` or `<template` tag at a line's start. A Blade template (`.blade.php`; [ADR 0372](adr/0372-blade.md))
is highlighted as HTML and PHP, each in its place: a directive's name is a keyword and a `{{-- --}}` a comment, the PHP of an echo or a directive is coloured up to 4 KiB,
and after the first 1,000 pieces of HTML, or blocks of PHP, those are plain. Its outline has the sections, pushes, fragments and slots. PHP (`.php`, `.phtml`, `.phps`, `.php3` to
`.php8`, and a script whose `#!` line runs `php`; [ADR 0366](adr/0366-php.md)) is highlighted, with the HTML around it, whose first 1,000 pieces are read and whose scripts and styles are plain, and without that HTML in fences tagged `php`, with a `<?php` or without: a heredoc named `SQL`, `HTML`, `JSON`, `CSS`, `JS` or `XML` has that language's colours. Its keys tell PHP from the HTML around it by the nearest `<?` or `?>` before the cursor. Objective-C (`.m`, `.mm`; [ADR 0364](adr/0364-objective-c.md)) is highlighted,
and in fences tagged `objc`, `objective-c` or `objectivec`: what a message says, `[a say: b]`, is a function's name. A `.m` file
whose text says that it is another language's, as MATLAB's, is Fundamental. Groovy (`.gradle`, `.groovy`,
`.gvy`, `.gy`, `.gsh`, `Jenkinsfile`, and a script whose `#!` line runs `groovy`; [ADR 0363](adr/0363-groovy.md)) is highlighted, and in fences tagged `groovy`, `gradle` or `jenkinsfile`:
a call with a closure or a value after it, as `dependencies {` or `id 'java'`, is a function's name, and the code in a string's `${…}` is code. XML
([ADR 0362](adr/0362-xml.md)) is highlighted, and in fences tagged `xml`, `svg`, `plist`, `xsd`, `xsl` or `xslt`: `.xml`, `.plist`, `.storyboard`, `.csproj` and the like have its mode, a file whose name
gives none and that starts with `<?xml`, and an SVG's text once `C-c C-c` shows it. The CSS and JavaScript in it are not. Kotlin (`.kt`, `.kts`) is highlighted too,
and in fences tagged `kotlin`, `kt` or `kts` ([ADR 0359](adr/0359-kotlin.md)): a string's text is a string and the
code after its `$` or in its `${…}` is code, an annotation's name is a macro's, and a word such as `data` or `get`
is a keyword only where Kotlin reads it as one. Java (`.java`) is highlighted too, and in fences
tagged `java` ([ADR 0356](adr/0356-java.md)): a text block is a string throughout, an annotation's name
is a macro's, and a word such as `record` or `when` is a keyword only where Java reads it as one. C# (`.cs`, `.csx`) is
highlighted too, and in fences tagged `csharp`, `cs` or `c#` ([ADR 0390](adr/0390-csharp.md)): the code in a string's `{…}` is
code, an attribute's name is a macro's, a word such as `record` or `from` is a keyword only where C# reads it as one, and
every branch of an `#if` has its colours. Dart (`.dart`, and a script whose `#!` line runs `dart`) is highlighted too, and in
fences tagged `dart` (ADR 0343): a string's text is a string and the code after its `$` or in
its `${…}` is code, an annotation's name is a macro's, and a word such as `type` or `on` is a
keyword only where Dart reads it as one. Swift (`.swift`, `.swiftinterface`) is highlighted too,
and in fences tagged `swift` (ADR 0346): the code in a string's `\(…)` is code, and an attribute's,
a macro's and a directive's name (`@State`, `#Preview`, `#if`) is a macro's. Python (`.py`, `.pyi`,
`.pyw`, and a script whose `#!` line runs `python` or `python3`) is highlighted too, and in fences
tagged `python`, `py` or `python3` (ADR 0347): the code in an f-string's `{…}` is code, a
decorator's name is a macro's, and `match`, `case` and `type` are keywords only where Python reads
them as ones. It has no server yet. Dockerfiles
(`Dockerfile`, `Containerfile`, `Dockerfile.dev` and the like, `.dockerfile`, `.containerfile`) are
highlighted, and in fences tagged `dockerfile`, `docker` or `containerfile`. The commands of `RUN`,
`CMD` and `ENTRYPOINT` are highlighted as Bash, but not in a fence, nor in an instruction over
16 KiB. A heredoc that is a `RUN`'s whole command is a script, in Bash or in the language its `#!`
line names; any other heredoc is a string.
Makefiles (`Makefile`, `GNUmakefile`, `.mk`, `.mak`, and a script whose `#!` line runs `make`) are
highlighted, and in fences tagged `make` or `makefile`. Each recipe line and `$(shell …)` is
highlighted as Bash, but not in a fence, nor in a line over 16 KiB or of more than 1,024 parts;
`$(CC)` in one keeps a Makefile's colours, and `$$x` is the shell's `$x`.
Justfiles (`justfile` in any case, `.just`, and a script whose `#!` line runs `just`) are highlighted,
and in fences tagged `just` or `justfile`. Each recipe line and backtick is highlighted as Bash, and a
recipe that starts with `#!` in its interpreter's language, with the same limits and not in a fence;
`{{name}}` in one keeps a Justfile's colours (ADR 0349).
CSV and TSV (`.csv`, `.tsv`, `.tab`; [ADR 0384](adr/0384-csv-and-tsv-as-a-table.md)) are highlighted, and in fences tagged `csv` or
`tsv`: the first row, which names the columns, is bold, a field that is a number a constant, and separators and the quotes around a field are faint.
What parts the fields is a tab in `.tsv` and `.tab` files, and else the one of comma, semicolon, tab and bar that the first rows agree on; the header says
it where it is no comma, `CSV[semicolon]`, or `CSV[no separator]`, where the text stays plain. `csv-set-separator` and `csv-toggle-header` (`M-x`, no keys) say otherwise for
the buffer. Its columns are lined up by blanks that are in the drawn view alone, with numbers at the right and `│` for what parts the fields, unless its lines wrap or `C-c C-c` shows the text as written. Once a window's view is past the row of names, that row stays over its text and takes its first row. A field wider than 40 cells ends in a faint `…`, in a hit's colour where it hides one; `RET` (`csv-toggle-field`), typing in it, or a search that goes to what it hides opens it until the cursor leaves it: over several lines of its column, in rows that the one window adds under its line, with the line's number once and its band over all of them. After the mode the header says the column at the cursor, as `売上 (5/6)`. `TAB` and `S-TAB` go by fields, `C-c M-w` copies the column, and `C-c '` opens a field's value in a buffer of its own, as a Markdown code block's. `C-c ^` and `C-c /` list the rows by a column, or those with some words, in `*Table: NAME*`, a read-only table whose gutter and header have the file's line numbers, with `↑` or `↓` after the column's name in the drawn view alone and in the header. Only what windows show is coloured, and 64 KiB around it. A save cleans no whitespace there, and `RET` at a field that is not cut keeps the blanks at the cursor and does not indent.
Setting a mode again, the same one too, gives a
buffer whose highlighting stopped another try. A file over 12 MiB, a Markdown file over 2 MiB
(ADR 0111, as amended 2026-12-18), a CSV file over 64 MiB, or a file with a line longer than 16 KiB (minified code),
stays plain (ADR 0147). The modeline names
the mode.

Off by default: **line numbers** (`global-display-line-numbers-mode`). They are absolute, the
current one brighter, in a gutter as wide as the line count's digits plus one, at least
3 digits. Floats keep their place when it appears. Buffers oso writes, such as lists, directories,
conversations and help, have none; a file's lines in git blame or an emergency copy do.

In a buffer a language server follows, the gutter's first cell is a **sign column**, there with
line numbers off too and before the first report, so the text does not move. A line a diagnostic
starts on has a bar a third of a cell wide in the most severe one's colour: red for an error,
amber for a warning, blue for information. Under its range, a wavy line in that colour; code the
server calls unnecessary is faded, keeping its colours, and deprecated code is struck through.
Hints get no line, sign or count. The modeline shows `lsp` and the counts, `E2 W5 I1`, each in
its colour ([ADR 0138](adr/0138-language-servers.md)).

A line with a **breakpoint** has a red dot in the sign column, seven eighths of a cell wide, over the
bar of a diagnostic there, whose left edge stays in view. A fold's line has the dot if a line in the
fold has one. A file with no language server gets the column with its first breakpoint, and loses it
with its last ([ADR 0371](adr/0371-a-debugger.md)). While a program is debugged, a breakpoint that was not placed is a ring as large
as the dot, and why shows in the echo area once the cursor rests on its line. The line where the program stands has an arrow there in
place of the dot, red if it has a breakpoint and else yellow, and a band in the colour of a review's current changed hunk, over the
current line's. A fold that hides the line has both. The line of a caller that the person went up to has a grey band, the one behind the
person's words in a session, and no arrow.

The selected window's header says how a program of its project under the debugger does: `debug 0:42` in the colour of what runs, or
`stopped` as a warning, with where, `stopped: total.rs:31`, in any other buffer than that file's. A stop is said in the
headers of other projects too, and never dropped from a narrow row.

`C-c b` is the debugger's menu; its steps (`n`, `s`, `f`, `c`, `z`) leave it open, as one line at the bottom of its anchor with short
labels and `? all`. `?` makes it whole, and then it stays as `?` left it until it closes. Only this menu does so. `debug` asks in the minibuffer for the program
and then for its build. A stop moves the cursor to its line if the selected window shows a file of the project and no prompt
is open; else the echo area says it, a toast under toasts, and names the menu's key. The program's output is a buffer of its own, `*debug output: NAME*`, which opens by itself
only when the program failed, in the window of the build's output if there is one.

`*debug: NAME*` is the window of the calls and the variables. Its first line says `running`, `stopped` with why and the thread, or how the program ended.
A call of the project has a row each, with `▶` where the program stands and the grey band on the one looked at. Neighbours outside the
project share a row, `12 more, outside the project`. The rows are dim while the program runs for longer than a step takes. It opens
beside the code at the first stop of a start, by the rules of the ADR, and the output takes its place and gives it back with `o`.
The variables of the call looked at are below: a value beside its name, or its type if the debugger gives no value, with `▸` before one
that has parts and `▾` once it is open. A yellow `*` right before the name marks one that changed since the last stop. While others are
asked for, the ones before stay, and get dim after 0.3 s. Lines do not wrap there. `t` lists the threads under the first line.

None of these is remembered across starts. Each starts as `[aids]` in `config.toml` says, and
a switch made with its command stands until that setting changes in the file
([ADR 0108](adr/0108-the-user-configuration-file.md)).

## Bidirectional and invisible characters

- Text stays in logical order, left to right, in every script, so right-to-left text
  can be hard to read, and its order on screen is the file's
  ([ADR 0066](adr/0066-text-stays-in-logical-order.md)).
- Bidirectional control characters and invisible characters are drawn as
  their code point in a colored box (for example `U+202E`). They are never
  rendered invisibly. A 1-pixel gap separates neighboring boxes
  ([ADR 0051](adr/0051-m2-plan-decisions.md)).
- A display cluster holds at most 8 marks and 16 characters. Each character past
  that is drawn the same way, but ASCII, which stays text. A new chunk starts the
  limits over ([ADR 0054](adr/0054-limits-on-a-display-cluster.md)).
- A buffer containing bidirectional control characters (the nine of Trojan Source,
  CVE-2021-42574) shows a warning in its modeline.

## Agent sessions

- `C-c a c` (`claude`) starts a session in a buffer, `*claude: NAME*`, or `*opencode: NAME*` for one on opencode, in the selected
  buffer's project root, else the directory it stands in, as a new terminal does, else
  the directory oso started in. NAME is the directory's
  name, then `-2`, `-3` for more sessions there. `C-u C-c a c` asks for the directory, then the
  name. At a trusted project's root it is a native session (below, "`[sessions]`"; ADR 0165,
  part 4e), else Claude Code's own TUI in a terminal. The agent channel turns on if it was off, and the echo area says so: the session's own
  oso tools connect without asking, and any other agent still asks
  ([ADR 0121](adr/0121-agent-sessions-and-spaces.md)).
- oso remembers its sessions. At the next start, each comes back as a buffer with no process,
  `stopped: session-resume to continue`; nothing runs until the person asks.
- `C-c a r` (`session-resume`), in a stopped session's buffer, continues its conversation in the
  same buffer. If Claude Code runs that conversation elsewhere, it refuses, names the process and
  its directory, and asks whether to fork instead; `y` forks that session, whichever buffer is
  selected by then. `session-fork` copies the conversation into a
  new session and buffer.
- `C-c a t` (`session-switch-mode`, ADR 0165, part 4d) hands an idle, done or stopped native
  session to Claude Code's TUI: its `claude -p` ends, then the TUI resumes the conversation in
  a terminal, `*claude: NAME*`, in the permission mode, with the model and effort it held; the
  transcript is set aside as `*native: NAME*`, read-only, and sends nothing. It is refused during
  a turn, a card, a start, an interrupt or a mode change, and with messages queued. In a TUI
  session's terminal, `C-c C-t` or `C-c a t` takes it back natively (part 4d-2) while its
  screen says it is idle, done or ready for review, or it is stopped, in a trusted project: the TUI is hung up, and once
  its `claude` is gone the session resumes natively in its transcript set aside, which takes
  `*claude: NAME*` back. A TUI the hand-off started that exits of itself comes back so at
  once. Either way, every window that showed the session shows it in its other mode. A
  native session's `C-c C-t` stays its to-do strip.
- `C-x k` on a session's buffer archives the session: it is not brought back at the next start.
- A session's buffer has session mode ([ADR 0132](adr/0132-a-session-mode-for-hosted-sessions.md)):
  its modeline says `Session` in place of `Terminal`, and `C-c C-<letter>` runs the Agents menu's
  head of that letter where the terminal and Emacs leave `C-<letter>` free (ADR 0143): `C-c C-n`,
  `C-c C-d`, `C-c C-b`, `C-c C-l`, `C-c C-r`, `C-c C-a`, `C-c C-w`, `C-c C-e`, `C-c C-f`, `C-c C-z`,
  `C-c C-t` and `C-c C-v`, with `C-c C-p` for the pane (`s`). `C-c a` opens the
  menu, for `c`, `m`, `j`, `O`, `S`, `K`, `P`, `A`, `D` and `V`; `C-c C-v` is `review-layout`
  since ADR 0163, `C-c a D` the session's review. `C-c @` mentions, `C-c +` and `C-c -`
  allow and deny the agent channel's reads, `C-c C-u` is a prefix argument, `C-c C-y` pastes an
  `@` reference to the clipboard's image, kept in a private file
  ([ADR 0142](adr/0142-attaching-the-clipboard-s-image-to-a-session.md)), and `C-c ?` says the
  keys in the echo area. After `C-c`, only the session's and
  the terminal's keys are read, and the user's `[keys.session]` over them, never the global keys
  or `[keys.global]`; any other key, or one `[keys.session]` sets to `false`, says
  `C-c g is undefined (C-c C-c sends C-c)` and sends nothing. `C-z` says
  `C-z would suspend Claude Code, and nothing here resumes it; C-q C-z sends it`. In char mode
  every key but `C-c C-k` goes to Claude Code, as in any terminal. The buffer is in the project
  of its session's directory, whose name its modeline shows.
- `C-c a w` (`session-worktree`), in a trusted project whose main repository is trusted too,
  starts a session in a new git worktree.
  - It reads a branch, completing the project's local branches; a new name is a new branch from
    `HEAD`, or from a base that `C-u C-c a w` reads after it. The echo area says "Listing
    branches…" until they come; another command, or `C-g`, drops the prompt.
  - The brief is written in `*Brief*`: `C-c C-c` sends it, `C-c C-k` drops it.
  - The worktree goes in `.claude/worktrees/<branch's slug>`. The files that `.worktreeinclude`
    names and git ignores, such as `.env`, are copied in.
  - The session gets the brief as its first prompt, after a header that says where it is. From
    a session's buffer, the brief also names that session to report back to, with its
    transcript, plan files, uncommitted changes and the files it touched.
- Starting a session where another one runs asks first: a worktree keeps their changes apart.
- `M-x worktree-list` shows `*Worktrees*`: each linked worktree with its branch, uncommitted
  and untracked files, whether its branch is merged and how that was found, its sessions and
  their states, unsaved buffers, its space, and whether it can be removed. `gh` is asked last, only for a branch that was
  pushed and that its remote's main branches do not hold. `g` lists again, and `D` removes the
  one at point. A worktree whose removal runs says `removing…` instead. A row that is clean and
  merged makes its sessions that were ready for review idle: their work needs no review. An
  agent's `worktree_list` does so only for the sessions of its own space.
- `M-x worktree-remove` removes the worktree of the selected buffer, or of the row at point,
  only when nothing would be lost. Each of these must hold, checked in this order:
  - it is a linked worktree of this repository;
  - it has nothing uncommitted or untracked;
  - no buffer in it is unsaved and no brief for it is unsent;
  - no session in it is busy: one oso hosts is busy unless its state is idle, done or ready for
    review and Claude Code's registry calls it idle, in an entry whose start time matches its
    process; none oso did not start runs in it, the registry was read in full, and each such
    session there has a directory oso can read;
  - a branch is checked out, and its tip can be read.

  It then asks, naming what git ignores there and will delete with it, such as `target/`. When
  the branch has not landed (ADR 0275), in a landing branch or through a merged pull request
  that `gh` knows of, the question begins with what only the branch holds ("Branch "B" has 2 commits
  not merged into "origin/main"", "is merged into "origin/develop" (pull request #12) but not yet in
  "origin/main"", or "has no commits of its own") and the sessions ready for review
  that `y` stops and archives, then "Keep the branch and remove worktree P?" (ADR 0220). `y`
  runs every check again before it removes the worktree, and refuses a branch whose tip moved
  since the question. It never uses `--force`, and the branch
  is kept. git has no time limit there, as a large `target/` takes time to delete. Once git
  removed it, the sessions that were in it are archived, of every space, and the echo area ends
  "; N sessions in it archived": else each would show under the repository's main checkout,
  which holds the gone path. As oso starts, a stopped session whose directory is gone from
  under the main checkout of one of the spaces' repositories is archived too, and `*Messages*`
  says how many.
- `M-x worktree-remove-stop` stops a running removal: the row's at point in `*Worktrees*`,
  else the only one. Before git runs, nothing is removed. Once git may be deleting, it asks
  first, as the worktree is then left half removed for you to remove by hand.
- `C-c a a` (`session-adopt`) brings a session started outside oso into oso. It completes over
  the sessions oso does not host: those Claude Code says run (`runs as process N: stop it there
  first`), then those that stopped in the last 30 days, newest first, each with its age and
  directory. A picked one is resumed in a new buffer, `*claude: NAME*`, in the directory it ran
  in, under the name it had: natively at a trusted project's root, with one `Adopted.` row, as a
  new session starts, else in a terminal. A live one is refused until it is stopped where it runs, and `y`
  forks it instead. If it was working when it stopped, the echo area says to ask it to go on.
- A session started outside oso that calls `move_to_space`
  ([ADR 0151](adr/0151-moving-a-session-into-a-space.md)) asks, as every agent question does:
  `Agent: move session "NAME" ("claude", pid N, in "DIR", outside oso) into space "X", adding
  repository "R" to it? …`, the process named as the system names it, and `adding …` only for
  a repository the space lacks; `?` shows the conversation's id and the whole paths. On `y`
  an internal buffer `*moving: NAME*` says what oso waits for, and the echo area says the
  session stops where it runs once its turn ends, or to type `/exit` there; its bridge stops
  it then. At 120 s the echo area asks for `/exit`; at 5 minutes, or when the space
  closed or lost the repository meanwhile, oso resumes nothing and says to use
  `session-adopt`. Killing `*moving: NAME*` with `C-x k` cancels. Once the outside process has
  ended, `*claude: NAME*` resumes in its directory, in space X, and the echo area says
  `Moved "NAME" into space "X"`. None of these lines is logged.
- `C-c a /` (`session-search`) finds a session by what was said in it
  ([ADR 0145](adr/0145-searching-past-agent-conversations.md)). It opens a centred float,
  `Search conversations (all):`, over every Claude Code conversation on this machine, of every
  project; `C-c C-s` in the float moves to the space in front's (`(space NAME)`), then the
  current project's (`(project NAME)`), then back, and `C-u C-c a /` starts in the next one.
  The input is `project-search`'s: words in any order, `!` to exclude, regular expressions,
  smart case and migemo. A row is one prompt or reply that holds every word:

  ```text
  ● oso-2 · oso-2 · 3m › …can worktree trust survive a rename?…
  ◌ Fix the login redirect · webapp · 12d ‹ …the trust record keys by inode…
  ```

  `●` runs here, `○` is stopped here, `⊘` runs in another program, `◌` is not oso's; then the
  name, the place (`repository/worktree`, `(gone)` once its directory is), the age, and `›` for
  a prompt or `‹` for a reply. Rows come newest conversation first, at most 50 a conversation.
  The preview shows the messages around the row, wrapped. `RET` shows a session oso hosts and
  adopts any other, as `C-c a a` does; one whose directory is gone is not resumed. `C-RET`
  reads the row's conversation whole in `*conversation: NAME*`, read-only and withheld from
  agents, where `n` and `p` go from message to message, `r` goes to the session, `f` forks it,
  `g` reads it again and `q` quits; `M-RET` forks it at once. Only prompts
  and replies are searched, never tool inputs or results, thinking or attachments. What was
  read is held in memory only, for 5 minutes after the last search, and no agent gets it.
- `config.toml`:

  ```toml
  [sessions]
  claude = "/usr/local/bin/claude"   # absolute; else the login shell finds it on PATH
  env = ["HTTPS_PROXY", "NODE_EXTRA_CA_CERTS"]
  steer_worktrees = true             # sessions oso starts are steered to C-c a w
  prompt_history = false             # what native sessions were sent is not kept in a file (kept unless set)
  pane_width = 44                    # *Spaces*' pane, 24 to 80 columns
  text_width = 120                   # the cells a transcript's line takes, 40 to 400, or 0 for the window's (ADR 0327)
  text_align = "centre"              # in the middle of a wider window, or "left" (ADR 0327, as amended)
  mode = "tui"                       # new sessions host the TUI; native in trusted projects unless set (ADR 0165)
  ```

  Unless `mode = "tui"` (ADR 0165, step 1; the default since part 4e), a new session in a
  trusted project runs `claude -p` and shows its conversation in `*claude: NAME*` as oso's own rows instead of a terminal: the
  person's messages beside a bar, drawn in the place of their `〉`, on a neutral band as wide as the text (ADR 0327) with 3 points of room above and below their words (ADR 0354), replies two columns in with their Markdown's marks hidden, in bold, italic and underlines, 4 points of room below a heading and one of level 1 also 1.2 times larger (ADR 0354), the lines of their fenced code on Org's band (ADR 0351), and their tables in boxes for the window's width, thinking as `▸   Thinking  N s` in the tool rows' columns, folded with the first line of its summary after it (`·` with no text to open, ADR 0200, as amended; ADR 0327, as amended), each tool
  call as one line in columns, its name, what came of it and what it works on (`▸ ≡ Read     48 lines   a.rs`, with icons for the tool and for the one file it works on, and a mark that turns with `*Spaces*`' while it runs and no request of the session waits, unless marks are text, [ADR 0355](adr/0355-marks-and-icons.md);
  two cells apart in a window under 60 cells, ADR 0327), the name in pink and what came of it faint, as is
  a finished turn's line ([ADR 0354](adr/0354-strength-weight-and-size-of-osos-own-text.md)), a change as a numbered diff, open, with a blank line between them (ADR 0165, "The rows' look, as built").
  A finished turn is `▸ Worked 42 s · 18:15 · 7 tools (…)`, its day before the time where that changes;
  under its last reply stands only what no other place says, such as `✗ interrupted`, `1 denied`, and,
  from the next message on, `42 s · 18:15` of an answer without tools (ADR 0327). A plan that
  waits for the person says `waiting for you` on its row. A result shows its first 12 lines, a change 40. Its
  long lines wrap, its composer's and its results' too, until `C-x x t` there; a transcript's go
  on under their row's text, and take at most 120 cells unless `[sessions] text_width` says otherwise
  (ADR 0327), in the middle of a wider window unless `text_align = "left"`, with the header and the
  changes' bands over the text alone (ADR 0327, "The text's place, as amended"), and the composer's
  float, with the request's line above it, is no wider and over the text. A
  start with no brief starts at once, with its composer selected, where the person writes the
  first message (step 2); a session stopped or killed before it was given one leaves nothing
  to resume, and goes (one that failed, or holds a draft, stays, saying why). Its state comes from its stream. In its buffer, `TAB` folds or unfolds
  the row at point (a call of an open row of several on its own), `RET` opens the address or
  the file a reply writes at point (ADR 0198, ADR 0207), a path underlined and an address in a link's
  colour, offering in a prompt the files a short path may be when several are, or else shows a call's whole result read-only in
  `*result: NAME*`, withheld from agents, `w` copies a reply as the
  Markdown Claude wrote, `n`/`p` move between the person's
  messages and `]`/`[` between tool rows; session mode's `C-c` keys work there too, but
  `C-c +` and `C-c -`, as it has no screen for an agent to read. Its next messages are
  written in its composer (step 2, ADR 0170), `*compose: NAME*`, withheld from agents, which
  floats over the transcript's last rows in a frame of its own (ADR 0308): its first row's mark
  says what `C-c C-c` would do (`›` sends, `↳` steers, `⏸` queues, `✎` puts back) and the row under its
  text says it in words at the right (ADR 0305), beside the session's footer at the left; its edge
  is blue while the keys go to it. The blank row above the float says what the session does, drawn and
  no text (ADR 0327, ADR 0304): `⠹ 1m 32s · Bash · C-c C-k stops`, its mark in step with `*Spaces*`'
  and drawn as the same two arrows (ADR 0355), `starting…`, `interrupting…` or `⠹ compacting 12s`, and `done 42 s · $0.23` from a turn's end to the
  next message; nothing while a request waits. While the person hid the composer it is on the text's last row, over the footer and left of a draft's pill, and following keeps that row blank for it. Scrolled up, the mark of the rows below says it first,
  `⠹ 1m 32s · ↓ 37 rows · M->`; where the composer does not float, the header says `working 3m`.
  Empty, it says `Write to Claude`, or `Write to opencode` in a session on opencode. `a` or `i` goes there and `C-c C-o` back;
  `M->` in it with point at the draft's end shows the conversation's end, which the window follows again.
  `C-g`, with nothing else to end, goes back and hides it, as `C-u C-c C-o` does, and a draft hidden leaves a pill over the transcript's
  last row, `✎ draft · "its first words" · N chars · a`, that a click brings it back by. A
  window too short for it hides it too. `C-c C-c` sends (at most
  64 KiB), and `M-p`/`M-n` walk the messages
  sent from any native session, kept over restarts, and give the draft back past the newest;
  `C-c C-r` (`Past prompt:`) completes over them, the whole text beside, and puts the one chosen at
  point (ADR 0165, "The composer's history, as amended"). `[sessions] prompt_history = false` keeps
  them in memory only, and `M-x native-prompt-history-clear` takes them all out. While it is empty, a placeholder drawn over
  it names its keys (ADR 0170, as amended). Once a turn ends, the CLI's suggestion of
  the next message shows there instead, with the key that takes it, until a turn starts, the
  person sends or the process ends; `C-c C-s`, in the transcript too, puts it at the composer's
  end, and `M-n` past the newest message into an empty one, escaped as composed text is
  (ADR 0165, part 3f). Coming back to a session whose turn ended out of
  sight, the echo area says `NAME (last reply): …`, the first sentence of its last reply, withheld
  from agents. Sent while a turn runs, a message is written into that turn, where the CLI takes it so
  (ADR 0303): it stands after `↳` at the transcript's end until the CLI says by its id that it was
  read, and the modeline says `steered`; on opencode until it answers that the turn has it, and a line under one
  that a turn left unread says so (ADR 0341, step 8.4). Else, and with `C-u C-u C-c C-c`, it waits in
  oso's queue, at most 20, shown grey at the transcript's end as `Queued (N)` and counted in the
  modeline; the first goes when the turn ends. On a queued row `RET` takes it back into the
  composer, `e` edits it in its place (`C-c C-c` puts it back, `C-c C-k` gives the edit up),
  `d` drops it and `M-<up>`/`M-<down>` move it; `C-c C-q` goes to the queue. The heading names
  the keys that work where point is: `C-c C-q goes there` from elsewhere, the row's keys on a
  queued row, as many as fit in one row. Each message's row is cut to the window. A message sent
  while the session starts waits for its first turn's end. The queue pauses when a message is
  not written (`C-c C-c` with an empty composer then sends the next) and when the process ends
  (its heading says so, and `RET` or `d` deal with what waits). `C-c C-k` without an edit, in
  the composer or the transcript, interrupts the turn under way (step 2c): the `interrupt`
  control request where the CLI answers `initialize` and does not leave out
  `interrupt_receipt_v1`, else, or when the request goes unanswered (2 s) or its turn goes on
  (5 s), `SIGINT` and a resume with `--resume` (Windows, which has no `SIGINT`, says so
  instead); the modeline says `interrupting` meanwhile, and the queue pauses until the next
  send. A steered message not read yet is dropped by that request and goes back into the composer, if
  that is free; else it stands after `✗`, and `M-p` has it; opencode keeps one that its turn has. `/` as an empty composer's first character, or `C-c /`, completes over the session's
  slash commands in the minibuffer (step 2d), each with its argument hint and description, and
  puts the one chosen first; a command sent shows as the person's row at once, and `/clear`
  is refused, as oso would not follow its new conversation. `/model` chosen there goes on to a
  `Model:` completion over the models the session's `claude` lists, each with its name and
  description, and `/effort` to an `Effort:` completion over the levels of the model chosen
  with `/model`, else of the one shown, else the five `--effort` takes (part 3c); `C-c /` on a
  `/model` or `/effort` the composer begins with completes its argument. The one chosen goes
  after the command, in place of its argument (on `C-c /`), unsent; `Model:` takes a full
  model name it does not list. Once `claude` says it set the model or
  the level, the level shows after the model in the modeline, and a resume, an interrupt's
  resume, a mode switch's and a fork start with both; a session resumed after oso restarted
  does not. `C-u C-c C-c` interrupts and sends
  the composer's text first, ahead of the queue,
  which then goes on, but after a steered message not read yet; with no turn under way it is `C-c C-c`. `/btw QUESTION`, in any case
  after leading blanks, is a side question (ADR 0239), taken before the queue and never sent as
  a message: its `side_question` goes on the control layer at once, and `*btw: NAME*` opens in
  the centred buffer float, as `*usage*`'s, each exchange as `/btw QUESTION` and the answer
  drawn as a reply, the one in flight last with `waiting · N s` or `Retrying (2/10)`. `a` asks
  another in the minibuffer, `k` cancels, `w` copies the last answer's Markdown, `x` forgets
  them. An answer while the float is closed says `Side question answered in NAME: C-c a q` and
  shows `btw ✓` before the footer's model until the float shows it; a bare `/btw` or `C-c a q`
  (`side-question`) opens it, or with none asked reads one; from a buffer of no native
  session, `C-c a q` first reads which running one (`Side question in session:`), the one shown
  last first. On tier 1, with no process, or
  while one waits, the echo area says why and the composer keeps its text. Nothing queued goes while a
  restart is under way; while oso only waits to quit or restart when idle, it goes as at any
  time, and its turn holds that wait. A message holding secret text a yank brought is not sent. A restart
  is refused while a composer holds text or a queue holds messages. Otherwise `oso-restart`
  stops each native session that runs, and the new oso resumes it in its buffer, in its
  permission mode, with its model and effort, under a row "Resumed after oso-restart."; the
  rows before are not shown again (ADR 0165, part 4c). If the restart stays, the sessions
  resume where they were. A send, a paste or `session-explain` to
  it from elsewhere says it takes none yet. `session-resume` resumes a stopped native session
  natively, in its own buffer, with a "Resumed" row and the composer selected, at the root of
  a project trusted now, by an open buffer of it or, with none open, by the record of trusted
  projects (part 4a), or in a worktree of a repository it trusts ("Worktrees' resumes"; else it
  says why, and that `session-fork` continues it in a terminal); `session-fork` forks a session
  natively there, and `session-adopt` and `move_to_space` resume a conversation from outside
  oso natively there (part 4e), unless `mode = "tui"`; each runs in a terminal elsewhere. A
  space's orchestrator runs natively in the space's own directory, under the space's gate in
  place of a project's trust, with `--setting-sources=user`, so that none of the directory's
  settings, hooks, MCP servers, commands or `CLAUDE.md` load ([ADR 0176](adr/0176-native-orchestrators.md)):
  `space-orchestrator-start`, `space-new`'s start and a successor's start a new one natively
  unless `mode = "tui"`, a successor's brief going as its first message, and a resume, a fork,
  `oso-restart`'s resume and the switch both ways run there for the space's orchestrator, an
  earlier one or a native session of the person's there. A TUI orchestrator keeps its mode
  until it is switched or replaced; an adoption there, and a session an agent started there,
  keep the terminal. A
  stopped TUI session resumes in its terminal, as it ran, and a TUI session carried over
  `oso-restart` stays one. An agent's start with no brief, and a restricted project, keep the
  terminal; a wrong `mode` is said, and native holds. A call that asks the person's
  permission is asked in the conversation ([ADR 0182](adr/0182-a-native-sessions-requests-in-its-conversation.md)):
  a block at its end, on a pale ground with an amber bar 3 points wide at its left, in the window's padding
  (none without one): oso's title, amber and bold (`⚠ Bash asks to run`, `⚠ Bash asks to run, for a subagent`, and
  at the right `adds 60 lines, removes 40`), over all it asks for, a subagent's task first
  (`for the task: Check the parser's tests`, one row, cut at 200 cells), a change as a diff on its bands, `$ `, `+ ` and `- `
  oso's, white space marked. Its line, `*request: NAME*`, is the row right above the composer's
  float, on the same ground beside the same bar and as wide as the conversation's text, and the composer's own row stays as it is (ADR 0353), or carved from the window's rows where the float has no room: while point is
  elsewhere, `⚠ Bash asks to run   C-c C-j  then  y allow  n deny  N deny, saying why`, the answers
  dim; on it, the key that answers on a chip and the others in the accent, all bold (ADR 0354), or dim and regular while they would be refused; in the composer, whatever
  is written there, its chords, `C-c y  allow  C-c d deny  C-c D deny, saying why`, as dim (ADR 0308,
  "An approval answered from the composer"); and at the right what was
  read, `34 of 202 rows read`, or, until the next key, why the last one did not answer, `Too soon: press it
  again`, which the echo area says where the line has no room for it. While the block's title is in view the
  line leaves out `⚠ Bash asks to run`, but in a narrow window where that has a row of its own. Under 20
  columns, where the line takes no answer, it then says `C-c C-j` alone, or nothing where that has no room
  or point is on a call's or a plan's line. The block has no blank row under
  its last, so the line is right under it: in a conversation shorter than its window blank rows,
  a block's (ADR 0250), stand above the block, as many as the window with the line needs. In a narrow window it takes 2 or 3 rows, with every answer, and says
  `34/202 read`, the tool's name cut if it must be. What is under
  the float or the line does not count as read. Point goes there by `C-c C-j` (in the
  transcript and the composer), a click, or `C-x o` where the session is the only window, never by itself (ADR 0315): what the person
  types meanwhile is theirs, and a letter in the composer is text.
  A block taller than its window shows its head
  first. `y` allows once all of it was read, each view by the frame that shows it; before that it shows what was
  not. `C-u y` asks `Allow Edit in proj unread: 168 of its 202 rows are not read? (y or n)`. `n` and
  `C-c C-k` deny, `N` with a note, `RET` shows the input as JSON in `*result: NAME*`; `SPC`, `DEL`,
  `C-v`, `M-v` and the wheel scroll the transcript, `M-<` and `M->` go to the block's ends, `i` to
  the composer, `C-c C-o` and `C-g` to the transcript. What you went to takes your
  next key; what came there by itself, or changed, waits half a second (ADR 0315).
  An `AskUserQuestion` is asked in the conversation too, in one row (ADR 0182,
  R2b; ADR 0310; ADR 0308, "A request in the row"): `⚠ Claude asks 2 questions`
  (`⚠ Claude asks` for one), amber and bold on the ground, `1 of 2` at the right. The line says
  `⚠ Claude asks 2 questions   C-c C-j  answers them` above the composer, or its keys alone while that title is in view, and on it `y`, `n`, `N` and
  `C-c C-k` answer nothing. `C-c C-j`, from the transcript, the composer or the line, opens the
  questions' float, `*questions: NAME*`, never by itself (ADR 0315): a request float
  (`FloatFamily::Request`) centred on the session's window, at most 80 columns wide and as tall as
  its rows where the window has room, scrolling past that; read-only, withheld from agents. Its look
  is the waiting request's (ADR 0353): an amber bar down its left edge, 3 points wide, and on its first row the block's
  title without its keys, `⚠ Claude asks 2 questions`, amber and bold; its last row says
  `RET take · C-c C-c send · q hide`, `C-c C-c` on a chip once every question was read and has an answer, and with
  two questions or more `1 of 2 answered` at its right, where the keys leave room. Both stay in view while the rows between them scroll. Inside, each question's header, dim, and its whole text,
  `(several may be taken)` at the right where several may; then a row an option, `☑`/`☐` where
  several may be taken and `●`/`○` where one, its number, Claude's label and its whole
  description, dim, beside the question's lined-up labels or under its label; then `✎ Other…`; and
  last `↵ Send 2 answers` (`Send · 1 of 2 answered`, `Send · scroll to read all`), which a call of
  one single-choice question has none of. A blank row parts two questions; point never stays on it. `›`
  in column 0 is on the mark's row, drawn as a solid arrow in the accent, with no text cursor (with `[ui] marks = "text"`
  as itself, with one), and a list's selected colour is behind every row of what the mark is on. Only the wheel and the page keys scroll it,
  and else no more than it takes to show the mark's row. `C-n`, `C-p` and
  the arrows move the mark across every option and `Other` row, `M-n` and `M-p` between
  questions. `RET` or `SPC` takes an option,
  or toggles it where several may be taken; on `Other…` it reads `Your answer to "Platforms": `
  in a prompt, `M-p` walking the answers given before, and the words stand in for a single-choice
  question's pick, or follow a multi one's picks, which stay; on `Send` it sends. A digit 1 to 9
  takes the option it numbers of the question at the
  mark, as `RET` on it would, once the float is drawn. None of the three takes what was scrolled
  out of view: the first press brings it back, and the next takes it. `C-c C-c` sends every
  answer in the call's one reply once each question has one and was read, its rows all in the
  float's view while oso's window was in front, at once after a pick too; otherwise it says why and moves the mark to the question that
  lacks. In a call of one single-choice question a pick sends at once, under the same gate.
  `C-c C-k` declines, `C-v` and `M-v` scroll the float, and `q`, `C-g` and `C-c C-o` hide it, the
  picks kept, until `C-c C-j`.
  A plan is asked in the conversation as a call is (ADR 0353, "A plan"), with the same block and the same line of
  keys above the composer: `⚠ Claude asks to approve a plan`, amber and bold, `48 lines` at its right, over the plan
  drawn as a reply is (ADR 0351): its marks go, but never a word, a link's target, which stands after it in
  parentheses, or a mark that nothing else tells. Every row of it starts after two cells. `RET` shows it as written,
  and drawn again, as it is with `global-font-lock-mode` off. Its request's other fields stand under it, after
  `Its request also gives, beside the plan:`. It is drawn for the narrowest window on the session. Another width
  changes only its tables; what was read stays read, and a window in the middle of it stays at its place, but the
  half second before an answer starts again.
  Its line says `y  approve  Y +edits  A +auto  e edit  n keep planning  N say why  RET as written`, and in the
  composer, whatever is written there, `C-c y  approve  C-c d keep planning  C-c D say why  C-c C-j more`, under the
  same gate as a call's, and a letter there is text (ADR 0308, "A plan answered from the composer"). `y` approves it
  once all of it was read, by a call's rule (ADR 0182, "Reading"), a table once all its rows were, and shows what was
  not before; `C-u y` approves it unread, after a question that says how many of its rows were not read. `Y`, once
  all was read too, approves it and leaves the session in accept
  edits, `A` in auto, after a y-or-n question, as Claude Code's own dialog offers; `a` and `i` go to the
  composer and answer nothing; `e` edits it
  in `*plan: NAME*`, in the session's window in place of the transcript, Markdown, withheld
  from agents, where `C-c C-c` approves the plan as edited, `C-c C-a` with accept edits and
  `C-c C-A` with auto, and `C-c C-k` gives the edit up, back to the plan, which waits. The
  approvals there take a key once the edit is drawn; an edit that differs
  from Claude's plan asks first, `(+2 −1 lines)`, and an unchanged one only for auto, or
  where the plan was not all read.
  While an edit that differs waits, the line's approvals say to use `C-c C-c` there. A plan
  holding secret text a yank brought, over 64 KiB, or empty is not approved, and a restart is
  refused while an edit the person changed waits. The plan's row says `a plan of 48 lines · waiting for you`, then `approved`,
  `approved, edited` or with the mode after it.
  The transcript's modeline says, after the run's state, the session's status (part 3a):
  `Sonnet 5.5 · acceptEdits · ctx 25% · $1.20 · 7d 28% · resets Fri 14:00`, the model that
  answered last (and its effort level once noted), the permission mode, the context used, what
  the session cost, how much of the rate limit's window is used, in `*usage*`'s amber from 70%
  and red from 90%, and when it resets by the local clock, each once known; a resumed session shows
  its cost and window before its first turn, where the CLI answers `get_usage`. A narrow
  window drops them from the right. A window that shows the session's footer leaves the model and the
  mode to it: a row under the composer's text, inside its float, or under the docks while the float is
  hidden (ADR 0165, "The footer, as built"; ADR 0308), `▶▶ accept edits on
  (S-TAB to cycle)` in the mode's colour, faint after it, as a quiet mode is (ADR 0354), and the model. It says
  what the running `claude` said: no mode before, `⚠ mode not shown` of one it cannot show, `(changing…)` from `S-TAB` until it says
  the new one, `set by no key here` of one from elsewhere. It is drawn, no window and no buffer, and
  a short window gives it up first. `S-TAB` in the transcript or the composer switches the
  permission mode to the next (part 3b): `default`, `acceptEdits`, `plan`, `auto`, and round,
  as Claude Code's terminal does, and from any other mode to `default`; the footer and the modeline change
  once the CLI says the mode changed. Where the CLI takes `set_permission_mode`, the process
  stays; else, or when the request goes unanswered (2 s) or is refused, an idle session's
  `claude` ends and resumes its conversation in the new mode, and during a turn the mode can
  change once it is idle. A new session starts in the mode Claude Code's own settings give
  it, and so does one resumed after oso restarted; a resume, an interrupt's resume and a fork
  keep the mode, `acceptEdits` and `auto` only when the person chose them with `S-TAB`. `bypassPermissions` and `dontAsk` are never set, and no agent changes the
  mode.
  While the session's to-do list has an item (part 3e), `*todo: NAME*`, withheld from agents,
  is docked above the request's line and the composer: one line, `▸ Tasks (2/5)  [/] ITEM` and `C-c C-t list`
  at its right edge, Claude's text after oso's mark in its state's face, cut to the width;
  `C-c C-t` in the transcript or the composer opens it to its head, `▾ Tasks (2/5)`, and a row an
  item (`[x]`, `[/]`, `[ ]`), at most 6 rows in all, the head saying `… N more`, and folds it back. It goes at the end of a turn that left every item completed, and
  a resumed session has none until its next to-do call. Claude Code gives a session the to-do
  tools only once its settings turn them on: `"env": {"CLAUDE_CODE_ENABLE_TODO_TOOLS": "1"}`
  in `~/.claude/settings.json`; oso sets no variable for it.

  `claude` is started as the login shell would start it, so its `PATH`, version managers and
  proxies apply; set `claude` when the shell is not `sh`, `bash`, `zsh`, `dash` or `ksh`. `env`
  names at most 64 more variables a session takes from oso's environment; `PATH`, `LD_*` and
  `DYLD_*` are refused. A session starts in the mode Claude Code's own settings give it: oso
  gives a permission option only to a native session's later process, the mode it was in,
  and a model or effort only the one chosen there with `/model` or `/effort`. With `steer_worktrees`, a session oso starts gets a hook that
  denies Claude's own `EnterWorktree` and `git worktree add`, pointing it to `C-c a w`; nothing
  is written into Claude Code's settings files. A native session has Claude Code's Remote
  Control off; in the TUI, the person's own settings decide.
- A session gets oso's `CLAUDE_CONFIG_DIR`. If a login profile sets its own, set the same value
  where oso starts too: oso reads Claude Code's registry there to refuse resuming a session that
  runs elsewhere.
- Which states ask for attention, in `config.toml`:

  ```toml
  [sessions.notify]
  needs_input = true        # the defaults
  done = true
  failed = true
  ready_for_review = false
  words = true              # the line in the echo area
  system = true             # the system's own sign
  sound = "none"            # or "all", a name or a list of names (ADR 0358)
  volume = 0.2              # 0 to 1
  repeat = 30               # seconds, 30 or more, or 0 for one sound only
  most = 0                  # sounds from the newest wait on; 0 is no limit
  ```

  A session that becomes done, failed or ready for review while it is not shown in the selected window of a focused
  oso window, nor a native one's conversation in any window of it (ADR 0121, Q10), and is still so 1 s later, gets an echo-area line naming it (`words`), and on
  Linux and Windows the window's urgency hint (`system`). On macOS nothing outside oso says it: the
  Dock's bounce is gone (ADR 0121, as amended). Several due within 2 s are one line ("3
  sessions failed"). A notification names the session and its state, never screen text.
  What waits for the person, a session that needs input or an agent's question, is told once it was out of their
  sight for 1 s, and again each time they turn from it unanswered, leave oso or come back: `fix-login
  needs input · C-c C-j`, or `3 wait for you · C-c C-j` for all that are out of sight
  (`sessions/unanswered.rs`; ADR 0121, "A wait is told until it is answered, as amended").
  On macOS a sound can say it too, one of the chosen at random, off unless `sound` names any (ADR 0358): 1 s after something begins to wait, but 10 s
  after the last sound at the earliest, and every `repeat` seconds from the last until all is answered, in sight or not (`sessions/ringing.rs`).
  An agent's own questions bring a sound forward once in 30 s at most. It is held back during oso's
  dictation, while the display sleeps, after 30 minutes with no input on the computer, and by `notify-quiet` (`C-c a Q`).
- `*Spaces*` lists every session in a side window at the frame's left, 44 columns wide unless
  `[sessions] pane_width` (24 to 80) says otherwise, and narrower, down to 24, where the frame
  has no room for that beside the tree's narrowest window; below 24 it takes no cells. `<` and
  `>` in it make it 4 columns narrower or wider, times the count, within 24 to 80, for this
  oso: never written to the configuration, and back to `pane_width` after an `oso dev`
  restart; a changed `pane_width` replaces it. It is shown by itself
  while oso has a session that is not archived. It is a tree (ADR 0131, ADR 0136), or, with `s`,
  grouped by state, pinned ones first. How it looks, what opens by itself and what a narrow row
  gives up are in [ADR 0140](adr/0140-a-spaces-pane-with-sections-and-guides.md), "A calm pane, as
  amended":
  - Each space is `▾ name`, with 8 points of room between open ones (ADR 0354), the name of the one
    in front in the accent and bold, no other bold; and under it its orchestrator, its
    worktrees' sessions, the main checkout's first, then the newest made, and those oso cannot
    place; in a space of several repositories, under `▾ name/`. A worktree and the one session of it
    that shows are one row, called by the worktree's name; one of several is a heading. A nested
    session is under the one that started it. Worktrees with no session are in a folded
    `N other worktrees`, but for one with a pull request or that may be another space's.
  - Each session takes one line: its state's mark (⚠ needs input, ✗ failed, ▶ working, ◆ ready for
    review, ● done, ○ idle, ■ stopped), its name, cut in the middle when long so that its end
    shows, what else it says, dim, and at the right edge its age, faint but on the row at point
    (ADR 0354, step 6): the time since it last changed state, `now` under a minute, after a word for a state its mark may not tell. A native session
    at work keeps 10 cells before its age for what it does, `Edit`, `Read ×3` or `thinking`, one of
    oso's own words for a second at least (ADR 0306, "At the right edge, as amended"). One that needs
    input takes a second line, what it waits for and its recap, and a stopped native one whose last
    resume was refused, why.
  - The space in front shows all it holds; another is one row, or, while a
    session in it needs input or failed, shows those sessions alone. A heading says at its right
    each state it hides, its mark and count, the most urgent first, or, with none busy, how many it
    hides, faint as an age is. `TAB`'s folds win until `S-TAB`, and nothing opens or folds by
    itself while the pane has the keys.
  - A mark is amber for needs input, red for failed and green for working, and on a session's
    row purple for to review and blue for done; an idle or stopped mark, and to review and done
    at a heading's right edge, have no colour of their own. A working mark of a session oso hosts
    turns through ten Braille
    frames, 8 a second, while it is in view, unless `[sessions] spinner = false`. The marks the list
    places, at a row's start and at its right edge, draw as images, larger over a plain space after
    them, never a mark's character in a name; the spinner's frames draw as two arrows turned a tenth
    of a turn a frame. The text keeps its characters, and `[ui] marks = "text"` draws them (ADR
    0231). The mark of a session oso hosts that needs input blinks while it is in view, or that of
    the folded heading over it, inverse on every other beat of 625 ms, but for the session in front
    of the person and with `[sessions] blink = false`.
  - The session the tree's window shows has a faint fill and, while the pane is not selected, the
    accent bar at the edge; selected, the row at point has point's fill and the bar.
  - Its header's pill is `Spaces`, with the grouping, and at the right are
    `C-c a o to enter` (the keys of `sessions-select` as bound, the person's own before the
    Agents menu's, ADR 0140) or
    `q back · TAB fold · ? keys`.
  - A worktree git makes outside oso shows within a second or two. Sessions run outside oso are
    listed under their worktree, dim and `outside`; those in no project of the tree go in a folded
    `Other projects`. Sessions in no space (ADR 0194) are above it in `No space`, by their folders:
    folded as a space is, and open while the windows of spaces off are in front. Archived sessions come last, folded. The list is withheld from agents: while
    it is shown, the agent channel's commands answer in the echo area only.
  - `C-c a s` (`sessions`): shows the list, not selected, if hidden, and hides it if shown;
    the selected window keeps the keys, or, if the list had them, the tree's window selected
    last gets them. `C-c a o` (`sessions-select`, also `q` in the list), in every buffer:
    shows and selects the list if hidden, selects it if shown, and goes back to the tree's
    window selected last if it is selected. However the person enters it, the pull requests
    that are due are read (ADR 0243).
    Hidden by the person, by `C-c a s` or `C-x 0`, it stays hidden until asked for
    again. `C-x o` skips it, and so does `C-x 0` in another window; a click or
    `windmove-left` reaches it. While it is selected, `C-x 2`, `C-x 3`, `C-x 1`, `M-,`, `M-/`,
    `*Messages*` and showing a buffer act on the window selected before it, and select it.
  - The commands that show a session or the list, and pinning and archiving, need a person at
    the keyboard: the agent channel cannot run them.
  - In the list: `RET` shows the session, `n`/`p` move between rows, `C-n`/`C-p` between lines,
    past the blank ones, `M-n`/`M-p` between
    spaces, repositories, worktrees and groups (the rows with a fold), `TAB` folds, `S-TAB`
    folds every space, then opens everything in them, then leaves it to the list, `<right>` opens a
    folded row or goes into an open one, `<left>` folds an open row or goes to the row it is
    under, `q` goes back to the tree's window, `g`
    renders again with fresh ages and lists each project's worktrees again, `s` groups by
    state instead, `P` pins, `A` archives or
    brings back (on a space's row it closes the space, asking nothing, and point goes to the `Archived spaces`
    heading, so that a held or second `A` closes no other; on a closed one's it says
    that `RET` opens it again), `r` resumes, `k` hangs up (asking first while it works or needs input), `e`
    explains its state, `?` says what the marks mean, that working marks spin and waiting rows blink, and every key
    of the pane but `?`, `/` is `session-switch`.
  - On a row a worktree shares with its session, the keys act on the session, and `M`, `o`, `y` and
    `c` on the worktree; `k` and `A` say that the worktree is kept. `M` on a session's own row moves
    that session into a space, or out to `no space` (ADR 0275).
  - On a worktree's row, `RET` enters its space, or opens `C-x C-f`'s prompt in it when no
    space is there; on a project's or a group's row it folds; `k` says that `worktree-remove`
    removes worktrees.
  - `c` (`claude`) and `w` (`session-worktree`) take the row at point for where they are, as
    do `C-c a c` and `C-c a w` while the list is selected: a project's row is its main
    checkout and `HEAD`; a worktree's row is that worktree and its branch, or `HEAD` and a note
    when it is on none; a session's row is its worktree, and `w` makes it the new session's
    parent. `w` reads the branch of the row's repository, under the trust of a buffer in it.
  - A left click on the list's text moves point to the row under it; on the selected list it
    then does what `RET` does, and on a list not selected it selects it and nothing more; on a
    fold's mark it folds. Presses wait while a prompt or a key sequence holds input, as
    everywhere.
- `C-c a b` (`session-switch`) completes over sessions as `*Spaces*`' tree calls them, each after
  its state's mark in its face, drawn as the image `*Spaces*` draws, with two blanks after it (ADR 0231, ADR 0355); their state, space, name and recap are searched too, so `&needs`
  finds those that need input (ADR 0136, "Session switches, as amended"). `C-c a l`
  (`space-session-switch`) completes over the space in front's alone. Where a space has two or
  more repositories, `C-c a l` names each session's in a dim column after its name, which typing
  matches as it matches the name (`site`, `!site`), and `C-c a b` names it after the space's name,
  `Fix the forecast · weather-site` (ADR 0332). Both keep the host's order
  (ADR 0136, "Session switches, as amended"): the space in front's first, each group by the
  buffers' order, the one shown last first and the one the tree's selected window shows last. `C-c a n` shows the next session
  that needs input, `C-c C-j` that or an agent's question, in the order of ADR 0315's "One key for all
  that waits, as amended"; `C-c a d` the session done longest, `C-c a e` explains the shown
  session's state in `*Session explain*`.
- With `[sessions] agents_start_without_asking`, a session the person started starts sessions with
  no question in a trusted project, up to `agents_start_limit` each, or with no limit but the
  session tools' 30 calls a minute for `"none"` ([ADR 0135](adr/0135-agents-start-sessions-without-asking.md),
  [ADR 0144](adr/0144-agent-starts-with-no-limit-and-in-the-background.md),
  [ADR 0177](adr/0177-no-loop-guard-on-the-session-tools.md),
  [ADR 0178](adr/0178-a-rate-limit-on-the-session-tools.md)), and a space's
  orchestrator adds a trusted repository oso already knew to its space with no question and no
  limit but the rate and 16 members ([ADR 0161](adr/0161-an-orchestrator-adds-a-repository-to-its-space.md)). A session an agent's
  tool starts, asked or not, starts in the background: the selected window keeps its buffer. Once its start is under way, the
  echo area says `Agent: session "repo" is starting a session in a new worktree … without asking
  (brief: 1 line; C-c a e explains)`, and
  `*Session explain*` starts with who started it and ends with its brief, or says that the brief
  is not kept across a restart. The same setting lets `session_archive` stop an idle session of
  the caller's reach with no question, unless the session shows in the selected window; the echo
  area says `Agent: session "lead" archived session "w", stopping it first without asking; A
  under Archived in *Spaces* brings it back` ([ADR 0179](adr/0179-agents-archive-sessions.md)).
  `agent-starts-ask` and `agent-starts-allow` turn the question back on and off, for starts and
  these stops alike, until oso restarts.
- A hosted session's `restart` asks `Agent: let session "lead" restart oso into the build
  installed in its place?`, naming the work it would end and the launch-only settings it would
  apply; with `[sessions] agents_restart_without_asking`, one the person started goes without
  asking once a new build is in place and no such setting changed. The echo area says
  `Agent: session "lead" restarts oso once nothing holds it[, without asking (agent-restarts-ask
  stops that)]; C-g cancels`, and the new oso `Agent: restarted at session "lead"'s request`.
  `agent-restarts-ask` and `agent-restarts-allow` hold across restarts
  ([ADR 0230](adr/0230-agents-restart-oso-after-an-install.md)).
- A space is a project with its sessions, and keeps its own windows. `C-c a j` (`space-switch`)
  switches to another and shows its orchestrator, else the first session its rows in `*Spaces*`
  list, the space in front's too; `RET` on a space's row does the same
  ([ADR 0254](adr/0254-a-space-switch-shows-its-orchestrator-and-the-open-sessions-mark.md)).
  Showing a session of another space switches to it first. A space
  entered for the first time shows its last file and its last session side by side; one
  `space-new` just made shows `*scratch*` alone until its orchestrator starts there
  ([ADR 0159](adr/0159-space-new-starts-the-orchestrator-and-display-names.md)).
  `space-close` (`C-c a S` `c`) reads the open space to close, the one in front first, so that
  `RET` alone closes it; closing another leaves the front, its windows and the selected window
  as they are, and a refusal names the session at work and the space
  ([ADR 0136](adr/0136-issue-spaces.md)). An agent's `space_close` closes one the same way, but
  also refuses while a session still runs a shell in the background or holds text in its input
  box, and waits while the person types; and the echo area says `Agent: session "X" closed space
  "Y"; space-reopen opens it again`; for the agent's own space, first that it `closes space
  "Y" once its turn ends`, then that it closed it `after its turn`, or why that close was
  dropped ([ADR 0219](adr/0219-agents-close-spaces.md)). An agent's `space_new` makes one behind
  the person, the space in front unchanged: the echo area says `Agent: session "X" made space
  "Y" over repository "/path"; its orchestrator starts`, and its row in `*Spaces*` reads
  `Y (made by X)` ([ADR 0265](adr/0265-agents-make-spaces.md)).
  `C-c a z` (`space-zoom`) shows the selected window alone, and back. Under `oso dev`, a
  restart keeps only the windows in front: the other spaces' windows go, and a zoomed
  window stays alone.
- `C-c t s` (`spaces-mode`) turns spaces off and on at once
  ([ADR 0194](adr/0194-spaces-on-and-off.md)); `[spaces] enabled = false` starts oso with them
  off, and a change of it applies at the next start. Off, `*Spaces*` is hidden and the frame
  shows the plain side's windows, `*scratch*` alone the first time: oso is plain Emacs, with no
  space in front. On again, the spaces' windows come back exactly as left, and `*Spaces*` with
  them unless it was hidden; off again, the plain side's do. Each side keeps its own zoom and
  review layout; buffers are both sides'. While off, sessions run on, a
  session shown or started comes up in the frame's windows, a page a session shows, a file it
  opens and what it runs go to its space's windows (ADR 0253, ADR 0292), and `C-c a s`,
  `space-switch`,
  `space-new` and the space menu's commands say "Spaces are off; C-c t s turns them on". A
  restart keeps whether spaces are off and the side in front; a quit forgets it. A session the
  person starts while off is in no space; shown while spaces are on, it brings the plain side's
  windows into the frame with no space in front (`sessions/spaces/none.rs`).
- The selected window's header has a chip of what waits for the person, `⚠ fix-login approval · +2  C-c C-j`, and `● N` for
  the sessions done or ready for review, their marks drawn as `*Spaces*`' images (ADR 0231; ADR 0315, "A chip says what
  waits, as amended"). A session's own modeline says its state and age, `needs input
  (permission) 3m`, before its title. A session counts as seen after 2 s in the selected window
  of a focused oso window: done becomes idle.
- Sessions of Claude Code run outside oso, from its registry, are listed too, as working or
  idle, their whole row grey and their marks still, aged from when the registry says their
  status last changed; they are never shown.
- `C-c a m` (`session-send`) pastes the region into a session read with completion, the
  session of this space shown last first. Each region goes as its path relative to the
  session's directory, its lines and its text in a fence. With no region it reads a one-line
  note and sends that. `C-u C-c a m` sends the place only, `path:10-20`, which the agent reads
  itself; with no region, each cursor's line, then the note if one is typed. A buffer that may
  hold secrets sends its place only. A region over 256 KiB is refused, and the echo area
  suggests `C-u`.
  - The paste is a bracketed paste and is not submitted: the session is shown and selected in
    its space, and the person reads the text in its input box and presses Enter.
  - A session that needs input (a permission dialog, a question, a plan) is refused until the
    person answers it, as a paste could choose an option. So are a session that has not
    started yet, one showing a full-screen view such as a picker or the settings, and one at
    a password prompt.
- `C-c a @` (`session-mention`) reads a live session's name, hosted or external, and gives it as
  `@NAME`: inserted at each cursor in an oso buffer such as `*Brief*`, or pasted into the session
  whose terminal is selected. An agent addresses that session by the name with Claude Code's
  own `SendMessage`.
- When a session receives a message from another, its `*Spaces*` row says "message from NAME"
  until the session is seen. `C-c a f` (`session-follow-message`), in that session's terminal,
  shows the sender. The sender is read from the screen, so it points to a session but does not
  prove who wrote.
