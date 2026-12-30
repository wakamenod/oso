# 0235. Swapping windows

- Status: Accepted, amended 2026-12-30 (from a docked window, the session it is docked in is swapped)
- Date: 2026-12-06

## Context

[ADR 0112](0112-window-splits.md) gave oso Emacs's window commands, `windmove-left` and the others
among them, with no default keys: a configuration binds them
([ADR 0108](0108-the-user-configuration-file.md)). The author asked on 2026-12-06 for Emacs's
`windmove-swap-states-left`, `-right`, `-up` and `-down` too, which swap the selected window with
the one in that direction, to bind them on `S-s-h`, `S-s-j`, `S-s-k` and `S-s-l`.

What Emacs does, from `emacs -Q --batch` (Emacs 32.0.50) on synthetic buffers:

- `window-swap-states` swaps the whole state of the two windows: buffer, point, window-start,
  horizontal scroll, previous and next buffers, and the dedicated flag. Their sizes stay, as
  its SIZE argument is nil.
- The selection follows the buffer: the window the selected buffer goes to is selected.
- With no window that way it says "No window right from selected window", as `windmove-right`
  does. From the minibuffer it says "Can't swap window with the minibuffer".

Some of oso's windows are not the tree's: the Spaces side window
([ADR 0121](0121-agent-sessions-and-spaces.md)), docked windows
([ADR 0170](0170-docked-windows-under-a-sessions-transcript.md)) and the browser area's
([ADR 0234](0234-a-browser-area-at-the-frames-right.md)). A review's paired panes
([ADR 0122](0122-agent-review.md)) are a run of the tree that scrolls as one.

## Decision

- **Four commands, `windmove-swap-states-left`, `-right`, `-up` and `-down`,** `Reach::Look` as
  the other window commands are. They have **no default keys**, as `windmove-*` have none; the
  author binds `S-s-h`, `S-s-j`, `S-s-k` and `S-s-l` (Shift and Option on macOS, which oso reads as
  `s-H` and the others) in their configuration's `[keys.global]`.
- **The window that way is the one `windmove-*` would select:** the one that touches the selected
  window on that side at the row or column of its primary cursor.
- **The two windows trade places in the tree.** `Editor::windmove_swap_states` swaps their ids in
  the tree's leaves (`Splits::swap`), every run and weight kept, and lays the frame out again.
  Each window keeps everything it holds: buffer, cursors, scroll, places and way back (Emacs's
  previous buffers), jumps. So what the person sees is what Emacs shows: the states swap, the
  places keep their sizes, and the selected window stays selected, so the selection goes with
  its buffer. A session's docks follow the window that shows their host, as they always do.
- **Refused with "No window <side> from selected window",** Emacs's text, when there is no
  window that way, and when either window is the side window, a docked window, one of the browser
  area's, or one of a pair, its own pair's other window included. Nothing changes.
  - Amended 2026-12-07 ([ADR 0234](0234-a-browser-area-at-the-frames-right.md), "Amendment
    (2026-12-07)"): two of the browser area's windows trade places in the area; a window of the
    area and one of the tree still never do.
  - Amended 2026-12-30 (the author; [ADR 0308](0308-the-composer-floats-over-the-transcript.md), "The
    session as one window, as amended"): from a session's composer, or anything else docked in its
    conversation, the whole session trades places with the window beside it, and point stays where it
    was. A docked window by itself still never trades places.
- **Inside a prompt** the commands say "Can't swap window with the minibuffer", as Emacs's do.
- **Public API:** `Editor::windmove_swap_states(&mut self, Side) -> Result<(), NoWindow>`, the
  refusal being ADR 0112's `NoWindow`. No new public module.

## Changes to accepted ADRs

- **ADR 0112, the table of commands,** gains a row: none, `windmove-swap-states-left`, `-right`,
  `-up`, `-down`, swap the selected window with the one in that direction.
- **ADR 0112, "`Editor`'s window methods":** `windmove_swap_states` joins them.

## Consequences

- One more line in `oso-core`'s public API. `Splits::swap` is `pub(crate)`.
- A review's pair cannot be swapped with anything. Swapping its panes would turn the review's
  old and new sides around, and pulling another window into the pair would scroll it with the
  review.

## Alternatives considered

- **Swap the windows' contents and keep their ids where they are,** as Emacs keeps its window
  objects. Rejected: oso keeps more per window than Emacs's window state (wraps made at its
  width, jumps, a dock's host, a session's tail), and the ids of the side window, the docks and
  the browser area's windows mean what those windows are; moving every field across and back is
  more code to keep right than swapping two leaves, for the same thing on screen.
- **Default keys on `S-s-h` and the others.** Rejected by the author: `windmove-*` have none, and
  their configuration binds both.
- **Swap past the windows that cannot be swapped,** as Emacs's `window-in-direction` looks past
  windows with `no-other-window`. Rejected: the author asked for a refusal, as with no window
  there.
