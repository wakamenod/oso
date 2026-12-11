# 0269. A float keeps the mouse inside it

- Status: Accepted (the author, 2026-12-11, through the orchestrator)
- Date: 2026-12-11

## Context

The author, 2026-12-11: a float disappears when they touch it with the mouse, and they want that to
stop; they want to select text with the mouse inside a float too.

What closes a float on the mouse today:

- **A buffer float** ([ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)): any
  press, inside it or not, closes it, and the press then acts beneath
  (`app/terminals/mouse.rs`, `mouse_pressed`). That is every owner's: the browser's page list and
  bookmarks, the side questions ([ADR 0239](0239-side-questions-in-native-sessions.md)), the usage
  view ([ADR 0208](0208-a-usage-view.md)), `*jejeje*`, the agent's picture and the dev tools.
- **The calendar** ([ADR 0253](0253-a-browser-area-for-each-space.md)), a page in the buffer
  float: a click on the page reaches the page, and is reported to oso as well, which closes the
  float under it (`oso-platform`'s `appkit/embed.rs`, `note_child_button`).
- **The floating terminal** ([ADR 0202](0202-the-floating-terminal-as-the-authors-popterm.md)): a
  press over it is swallowed, "it takes no click or drag yet"; a press elsewhere hides it.
- **The completion popup** ([ADR 0138](0138-language-servers.md), step 9a;
  [ADR 0238](0238-corfu-s-order-preview-and-completion-at-point.md)): a press or a release
  anywhere, and a wheel turn anywhere, over it too, close it (`app/events.rs`,
  `app/terminals/mouse.rs`, `handle_mouse`). They close it without inserting the previewed row,
  though ADR 0238 says a press or turn of the mouse inserts it first: the mouse does not go
  through `dispatch/transient.rs`'s `close_all`.
- **The description at point (hover)** (ADR 0138, step 10): any press closes it; the wheel over it
  scrolls it, and elsewhere closes it.
- **A prompt** (`M-x`, `C-x b`, a question, [ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md))
  and **a menu** ([ADR 0117](0117-menus.md)) take no press and stay; the wheel scrolls the window
  beneath.

Moving the pointer closes nothing. A drag closes a float only through its press.

Text in a tiled text window cannot be selected with the mouse either: ADR 0183 moved point on a
click and left out the drag. Only a terminal's cells can be ([ADR 0120](0120-the-terminal.md), Q6;
[ADR 0203](0203-terminal-copy-mode-as-the-authors-ghostel.md)).

## Decision

The author chose, through the space's orchestrator, the rule Emacs and Corfu follow: **the mouse
acts in a float it is over, and only a press outside it closes it.** Prompts and menus stay as
they are. On accepting it, the author chose the drag in tiled windows as well (one mechanism), and
the previewed row inserted on a press outside the popup, as ADR 0238 says, with the code fixed to
match.

- **Floats to come follow the same rules.** A float kind added later, such as the floating
  terminal's copy shown in the same float, takes a press, a drag and the wheel inside it as its
  window's buffer does in a tiled window, unless its ADR says otherwise.

### For every float

- **Moving the pointer never closes a float,** with a button held or not.
- **A wheel turn over a float scrolls it and never closes it.**
- **A press over a float acts in it and keeps it open.** A drag that begins in it stays its own,
  wherever the pointer goes, until the release.
- **A press outside a float closes it, and then acts beneath,** as it does today.
- **A release never closes a float.**
- **A float a prompt or a menu hides** is not under the pointer: a press and the wheel go beneath,
  and it stays, as ADR 0193 says.

### Step 1: buffer floats, and selecting text with the mouse

- **A left press without Shift on a buffer float's text** moves point there, by ADR 0183's rules
  (where a click lands, a plain motion, no mark pushed, no `RET` run). Its window is selected
  already. The padding takes the press and does nothing. Another button does nothing in it.
- **A left drag on a text buffer's text selects a region,** in a buffer float and in a tiled
  window alike, as Emacs's `mouse-drag-region` does:
  - the press moves point, as a click does;
  - once the pointer leaves the press's cell with the button held, the mark is set where the press
    put point, as `C-SPC` there would set it, and the region is active;
  - point follows the pointer's cell, by the same rules as a click; past the text's top or bottom
    it stops at the first or last row shown, and the view does not scroll;
  - the release ends it, the region stays, and nothing is copied: `M-w` and `C-w` act on it, as on
    any region, through the kill ring and the clipboard
    ([ADR 0074](0074-the-kill-ring-and-the-clipboard.md));
  - a drag ends, the region staying, if a key selects another window or opens a prompt, as a
    terminal's drag does.
