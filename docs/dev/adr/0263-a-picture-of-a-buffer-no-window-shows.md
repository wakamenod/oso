# 0263. A picture of a buffer no window shows

- Status: Accepted
- Date: 2026-12-11

## Context

[ADR 0259](0259-a-picture-of-osos-window-for-agents.md) gave agents `screenshot`: the frame
drawn again offscreen at the surface's size, every pixel outside a window the agent may read
painted over. It left out a buffer no window shows, drawn offscreen at a size the agent gives,
because that needs a window the frame does not lay out, a pane list for it alone, a capture at
another size, and highlighting for rows nobody has shown.
[ADR 0258](0258-frames-paced-by-the-display.md) deferred a render thread, whose first stage
would be the screen's content as owned data: a snapshot the renderer draws from instead of
borrowing the editor's state. The author asked whether doing both together is worth it.

What the code does now:

- **A frame** is built on the UI thread by `app/draw.rs`'s `with_frame`: `tiled::fill` fills
  each tiled window's `WindowCells` (its `Screen`, gutter, signs, region, matches, bands,
  diagnostics' cells) from `Editor` calls that take a `WindowId`, then turns them into a list
  of `oso_render::Pane<'_>` that borrow those cells, the buffer's `DisplaySnapshot` (an O(1)
  snapshot) and its `Highlights`. `RenderState` prepares the list (`Painter::prepare`:
  `Scene::build` shapes rows, the atlas rasterizes glyphs) and encodes it.
- **A capture** (`oso-render/src/capture.rs`) prepares the same list into a texture of the
  surface's size and format, and reads it back on another thread. `App::capture_frame_with`
  (`app/draw/capture.rs`) is the one composition the dev screenshot and `picture` share.
- **The painter keeps shaped rows per `PaneId`, for the panes of the last list only**
  (`Scene::build` drops the rest). So a list made for another purpose costs the window's next
  frame its cached rows, which is why ADR 0259 draws the whole frame's list and paints over.
- **A window outside the layout already exists:** `C-x b`'s stand-in (`oso-core`'s
  `editor/behind.rs`, ADR 0232) is a `Window` the tree does not hold, laid out at the area of
  the window it stands for, with its own `WrapMap`, read only by drawing through
  `Editor::drawn_window`.

What a buffer that no window shows has, and lacks:

| | Has | Lacks |
|---|---|---|
| Text, folds, Org's blocks and scaled headings | the buffer's own; display map per buffer | nothing |
| Soft wrap | | a `WrapMap`, which is per window: built for the peek, as the stand-in does |
| Highlighting (ADR 0111) | file buffers with a language mode, at most 2 MiB, not secret: the worker highlights the whole buffer after its first parse, shown ranges first | internal buffers are highlighted only while shown (`editor/copies.rs`); rows not reached yet are plain |
| Diagnostics (ADR 0138) | on the buffer, as servers report them | the cells and signs, which are made per window |
| Terminal (ADR 0120) | the grid the UI keeps (`hosted.grid`), as `C-x b`'s preview draws it | another size: its program's size is its pty's, and changing it would change the program |
| Picture or PDF (ADR 0231) | the file's bytes | the decoded picture and its texture, made only for windows that show it |
| Web page (ADR 0206) | | never drawn in a picture (ADR 0259) |
| Native transcript (ADR 0165) | | withheld from every agent |

## Decision

The author accepted this on 2026-12-11, through the orchestrator: buffers of text only, by id
from `state`, with nothing loaded; drawn from a line the agent gives, with no cursor, region,
band or match; the size in cells, at most 300 by 200 and 4,096 pixels a side; highlighting
drawn as far as it is, and said; the buffer's own refusal alone, without ADR 0259's refusals
of the screen; the arguments on `screenshot`; and no owned snapshot of the frame.

### What it is

- **`screenshot` takes `buffer`** (an id from `state`), with `columns`, `rows` and `line`, all
  optional. It draws that buffer's gutter and text area, as a window that showed it would,
  into a texture of that size, and returns a PNG as ADR 0259 does. `buffer` and `window` are
  not given together.
