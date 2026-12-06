# 0232. `C-x b` previews in the window behind

- Status: Accepted
- Date: 2026-12-06

## Context

[ADR 0088](0088-switching-and-killing-buffers.md) previews `C-x b`'s selected buffer inside the
centred float: the list takes the left 2/5 and a read-only preview the rest (its Q4 (a)). It
considered "the preview in the window beneath, as consult does" (Q4 (c)) and set it aside: the
float covers most of that window, and moving through the list would put each buffer on the
screen, a buffer that may hold secrets with it.

On 2026-12-06 the author chose consult's way, as their Emacs has it. There `C-x b` is
consult-buffer in vertico-posframe, with `vertico-cycle` and 18 rows. Its buffer sources keep
consult's default `preview-key` `any`: as the selection moves, the window the minibuffer came from
shows the selected buffer. `C-g` puts the original buffer back, with its point and scroll, and
`RET` keeps the buffer. The recent-file, project recent-file and bookmark sources preview only on
`C-M-p` and `C-M-n`, which no map of the author's binds in the minibuffer, so consult binds them
to `ignore`: they preview the selected row and do not move the selection.

consult's rules, probed in `emacs -Q --batch` with consult 20261004 (`consult--buffer-preview` and
`consult--with-preview-f`):

- The preview switches with `switch-to-buffer … 'norecord`, so `buffer-list` keeps its order, and
  nothing is added to `recentf-list`.
- When the minibuffer exits, the preview is called with no candidate, which shows the original
  buffer again. The window's point and start come back exactly, and its `window-prev-buffers`
  and `window-next-buffers` are put back as they were.
- `RET` then switches with a record, as `switch-to-buffer` does.
- Only Emacs's own `buffer-display-count` and `buffer-display-time` show that it was displayed.

## Decision

The author chose this on 2026-12-06, through the coordinator, with the answers below.

### What shows

- **The float does not split for `C-x b`:** the list takes its whole width, as `M-x`'s does
  (ADR 0076). `C-x k` and `C-x C-r` are as before.
- **The window `C-x b` would show the buffer in draws the selected buffer in place of its own**:
  the tree's window beneath the prompt, never the side window or a docked one, as `RET` would
  use. It draws that buffer's text, gutter and modeline, from where the window would be in it
  after `RET`: its own place there (ADR 0088), else where another window left it (ADR 0112),
  else a transcript's end (ADR 0165), else its start. Its cursor is hollow, as every window's
  beneath a prompt (ADR 0072), with no region, match or band of the window's own.
- **It follows the selection at once,** with no delay, and the buffer's changes as they come.
- **The gutter is the one the selected buffer takes,** in the window's area; the frame's
  layout does not change, so no window is wrapped again and no terminal is resized.
- **A terminal shows its grid** as its program last drew it, cut to the window, never resized.
  A web page shows its buffer's text; while the window draws another buffer, its own page's view
  hides, as under a float, wherever the float is. The window's own docked windows and footer
  are not drawn while it draws another buffer, and a session drawn there shows without them.

### Drawing only

- **The window does not change until `RET`.** What it shows, its cursors, marks, view and
  places, its way back (ADR 0063), its wrap, the frame's layout, the order of the buffers
  (ADR 0171), the recent files (ADR 0148), what a session's attention counts as seen
  (ADR 0121, ADR 0140), a review's pairs and seen marks (ADR 0122), the docks (ADR 0170),
  terminals' sizes (ADR 0120), web pages' views (ADR 0206), and all the agent channel and the dev
  socket's `get-state` say of windows stay as they are.
- So **`C-g`, or anything else that closes the prompt,** puts nothing back: nothing moved.
- **`RET` switches as before,** and the window lands where the preview drew it.

### What may hold secrets

- **A buffer that may hold secrets, or one not judged yet, is never drawn behind.** On its row
  the window keeps the last buffer drawn behind that is still safe, or its own, and the row's
  annotation says `may hold secrets` in the annotation's face, as the preview said.
- **This is checked at each frame:** a buffer found to hold secrets while drawn behind stops
  being drawn before any command ends.
- Nothing of ADR 0044, 0063 and 0079's withholding turns on for a preview, as before.

### Recent files

- **A recent file's row draws nothing new behind** (consult's keyed source): the window keeps
  the last buffer.
- **`C-M-n` and `C-M-p` preview the selected row where it is, without moving**
  (`preview-completion`, in every prompt that completes, as consult binds them to `ignore`).
  The previews that follow the selection already show it; on a recent file's row of `C-x b`
  they say `not open` beside the answer, where `No match` shows, as Emacs's minibuffer
  shows a message while it reads. Drawing the file's lines behind on these keys, read
  through the reader `project-search` uses (ADR 0114), comes in a later change.

### The dev socket

- **`get-state`'s `completion` gains `behind`:** the id of the buffer drawn behind the float, or
  `null` while the window draws its own. `preview` and `preview_kind` still say what the selected
  row previews (ADR 0114). The agent channel's `state` does not change.

### Where it lives

- **`oso-core`:** `editor/behind.rs`, a private module, keeps the prompt opened with
  `CompletionStyle::behind`, which previews behind while it is the innermost, and the stand-in:
  a `Window` named as the one it stands for, showing the selected buffer, laid out as `window_shows` would, with the
  regions of its gutter. `Editor::fit_behind` brings it in step after each command, as a prompt
  opens and as a buffer changes. `Editor::drawn_window`, `drawn_screen_of`, `drawn_gutter_into`
  and `drawn_status_into` give what a window draws, for drawing alone; everything else keeps
  reading the window. `place_arriving` is shared with `window_shows`.