- **The floating terminal** takes the press as a tiled terminal does (ADR 0120, Q6): to its
  program, while the program asks for mouse reports and reads no password; otherwise a drag
  selects cells, and its release enters copy mode with them as the region (ADR 0203). Its window
  is selected, so no first click only selects it.
- **A page in the buffer float** (the calendar) takes a press over it alone. The report oso gets
  of it does not close the float.
- **The wheel** over a buffer float scrolls it, its terminal or its page, as today.

### Step 2: the completion popup and the description at point

- **The completion popup:**
  - a left press on a row inserts that row, as Corfu's click does: it is selected, and
    `completion-popup-insert` runs; the popup closes;
  - a press on its padding, or of another button over it, does nothing, and it stays;
  - the wheel over it scrolls its rows, and the selection stays among the rows shown, as point
    stays in a window's view; the preview follows the selection;
  - a press outside it, or the wheel elsewhere, inserts the previewed row first, as ADR 0238 says,
    then closes it; the press then acts beneath.
- **The description at point:**
  - a press over it does nothing, and it stays;
  - the wheel over it scrolls it, as today;
  - a press outside it, or the wheel elsewhere, closes it, as today: what it describes moved.

### Public items

- `oso-core`'s `Editor::click_point` takes the buffer float's window as well as a tiled one, with
  the same signature.
- `Editor::drag_point(&mut self, id: WindowId, y: u32, x: u32) -> bool`, in `editor/click.rs`:
  point of window `id` to the cell a click there would reach, the mark set where point was and the
  region made active, unless it is active already. False if `id` is neither a tiled window nor
  the buffer float's.
- Step 2: `Editor::completion_popup_click(&mut self, row: usize) -> Result<(), Option<EditError>>`,
  which inserts the `row`th row shown, and `Editor::scroll_completion_popup(&mut self, rows: isize)
  -> bool`.

Nothing changes for agents. The mouse is the person's: presses come from the platform, or from the
dev control socket's `mouse` call, which only dev builds have. A buffer float's buffer stays
withheld, and a drag in it reads nothing an agent can see. A keyboard macro does not record a click
or a drag (ADR 0183).

## Changes to accepted ADRs

- [ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md), "a press of the mouse while it
  shows closes it": a press outside it closes it. A press over it acts in it, as step 1 says.
- [ADR 0202](0202-the-floating-terminal-as-the-authors-popterm.md), "A press over it is its own and
  acts on nothing beneath; it takes no click or drag yet": it still acts on nothing beneath, and
  it now takes clicks and drags as a tiled terminal does.
- [ADR 0183](0183-a-click-moves-point.md), "no drag": a left drag selects a region, as step 1 says.
  "Which presses": a buffer float's text takes them as a tiled window's does.
- [ADR 0138](0138-language-servers.md):
  - step 9a, "a press, a wheel turn … close the popup": a press outside it, or a wheel turn not
    over it;
  - step 10, Q3, "a click closes it": a click outside it;
  - step 10, "A press of a mouse button closes it": a press outside it.
- [ADR 0238](0238-corfu-s-order-preview-and-completion-at-point.md), "So do … a press or turn of
  the mouse" and `close_all`'s "for … the mouse": a press outside the popup, or a turn not over it.
  A press on a row inserts that row instead.

## Consequences

- No buffer float, the calendar included, vanishes under the person's hand. A list in a float,
  such as the page list or the bookmarks, moves point on a click; `RET` still acts on the row.
- Selecting text with the mouse comes to every text window, tiled or floating, with one mechanism.
- A press outside the completion popup now inserts the previewed row, as ADR 0238 has said since it
  was accepted; until now it was dropped.
- The input path changes: the e2e flows for the mouse, the buffer float, the floating terminal and
  completion run in each step's PR. `docs/user/daily-use.md` says what a click and a drag do in a
  float, with each step.
- Left for later: scrolling while a drag goes past a window's edge, Shift-click to extend the region,
  double and triple clicks, a click that adds a cursor, a click that acts on a list's row, and
  selecting the description's text.