- **The size** is in the window's cells: `columns` by `rows`, by default the selected window's
  text area. At most 300 columns and 200 rows, and at most 4,096 pixels a side; the picture is
  then scaled to 1,280 pixels as ADR 0259's is.
- **The view** starts at `line` (1-based, default 1), as a window scrolled there would show it.
  **No cursor, region, current line's band, matches, flash or labels** are drawn: those are a
  window's, and a buffer no window shows has none the agent should learn.
- **What is drawn**: text, faces, highlighting as far as the worker has it, folds, wrapping at
  the given width where the buffer wraps, line numbers and the sign column, diagnostics' marks
  and signs, Org's blocks and scaled headings. No modeline, as ADR 0259.
- **Only buffers of text:** a terminal, a picture or PDF, a web page, a review's side and a
  native transcript are refused in this ADR, each with its reason. A terminal at its own size
  can follow (below).
- **Highlighting not finished** is drawn as far as it is, and the reply says
  `highlighted: false` when the buffer's highlights are not whole at its revision
  (`Syntax::is_whole`). An internal buffer is drawn plain.
- **The reply** is ADR 0259's: `image`, `width`, `height`, `scale`, and, in place of
  `windows`, `buffer`, `columns`, `rows`, `line` and `highlighted`.

### What an agent may see

- **The buffer's rule is `text`'s** (`channel::text::refusal`): never a buffer that may hold
  secrets or is not judged yet, one withheld from agents (ADR 0121), one the channel is still
  opening, a composer's draft, a native transcript. Each refusal is `text`'s reason.
- **The screen's refusals do not apply.** ADR 0259 refuses while a prompt or a composition is
  open, kills are listed, or a buffer that may hold secrets is shown, because those draw into
  the windows it copies. A peek draws one buffer's own panes into a texture of its own, and
  none of what those draw (a prompt's previews and matches, a preedit, a region) is drawn in
  it. It still refuses when no window or surface exists, one picture at a time and two a
  second, shared with window pictures.
- **What it adds to `text`:** how a readable buffer looks while no window shows it: faces,
  highlighting, wrapping, folds, line numbers, diagnostics' marks (which `diagnostics` already
  gives). The person's place in it, their cursor and region are never drawn. Folds are the
  person's (an Org buffer's visibility), as `text` does not say; they are the buffer's look,
  and are drawn.
- **No loading.** Only buffers oso holds, by id from `state`. A file that no buffer holds is
  not loaded for a picture.

### How it is built

The existing path, with a window that is not laid out. No owned snapshot of the frame.

