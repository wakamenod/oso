# 0268. Terminal copy mode in the float, and with the terminal's look

- Status: Accepted (the author, 2026-12-11, through the orchestrator, each choice as recommended); amended by 0297
- Date: 2026-12-11

## Context

[ADR 0203](0203-terminal-copy-mode-as-the-authors-ghostel.md) built copy mode as the author's
ghostel: `C-c C-t`, `C-SPC`, `C-c M-p`, `C-s` or a mouse drag swap the terminal's window to a
second, read-only internal buffer, `NAME (copy)` in `Mode::TerminalCopy`, built from the screen
and scrollback as text. The author reports that entering it "turns into a normal buffer", and
that they want to use it while it stays in the float, as in Emacs.

What changes on entering it today:

- **From the floating terminal** (ADR 0202), the float hides and the copy shows in the tiled
  window beneath (ADR 0203, step 2, Q5), as ADR 0193's float takes no global key and hides for
  a prompt. The window beneath changes, and the float is gone until copy mode is left.
- **The copy is drawn as a buffer's text, not as the terminal's grid** (`app/draw/tiled.rs`:
  only `is_terminal()` draws a `GridView`):
  - only the foreground colour, folded to the nearest of the 16 (ADR 0203, Q3-1): no
    background, dim, underline, strike or reverse, and no 256-colour or true colour;
  - lines wrap at spaces (ADR 0100), not at the terminal's column;
  - line numbers and the sign column show if they are on, as `editor/gutter.rs` leaves them
    out for a terminal alone, which narrows the text and wraps it again;
  - the modeline is a file's: the name `NAME (copy)`, the position and the mode `Copy`, where a
    terminal's shows its mode, `Session` and its program's title (`editor/status/state.rs`);
  - session mode's keys (`C-c C-n`, `C-c C-b` and the rest, ADR 0143) are gone, as the copy
    hosts no session.

The author chose, through the orchestrator on 2026-12-11:

- Copy mode entered from the floating terminal stays in the float: the copy shows in the same
  float, at its place and size, and leaving shows the terminal there again. The window beneath
  does not change.
- Design B of the plan: keep the copy's buffer, so that every text command still works there,
  and give it the terminal's look, its modeline and its session's keys.
- Live output in a copy, and the scrolled-back position on leaving, stay as ADR 0203 has them
  unless the author says otherwise.

## Decision

Two steps, each a pull request of its own.

### Step 1: copy mode in the float

- **From the floating terminal, the copy shows in the float,** in the terminal's place: the
  float's window, place, size and the window beneath stay; only the buffer it shows changes.
  The window beneath is not touched. Leaving shows the terminal in the float again, at its
  bottom, as ADR 0203 leaves a tiled one, and drops the copy.
- **The float is the same size, so the PTY is not resized**, and the copy's text area has the
  terminal's columns.
- **Keys in the float's copy:** the copy's own (`q`, `C-g`, `M-w`, `RET`, a typed key, ADR
  0203), then the floating terminal's (`` C-` ``, `C-M-p`), then the global keys, acting in the
  copy as in a tiled window: motion, the mark and the region, isearch and migemo, jumps.
  ADR 0193's "any other key closes it" does not hold for a copy.
- **What leaves the float:** `` C-` `` and a press outside the float leave copy mode and hide
  the float, as they hide the floating terminal. A command that shows another buffer or selects
  another window (`C-x b`, `C-x o`, `C-x 1`) leaves copy mode, hides the float and acts beneath,
  as such a key does from the floating terminal (ADR 0202, Q1).
- **`C-M-p` moves the float** with the copy in it.
- **A prompt hides the float while it reads,** as ADR 0193 has it, and the float comes back
  with the copy once it closes: `M-x`, `M-s l`, and `C-s`'s `consult-line`, whose `RET` shows
  the copy in the float at the line picked and whose `C-g` shows the terminal there again.
  isearch and jumps begun in the copy keep the float shown.
- **The agent channel:** the copy in the float follows its terminal, as ADR 0203 has it, and is
  not withheld as an internal buffer in a float is. The channel waits while the float is open,
  as for any float (ADR 0193).
- **The floating terminal in its split window** (``C-M-` ``) is a tiled window: copy mode there
  is unchanged.

### Step 2: the terminal's look

- **The copy draws each cell's look as the terminal's grid draws it:** foreground and
  background, palette and true colours as the grid resolves them, dim, inverse, hidden,
  underline with its style and colour, and strike. Bold and italic are drawn regular, as the
  grid draws them (ADR 0120). Theme faces still draw over it: the region, isearch's matches and
  the cursor.
- **The thread reads the whole look** from the formatter's SGR sequences, as it reads the
  foreground today (`copy/sgr.rs`), with the terminal's palette at the time of the read. The
  runs are built off the UI thread with the text.
