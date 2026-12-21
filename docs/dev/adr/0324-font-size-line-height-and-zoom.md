# 0324. Font size, line height and zoom

- Status: Accepted (the author, 2026-12-19, through the orchestrator), amended by 0337 (the
  families are a setting)
- Date: 2026-12-19

## Context

The font is 13 pt, a constant in the tip crate since
[ADR 0036](0036-text-system-and-glyph-atlas.md), and a row is as tall as the font's own line:
16 px at scale 1, 31 at scale 2. The author finds the text small, and wants to try sizes on
their own displays before choosing a new default.

A row taller than its font's line broke three things, which were mended first, with nothing
changed at 13 pt but how box characters look:

- box drawing and block elements, which a font draws for its own line, left gaps (#1304);
- "one point" was the cell's height over 16, so corners and lines grew with the row (#1306,
  [ADR 0075](0075-a-float-as-a-panel-attached-to-the-top-edge.md), as amended);
- lines under text sat at the row's bottom, away from the text (#1306,
  [ADR 0300](0300-a-pane-header-in-place-of-the-modeline.md), as amended).

The author answered the questions below on 2026-12-19, by question card.

## Decision

### Size and line height

- **Two settings:** `[ui] font_size`, in points, from 8 to 32, kept to a tenth; and
  `[ui] line_height`, a multiple of the size, from 1.0 to 2.0, kept to a hundredth. A number out
  of range is reported and clamped, and another type reported and ignored, as `inactive_dim`'s
  are. A change applies at once.
- **The default does not change, and is open:** 13 pt, and no line height. The author chooses a
  new one after using the settings and the zoom.
- **No line height is not a multiple.** It is the font's own line, its ascent, descent and
  leading, rounded up: with Menlo at 13 pt, 16 px at scale 1 and 31 at scale 2, which is 1.23 and
  1.19 times the size. So no multiple gives today's row on both, and leaving the setting out does,
  exactly. 1.3 at 13 pt is 17 px and 34.
- **A row is the size times the multiple, in whole pixels, and never less than the font's own
  line.** So from 1.0 to about 1.2 a line height changes nothing with Menlo. What a row has over
  the font's own line goes half above it and half below, an odd pixel below
  (`CellMetrics::above` and `below`).
- **A heading's larger row** (ADR 0246) has the same multiple of its own size.

### What is drawn in a taller row