- **`oso-core`: a peek window.** `Editor::peek(buffer, columns, rows, line)` returns a
  `Peek`: a `Window` the tree does not hold, as `C-x b`'s stand-in is, under an id no tiled
  window takes, its regions at the origin of the given size, its own `WrapMap` built
  provisionally as `behind.rs`'s `wrap_as` does, scrolled to `line`. The per-window cells a peek
  draws (`screen_into`, the gutter, signs and diagnostics' cells) gain forms that take the
  window and its regions rather than an id, which the id forms call. The editor stores nothing;
  the value lives for one call on the UI thread.
- **`oso-render`: a capture at a size of its own.** `RenderState::capture_sized(panes, width,
  height)` prepares and encodes into a texture of that size, with the projection set to it
  and then put back. It builds with a second row cache, kept for peeks, swapped in for the call,
  so the window's cached rows stay as they were and the next frame shapes nothing again. The
  second cache is kept, as the window's is in `scene.rs`'s `Scene::build`, for the panes of the
  last peek only. The glyph atlas is shared: a peek that fills it clears it as a frame does.
  A clear does not bump the atlas's generation, which only its growth does; the window's next
  frame looks each glyph up in the atlas again, as every frame does, and its glyphs come back
  within the budget of 64 a frame, as after any clear. So, as today, a glyph may be missing
  for a frame or two.
  The panes' regions are on the frame's pixel grid, from the texture's top left, so the size
  `oso` asks for counts the grid's top-left margin as well as its cells.
- **`oso`: one window's panes.** The text, gutter and sign panes of one window are made by a
  function of (window, buffer, regions, cells) that `tiled` and the peek both call. The peek's
  pane list has those panes alone, on `Layer::TILED`, with pane ids of their own.
- **The picture's thread** reads back, scales and encodes as ADR 0259's; nothing is painted
  over, as nothing else is drawn.

### Cost

- **The UI thread:** a provisional wrap of the buffer when it wraps (what `C-x b`'s preview
  pays for each buffer it shows), the cells of the rows in view, and shaping and rasterizing
  those rows, which are not cached the first time. Expected about a window's first frame:
  under 2 ms for 80 rows of a file, measured by the implementation.
- **The GPU:** one texture of at most 4,096 by 4,096 (64 MiB) for the call, dropped after
  the read-back. Peeks share window pictures' limits.
- **The second row cache** is bounded as the window's (`evict`), and dropped when the font
  changes, as the window's is.

### Not in this ADR

- **A terminal at its own size.** Its grid is kept while hidden; drawing it needs the grid
  pane and `text`'s two terminal refusals. Small; it follows if the author wants it.
- **Pictures and PDF pages of buffers no window shows.** They need the picture decoded and
  uploaded for no window.
- **A file loaded for a picture,** shown nowhere: it would leave a buffer in the person's list,
  or need a load that is dropped after.
- **Asking the worker to highlight a peek's rows first** (as shown ranges): worth it only if
  agents meet plain rows often.
- **Headless rendering for tests:** `capture_sized` would draw a pane list without a window,
  but `RenderState` still needs a surface to be made. A constructor without one is a separate
  decision, with CI's GPUs.
- **The screen as owned data, and a render thread:** a peek runs on the UI thread at once, as
  a capture does, so borrowed panes are enough. The owned snapshot is the first stage of a
  render thread, which ADR 0258 considers again once pacing is measured.

## Changes to accepted ADRs

- [ADR 0259](0259-a-picture-of-osos-window-for-agents.md), "Not in this ADR: a buffer that no
  window shows": this ADR draws it, for buffers of text. Its refusals keep holding for a
  picture of the window; a picture of a buffer has `text`'s alone.

## Consequences

- An agent can look at a file it changed, or one beside it, as the person would see it, without
  moving the person's windows or showing the file to them.
- A REVIEW.md gate: the channel and what it reveals. What is new is a readable buffer's look
  while unshown, never more of its text than `text` gives, and never the person's place in it.
- Public API: a `Peek` and window-taking cell functions in `oso-core`; `capture_sized` in
  `oso-render`. Both snapshots in `guardrails/public-api/` change. No new crate, crate edge,
  dependency or `unsafe`.
- The panes of one window come from one function, which a later owned snapshot would also use.

## Alternatives considered

- **The screen as owned data first (ADR 0258's stage 1), then the peek on it:** the peek needs
  none of it, as it draws at once on the UI thread. Owning every pane's data means copying
  screens, cells and spans each frame, and changes `Pane`'s lifetime throughout `oso-render`
  and `app/draw`, for no gain until a render thread exists.
- **Showing the buffer in a window for a moment, capturing, then putting the window back:**
  moves the person's layout and windows' places, runs hooks that showing runs, and a frame in
  between would show it.
- **A peek stored in the editor, found by `drawn_window`, as the stand-in is:** every
  id-taking function would work unchanged, but it is state that must be cleared on every path,
  and that an agent's call leaves for the person's next frame if one is missed.
- **Drawing the peek into the frame's own list, off its area:** regions are on the surface,
  and a peek larger than the window would not fit.
- **A size in pixels:** an agent thinks in columns and rows, and cells keep the text sharp at
  the window's scale.
- **The person's cursor and region, hollow, at the buffer's last place:** shows where the
  person was in a buffer they are not looking at, which `state` does not give.