- **It wraps at the terminal's column,** not at spaces: a row breaks where the next character
  does not fit, and a wide character that does not fit goes to the next row whole, as the
  terminal does. The text stays logical lines, so search and `M-w` still cross a soft wrap.
- **No gutter:** no line numbers, no sign column, and none of the visual aids a terminal has
  none of (whitespace marks, the current line's band, indent guides).
- **The modeline is the terminal's:** its name, its mode or `Session`, its program's title, and
  a `Copy` mark. No position or encoding. In the float, which has no modeline, the echo area
  says it, as today.
- **A session's copy takes session mode's keys** (ADR 0143): `C-c C-n`, `C-c C-b` and the rest
  act on the copy's terminal's session. One that sends the program text or a key leaves copy
  mode first, as a typed key does.

### Left as they are

- Output that comes while the copy shows is not shown until copy mode is left (ADR 0203, Q6).
- Leaving goes to the terminal's bottom, not to where its view was scrolled back.
- The mouse in the float's copy: the wheel scrolls the copy. A press or a drag in it takes the
  rules [ADR 0269](0269-the-mouse-in-a-buffer-float.md) gives a buffer float once that lands;
  until then the float takes no click or drag (ADR 0202).

## Open choices

### Step 1

- **S1-1. How the float takes the copy.** (a) A new `Editor` call that shows another buffer
  in the open float's window, keeping its place and the window beneath, with a fourth kind of
  float, a terminal's copy, under the terminal's rules. (b) Close the float and open a new one
  on the copy at the same place. Recommended: (a), as (b) selects the window beneath between
  the two, and a prompt open at that moment would close onto the wrong window. A new public
  item of `oso-core`.
- **S1-2. What "acts beneath" is.** (a) After each command in the float's copy, a command that
  changed the float's buffer or the selected window leaves copy mode and hides the float.
  (b) A fixed list of commands. Recommended: (a), which needs no list to keep in step.
- **S1-3. Hiding the float in copy mode.** (a) `` C-` `` leaves copy mode and drops the copy;
  the next `` C-` `` shows the live terminal. (b) The copy is kept, and the float shows it again.
  Recommended: (a), as ghostel's fast exit leaves for any key not its own; (b) keeps a hidden
  copy of up to 64 MiB alive.
- **S1-4. A prompt over the float's copy.** (a) The float hides while the prompt reads and
  comes back with the copy (ADR 0193). (b) The float stays drawn under the prompt.
  Recommended: (a); (b) changes how every float and prompt are laid out.
- **S1-5. isearch and jumps in the float.** (a) Begun in the copy, they keep the float shown and
  run in it. (b) They hide it, as ADR 0193 and ADR 0202 say for every float. Recommended: (a),
  the author's "use it while it stays a float"; it is a change to those two ADRs' rule for a
  copy only.

### Step 2

- **S2-1. Where the look is held.** (a) The host keeps the copy's runs and gives the visible
  ones to the text pane when it draws, as it gives a transcript's fills; a copy is never edited,
  so its offsets do not move. (b) A new kind of `Highlight` with an index into a table of looks
  in `oso-core`. Recommended: (a): no new public type in `oso-core`, and `Highlight` stays a
  class that names no colour (ADR 0111).
- **S2-2. A background that runs to a row's end** (a diff's added line, a status bar).
  (a) Drawn to the window's edge, as Emacs's `:extend`, with no spaces added to the text, so
  `C-e` and `M-w` are unchanged. (b) Kept as trailing spaces in the text. (c) Dropped, as
  today. Recommended: (a).
- **S2-3. The `Copy` mark.** (a) The terminal's modeline with `Copy` in place of its mode.
  (b) The terminal's modeline with `Copy` added and the position (`L12/4567`). Recommended: (a).
- **S2-4. The buffer's name.** (a) `NAME (copy)` stays, for `C-x b` and the agent channel, and
  only the modeline shows the terminal's name. (b) The modeline shows `NAME (copy)`.
  Recommended: (a).
- **S2-5. Cell widths.** The text pane measures a character with `unicode-width`, the terminal
  with the library's rules, so an emoji with a variation selector or an ambiguous-width
  character can wrap one column apart. (a) Accept it and note it. (b) Measure the copy with the
  library's widths. Recommended: (a), for now.

## Changes to accepted ADRs

- **[ADR 0203](0203-terminal-copy-mode-as-the-authors-ghostel.md):**
  - Step 2, Q5, and "Entering and leaving", "From the floating terminal": the copy shows in the
    float, not in the window beneath; the window beneath is not touched (step 1).
  - Q3-1 and "Colors (step 3)": the copy draws the grid's whole look, not the foreground folded
    to the 16 (step 2).
  - Q-C: the modeline is the terminal's with a `Copy` mark; the name stays `NAME (copy)`.
  - "What the copy holds", "Long lines wrap": at the terminal's column, not at spaces.