- **Box drawing and block elements (U+2500 to U+259F) are oso's shapes, not the font's:** each is
  a bitmap the size of its cell, kept in the atlas as a glyph is. Lines are whole pixels, a point
  thick, and heavy ones two; bold changes nothing. The shades `░▒▓` are even greys, not dots (the
  author's choice, 2026-12-19, from pictures).
- **Lines under text keep their distance from the baseline** at any line height.
- **A point is the height of the font's own line over 16,** so it follows the size and not the
  line height.

### Zoom

- **One size for the whole frame.** Windows share one grid of cells, floats and terminals too.
- **Three commands,** with the names of Emacs's, which scale one buffer: `text-scale-increase` and
  `text-scale-decrease` go a point a press, or N points with a numeric argument, and
  `text-scale-reset` goes back to the configured size. The multiple is kept. At 8 and 32 pt they
  say so. The echo area says the size, and `*Messages*` does not. They are `Reach::Person`: an
  agent does not change how the person's frame reads.
- **Keys, the same table on every OS:**

  | Keys | |
  | --- | --- |
  | `C-x C-+`, `C-x C-=`, `M-+`, `M-=` | larger |
  | `C-x C--`, `M--` | smaller |
  | `C-x C-0`, `M-0` | the configured size |

  Meta is Command on macOS, so these are the keys other apps have there (the author's choice). On
  Linux and Windows Meta is Alt; the table and what it costs, below, are the same there.
- **What is lost: `M--` and `M-0` no longer begin a prefix argument.** `C-u -` and `C-u 0` do, and
  `M-1` to `M-9`. Once one is begun, `M--` and `M-0` go on it as before: `M-1 M-0` is 10, and
  `M-5 M--` is -5. In an open menu a plain `-` can be a head's key, so a negative argument begins
  with `C-u M--` there.
- **A zoom key of one press runs whatever is open** and closes nothing: a prompt, a question, a
  search, a replace, a menu, a jump, a page's link hints, a float, the completion popup. The size
  is how well the person reads what is in front of them. This holds for a key the person binds to
  the commands too. What binds the key itself keeps it, as a menu's head on `M-=`.
- **The `C-x` keys do what any key after `C-x` does there:** they zoom in a prompt that reads text,
  end a search or a float first and then zoom, and are refused in a question. `C-x` already means
  that in each, and keeping it back for four sequences would change what every other one does.
- **On a web page, `M-=`, `M-+`, `M--` and `M-0` zoom oso's frame,** in a field or not, and `C-+`,
  `C-=`, `C--` and `C-0` the page, as before (ADR 0313). The two are apart: a page's own zoom is
  kept for its site, and its chips take the frame's size.
- **In a terminal,** semi-char mode keeps the four for oso. `C-q` sends the next key to the program,
  such as a shell's own `M-0`, and char mode sends every key.
- **How long it lasts:** oso's own restart keeps the size zoomed to, and a new start has the
  configured one. Editing `font_size` replaces it, so that the edit shows; editing anything else
  does not.

### How it is done

- **The editor holds the size:** the configured one and the one zoomed to, in tenths of a point
  (`oso-core`'s `editor/text_size.rs`). A command changes only that.
- **The host follows it** (`App::sync_font`) after each event, before what places pages and sizes
  terminals. Where the size, the line height or the scale differs from what the fonts were loaded
  for, it loads the two text systems again, which empties the glyph atlas and the shaping cache,
  gives the editor the new grid, and lays the frame out again. Terminals then get their new rows
  and columns, so their programs redraw, and a page's chips are painted again.
- **The line height goes to `oso-platform`** in `FontRequest::line_height`, so a system with no font
  has the same rows (`NullTextSystem::new` takes the request).
- **A restart carries `text_size`,** in tenths of a point, only while zoomed. `STATE_VERSION` stays
  6: it is how the text looks and guards nothing, and an older build draws the configured size.
  One that is out of range is left out, and never refuses a restart.

### What a press costs

Measured on 2026-12-19 in release builds on an Apple Silicon Mac, at scale 2, with a window of
1400 x 900 pt full of source text:

- Loading the two fonts takes about 4 µs each, tens of µs for a size not used before, and 1.1 to
  1.5 ms the first time in a process.
- The first frame after it shapes every row and rasterizes every glyph again. Its preparation, timed
  in the renderer alone without a window, takes 0.4 to 0.6 ms of CPU from 13 to 32 pt and 0.9 ms at
  8 pt, against 0.05 to 0.17 ms for the frames that follow. That is far inside a 10 ms refresh, so a
  held key keeps up, and presses that come between two frames share one. Text with many different characters, as Japanese, fills in over a few
  frames, as new text does (ADR 0282).
- Each press tells every shown terminal's program its new size, and it draws itself again. Nothing
  puts that off until the presses end.

The old size's glyphs and rows are dropped, not kept, so zooming back costs the same, and
repeated presses take no more memory.

## Changes to accepted ADRs

- [ADR 0036](0036-text-system-and-glyph-atlas.md), "Default font": 13 pt is the default of a
  setting, not a constant. The families stay constants.
- [ADR 0058](0058-word-motion-prefix-argument-and-secret-positions.md), "The prefix argument":
  "`digit-argument` (`M-0` to `M-9`) and `negative-argument` (`M--`)". `M-1` to `M-9` begin an
  argument, and `M-0` and `M--` only go on one already begun. Where an accepted ADR begins one
  with `M--` or `M-0`, as [ADR 0091](0091-multiple-cursor-keys-and-m-y.md) does before `C->`, it is
  `C-u -` or `C-u 0` now.
- [ADR 0117](0117-menus.md), "The prefix argument (Q15)": the same, inside a menu.
- [ADR 0120](0120-the-terminal.md): semi-char mode's keys, as
  [ADR 0143](0143-agent-keys-on-c-c-a-and-an-agents-menu.md) last listed them, gain `M-=`, `M-+`,
  `M--` and `M-0`.
- [ADR 0206](0206-a-browser-in-a-pane-through-cef.md), "Keys, the mouse and focus": the keys oso
  keeps on a page gain the same four.

## Consequences

- A larger size shows fewer rows and columns. In a window of 1400 x 900 pt at scale 2, it shows
  172 columns of 54 rows of text at 13 pt, and 153 of 42 at 15 pt and 1.3, where two windows side by
  side have 76 and 75 columns.
- An oso with `font_size` set loads its fonts twice at a start where the window opens before the
  file is read, as the theme of the file comes after the remembered one.
- A shell's `M-0` and `M--`, and those of a program in a terminal, need `C-q` first.
- An Org table's bars are the ASCII `|`, so they stay apart in taller rows.

## Alternatives considered

- **Option's keys (`s-=`, `s--`, `s-0`):** nothing is lost, but they are not the keys a macOS person
  presses, and the author chose Command.
- **Only `C-x C-+` and its kin:** nothing is lost, but each step is two presses, and a question or a
  menu cannot be read larger.
- **Going on with a plain `+`, `-` or `0` after `C-x C-+`, as Emacs does:** a `0` or a `-` typed next
  would zoom rather than go in the text. `M-=` is one press already.
- **A multiple as the default line height:** no one multiple gives today's row at both scales.
- **The zoom as a number of steps added to the setting:** after finding a good size by zooming and
  writing it in the file, the text would be larger than written.
- **A size for each window:** windows share one grid of cells, so it is a larger change, and the
  author wants one size.
- **A point as the font's size over 13:** at scale 2 and 13 pt that is 2 px, not today's 1.94, so
  today's corners and shadows would change.
- **Stretching the font's box glyphs to the row:** lines would get thicker in one direction, and
  blur.
- **The whole extra height below the text, or above it:** the text would sit off the middle of the
  selection, the current line's band and the header's pill.