## Alternatives considered

- **Keep closing a float on a press inside it, but not on the wheel.** Rejected: the author wants
  to select text in a float.
- **A press outside closes the float and is swallowed,** as some toolkits' popups do. Rejected: it
  costs a second click, and Emacs and Corfu act on it.
- **The drag only in buffer floats.** Rejected: a tiled window would then be the one place where a
  drag does nothing, and both use the same mapping of a cell to an offset.
- **A click on a completion row selects it, and `TAB` inserts it.** Rejected: Corfu inserts on a
  click, and the preview already shows the selected row.
- **The wheel over `M-x` and `C-x b`'s candidates scrolls them.** Not now: the author keeps
  prompts as they are (ADR 0072, "The wheel scrolls the window beneath … (chosen)").

## Step 1, as built

Built on 2026-12-11. The orchestrator answered two points the decision left out.

- **`M-w` is a buffer float's own key** (`bindings/buffer_float.rs`), so that the region a drag
  selected in it is copied there. Any other key still closes it and acts beneath (ADR 0193). A
  person's copy from a float's buffer is an ordinary kill-ring entry; an agent's would be
  secret, and the agent channel waits while a float is open.
- **The region in a buffer float is drawn** as the floating terminal's copy draws its own
  (ADR 0268, `app/draw/tiled/copy_float.rs`), widened to every buffer float that shows text:
  for any other than a copy, its region alone, from `Editor::region_cells`, which takes the
  float's window while it shows and is selected. Isearch's matches and the other marks a tiled
  window draws stay the copy's: the window keys act in (`keys_window_id`) is unchanged.
- **A press over the float** is `app/terminals/mouse/float.rs`'s, before anything beneath sees
  it: the native sessions' point that came to a request's line by itself (ADR 0182) never
  hears of it, as ADR 0202 said of the floating terminal.
- **A drag in the floating terminal** selects cells, and its release enters copy mode in the
  float, with them as the region (ADR 0268's `copy_dragged`).
- **A drag keeps to the text** a window shows: past an edge it goes on along that edge's row or
  column (`drag_place`), and `Editor::drag_point` does nothing for the cell point is in, so a
  move within a cell costs nothing.
- **Tests:** `oso-core`'s `click_tests.rs` (a drag's mark, region and ring; a float's click and
  drag, and its region's cells; a hidden float takes none), `drag_place`'s, and three e2e flows: a drag in a tiled
  window and `M-w` (`windows.rs`), the mouse in a buffer float (`buffer_float.rs`), and in the
  floating terminal (`terminal/float.rs`).

## Step 2, as built

Built on 2026-12-11.

- **A press** while the completion popup or the description at point shows is
  `app/terminals/mouse/popup.rs`'s, after the native sessions' point that came by itself
  (ADR 0182) has had it, as every press beneath a float has. Over the popup or the description
  it goes no further. Elsewhere it inserts the previewed row
  (`Editor::commit_completion_preview`), closes the popup, and goes on beneath, where
  `mouse_pressed` closes the description as before.
- **A click on a row** is `Editor::completion_popup_click`, in `editor/servers/popup/mouse.rs`:
  it selects the row and inserts it as a preview's commit does, as one undo step of its own with
  its resolve asked for after, and counts as the person's command, as a click does.
- **The wheel** goes through `App::handle_wheel`, for the dev socket's `wheel` as for a real one,
  as the popup's close did not: `events.rs` closed it before. Over the popup,
  `Editor::scroll_completion_popup` moves its rows (`Candidates::scroll`, in
  `complete/front.rs`, the popup's own). A turn elsewhere inserts the previewed row and closes
  the popup; a wheel event that turns nothing, as a trackpad's last may, leaves it.
- **Where the popup is** under the pointer is worked out from the selected window's rows
  (`Editor::screen`) on a press or a turn while it shows, as the dev state's `popup.px` is, and
  on its grid, its shift below the frame's (ADR 0246).
- **Tests:** `oso-core`'s `popup/mouse/tests.rs` (a click's row and undo step, its own row over
  the previewed one, a row not shown, the wheel's rows and selection), and two e2e flows in
  `lsp.rs`: the mouse over the popup (the wheel, a right press, the padding, a row, a press and a
  turn elsewhere), and a press over the description, added to its flow.