- **[ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md):** a float may show a
  terminal's copy, which takes the global keys and keeps isearch and jumps in it; any other float
  is unchanged.
- **[ADR 0202](0202-the-floating-terminal-as-the-authors-popterm.md):** in copy mode, the float's
  keys are the copy's and the global ones, and isearch begun there keeps it shown.
- **[ADR 0100](0100-soft-wrap.md):** a terminal's copy breaks at the column.

## Consequences

- Copy mode from the floating terminal no longer disturbs the tiled windows.
- The copy looks like the terminal it came from, and every text command still works in it.
- The float gets a fourth kind and a key rule of its own; its tests and the floating terminal's
  end-to-end flows grow.
- The copy's look costs more to read and to hold: runs of a full look in place of a colour
  byte, within ADR 0203's 64 MiB bound and its read budget, measured again in step 2.
- The display map gets a second break rule, at the column, for this buffer alone.

## Alternatives considered

- **Copy mode over the terminal's grid, as tmux's:** the look for free, but every motion would
  be written again over cells and search would run on the terminal's thread; isearch, migemo,
  `consult-line` and jumps would not work there, against ADR 0203. The author chose B.
- **The copy's text for commands, the frozen grid for display:** the exact look, but a second
  display path, a map from offsets to cells across joined wraps, and a frozen grid held for
  the whole scrollback. Far more cost for the last few pixels.
- **Keeping the copy in the window beneath, as ADR 0203 has it:** not what the author asked.

## Step 1, as built

- `Editor::show_in_terminal_float(buffer, place)` shows the floating terminal or its copy in
  the open float's window, and moves it for `C-M-p`; with no such float open it opens one.
- While the float shows a copy and keys act in it, oso-core takes its window as the one keys
  act in (`keys_window_id`) where it took the tiled window: the region, isearch's matches and
  where a given-up isearch goes back, a jump's views and target, `restore_positions_in`, and the
  buffer `consult-line` searches. Its regions are the float's text area, with no gutter.
- A command leaves the copy's float (S1-2) when, with nothing over the float, another window is
  selected, or the window beneath shows another buffer than it did, as `C-x b` answered from it
  does. A key nothing binds leaves the float open, where it closes any other float.
- `consult-line`'s preview of the line picked shows in the window beneath while its prompt reads
  and the float is hidden, as it previews behind any prompt (ADR 0233).
- The float draws the copy's region, isearch's matches and a jump's matches and labels from the
  float's window, as a tiled window draws its own.

## Step 2, as built

- The terminal's thread reads each run's whole look from the formatter's SGR sequences:
  `Copied::looks`, runs of `oso_term::Look` (a cell's colors, underline and attributes, but its
  character), in place of `Copied::colors`, and `Copied::columns`, the terminal's width. A
  palette color stays an index and is resolved as the grid resolves it.
- A line whose last row ends in a background ends in a line feed of that background (S2-2
  (a)): the copy's text gets no spaces, and that run is drawn to the text area's right edge.
  The background is the one an erase (`EL`, `ED`) left in the row's last cell, which the
  formatter does not write and is read from the cell, or the last dropped space's when the
  row's cells reach the terminal's width. A background on trailing spaces that stops short of
  the row's end is dropped with them, as no part of S2-2 keeps it.
- The host keeps a copy's runs on its terminal (S2-1 (a)), turned into the grid's colors once,
  and each frame gives the text pane those in view as runs of the frame's cells
  (`frame::match_cells`). `TextView::looks` draws them: the backgrounds behind the theme's fills,
  underlines and strikes over them, and the text's colors where no theme fill or cursor box is;
  a hidden run's glyphs are not drawn.
- `CopyMarks` holds the terminal's columns and its buffer. Rows break where the next cluster
  does not fit in a row of that many cells, a wide one whole to the next row, and no space
  hangs; a window narrower than the terminal breaks at its own width. Such a row may fill the
  window, which keeps no cell for the wrap mark and then draws none, so a copy as wide as its
  terminal breaks where the terminal did. The modeline names the
  terminal and says `Copy` and the terminal's note (S2-3 (a), S2-4 (a)).
- A copy has no gutter, current line's band, whitespace marks or trailing whitespace's fill.
- A session's terminal's copy takes session mode's keys over copy mode's; its commands find the
  copy's terminal as their session. Whatever is sent to a terminal whose copy shows leaves copy
  mode first, as a typed key does.
- Widths are the text pane's (S2-5 (a)).
- `Highlight::Terminal`, which the copy drew its colors with before, is left in place unused.