- **`oso`:** the tiled panes (`app/draw/tiled.rs`, its modeline and footer), the terminals'
  grids and the web pages' cover (`app/draw.rs`, `app/draw/pages.rs`) draw what the window
  draws; the float's selected row says `may hold secrets` (`app/draw/float/preview.rs`); `C-x b` opens
  with `CompletionStyle::behind` (`dispatch/prompts/buffer.rs`); `dev/state.rs` gives `behind`;
  `preview-completion` is in `commands/complete.rs`, on `C-M-n` and `C-M-p` in
  `bindings/complete.rs`.
- **Public API:** `CompletionStyle::behind`, `Editor::preview_behind`, `Editor::drawn_window`,
  `Editor::drawn_screen_of`, `Editor::drawn_gutter_into` and `Editor::drawn_status_into`. No new
  crate, crate edge, dependency, public module or public trait.

### Tests and measures

- `preview-completion` (`dispatch/recent_tests.rs`): on a file row, `C-M-n` and `C-M-p` say
  `not open` and the selection stays.
- `oso-core` (`editor/behind/tests.rs`): the stand-in follows the selection; it lands where `RET`
  does; moving and `C-g` change nothing a visit would; a buffer that may hold secrets, or not
  judged yet, never shows and the last safe one stays; one found to hold secrets stops at once;
  the current buffer's row draws the window; the list's width; an edit followed; the gutter the
  buffer takes in the window's area; the buffer shown as the prompt opens.
- Text-grid snapshots of `C-x b` (`buffers_preview`, `buffers_c_x_b`, `buffers_recent_files`)
  draw the window behind the float.
- A flow (`just e2e`, `buffers.rs`): `behind` follows `C-n` while the window's buffer stays; `C-g`
  leaves its cursor and scroll; `RET` switches.
- `just perf`'s `C-x b` moves with 100 buffers open are reported: a move now lays out the window's
  rows of the selected buffer, not the preview's 18.

## Questions

Put to the author through the coordinator, the recommended option first.

1. **Where `C-x b` previews:** (a) in the window behind the float, as consult-buffer; (b) as
   ADR 0088, inside the float. The author chose (a).
2. **How:** (a) a stand-in only drawing reads, so nothing has to be put back; (b) switch the
   window and put it back on `C-g`, as consult does. The author chose (a).
3. **`C-M-p` and `C-M-n` on a recent file's row:** (a) nothing in this change, and a later one
   draws the file's lines behind through the reader `project-search` uses (ADR 0114); (b) both
   now; (c) open the file as a temporary buffer, as consult does. The author chose (a).
4. **`may hold secrets`:** (a) on the selected row only, as the preview had it; (b) on every row
   of such a buffer. The author chose (a).
5. **The record:** (a) this ADR, amending 0088; (b) a section in 0088. The author chose (a).

## Changes to accepted ADRs

Each passage below stays in its ADR as written; what holds now follows it. When this ADR is
accepted, the status of ADR 0088, ADR 0100 and ADR 0148 gains `0232`. The author accepted it on
2026-12-06.

- [ADR 0088](0088-switching-and-killing-buffers.md), "The preview", from "Inside the float, which
  keeps its size" to "A narrow frame gives up the preview", and Q4 (a): for `C-x b` the float
  does not split, and the window behind it draws the selected buffer, as this ADR says. The
  split, the divider and the bar that ends at it hold for `C-.` and the other previews.
- ADR 0088, "A buffer that may hold secrets is never previewed … the preview says `may hold
  secrets`": for `C-x b` it is never drawn behind, and the selected row's annotation says so.
- ADR 0088, Alternatives, "The preview in the window beneath, as consult does": chosen now; the
  buffers that may hold secrets are never drawn there.
- ADR 0088, Consequences, "`C-x b` is 2/5 of the float for names": it has the float's width.
- ADR 0088, Tests, "Text-grid snapshots of `C-x b`: the split, a narrow frame without the
  preview": the window behind the float instead.
- [ADR 0148](0148-recent-files.md), "The preview of a file row says `not open`": a file row draws
  nothing new behind; the window keeps the last buffer.
- [ADR 0100](0100-soft-wrap.md), "`C-x b`'s preview, which wraps the previewed buffer at the
  preview's width": at the window's text width.
- `ui.md`, "Preview inside the popup": `C-x b` previews in the window behind instead.

## Consequences

- Moving through `C-x b` shows each buffer where `RET` would leave it, in the window it would
  show in, as the author's Emacs does, with the list at the float's full width.
- `C-g` cannot leave the window anywhere else, and nothing a visit records happens until `RET`.
- A buffer that may hold secrets still never reaches the screen through a list.
- Drawing reads four `drawn_*` functions where it read the window, so a later reader of a
  window's state must pick the right one: drawing the `drawn_*`, all else the window.
- A move lays out up to a window of rows of the selected buffer, which costs more than the
  preview's 18 rows did.

## Alternatives considered

- **Switching the window and putting it back on `C-g`, as consult does:** the same pixels, but
  showing a buffer leaves a review's pair, ends isearch, clears the way back, moves docks,
  resizes a terminal and tells a session it was seen; each would need undoing, and an agent
  would see the window change while the person only looked.
- **A temporary buffer for a recent file's preview, as consult's:** it would read the file into
  a buffer an agent sees and start what an open starts.
- **Keeping ADR 0088's split:** steady, but not what the author uses.
