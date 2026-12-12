# 0247. Help in another window, which `q` closes

- Status: Accepted, amended by 0290
- Date: 2026-12-07

## Context

`*Help*` (`describe-key`, `C-h k`) and `*Lossage*` (`view-lossage`, `C-h l`) take the selected
window ([ADR 0150](0150-view-lossage-and-describe-key.md)). They are read-only `Fundamental`
buffers, so `q` refuses there, and the person leaves them with `C-x b` or `M-,`. Emacs shows
help in another window, through `display-buffer`, and `q` in help-mode closes it.
[ADR 0245](0245-q-deletes-a-window-made-for-display.md) gave oso the record that lets `q` delete
a window made to show a buffer, and listed help as its follow-up (its question 6).

### What Emacs does

Probed with `emacs -Q --batch`, Emacs 32.0.50, in a scratch home; the author's init file was not
read. The author's settings come from the orchestrator, who read it:

- `display-buffer-base-action` reuses a window that shows the buffer, a window whose buffer is
  in a listed mode, or a window that showed the buffer before
  (`display-buffer-reuse-window`, `display-buffer-reuse-mode-window`,
  `display-buffer-in-previous-window`). The mode list is `compilation-mode`, `org-mode`,
  `helpful-mode` and `help-mode`.
- `split-width-threshold` is 160 and `split-height-threshold` nil. So
  `split-window-sensibly` splits a window at its right when it is at least 160 columns wide,
  never below by size, and below a frame's only window whatever its size.
- helpful remaps `describe-function`, `describe-command`, `describe-variable` and
  `describe-key` to its own commands, which show their buffer with `pop-to-buffer`: the help
  window is selected. `C-h l` stays `view-lossage` in help-mode, and `help-window-select` is not
  set, so its window is not selected.

What the probes showed, under `-Q` and with the author's base action:

| Case | `emacs -Q` | The author's base action |
|---|---|---|
| One wide window | split at its right; `q` deletes it | the same |
| One narrow window | split below; `q` deletes it | the same |
| Help shown again while shown | the same window (`same`) | the same |
| Two windows too small to split | the other one is reused; `q` shows its buffer again | the same |
| One window on an Org buffer, selected | split below | help takes it in place; `q` shows the Org buffer again |
| An Org window and another, room to split | the selected window is split | the Org window is reused, no split |
| A text window and another, room to split | split | split: text-mode is not listed |
| `C-h l` | in a split, not selected | the same |

## Decision

1. **`Editor::display_buffer(buffer, reuse, select)`** shows a buffer as the author's
   `display-buffer` would, in the first of:
   1. a window that shows it, the selected one first;
   2. a window whose buffer `reuse` accepts, the selected one included, the last of them in
      `C-x o`'s order from the selected one, as `display-buffer-reuse-mode-window` takes the
      last it found;
   3. a window that showed it before, not the selected one unless no other did;
   4. a new window split off the largest window, or else the one used least recently, at its
      right if it is at least 160 columns wide, or below it if it is the tree's only window;
   5. the window used least recently that is not selected.

   Each records the display as ADR 0245 does: a split as made, any other as reused. So `q`
   deletes a window split off for the buffer and gives a reused window its buffer back. The
   window is selected if `select`; else the selection stays. The windows it takes are those the
   tangle pop-up takes ([ADR 0228](0228-org-mode-showing-org-files-and-tangling.md), step 6): in the tree, in no pair, neither
   the side window nor docked, with cells.
2. **Which buffers (Q1 (a)):** `*Help*` and `*Lossage*`. The later `describe-*`, `apropos` and
   `where-is` follow when they come. `*Git keys*` stays as it is.
3. **Selected or not (Q2), per command, as the author's Emacs:** `describe-key` selects
   `*Help*`, as helpful's `pop-to-buffer` does; `view-lossage` does not select `*Lossage*`, and
   puts its cursor after the newest key in that window.
4. **The mode list (Q4 (a)):** a window on a help buffer or an Org buffer is reused, the
   selected one too. oso has no compilation buffer yet; one joins the list when it comes.
5. **The split (Q5):** at the right from 160 columns; below only a lone window; otherwise a
   window is reused.
6. **`Mode::Help`** for both buffers, named "Help", with help-mode's keys (Q6 (a)): `q`
   `quit-window`, `SPC` and `DEL` scroll, `<` and `>` go to the start and the end.
7. **`C-h e` (Q3 (a))** keeps its in-place toggle of `*Messages*`
   ([ADR 0063](0063-modeline-echo-area-and-internal-buffers.md)).

### What stays

- `describe-key` still refuses where secrets may be, and `*Lossage*` stays withheld from the
  agent channel (ADR 0150). Both commands stay `Reach::Person`.
- Help's keys only quit and move, so a help buffer does not count as one with keys of its own
  for the agent channel, as a picture's and a PDF's do not.
- When no window may show help (a frame with no cells), it shows in the selected window, as
  before.

### Where oso does not follow Emacs

- **`S-SPC`:** oso's key notation names no `S-SPC`, so only `DEL` scrolls back.
- **Frames and tabs:** oso has one frame, so `display-buffer`'s frame steps have nothing to act
  on.
- **Dedicated windows** do not exist in oso; a docked window, the side window and a review pair
  are left alone instead, as in ADR 0245.
- **A selected window that showed the buffer before** is taken in step 3 only when no other
  window did. Emacs does the same unless an `inhibit-same-window` entry says otherwise; oso has
  no such entries.

## Changes to accepted ADRs

- [ADR 0150](0150-view-lossage-and-describe-key.md), "`*Help*` and `*Lossage*` take the
  selected window, as `*Messages*` does. The person leaves them with `C-x b`": they show in
  another window as decided above, and `q` leaves them. `*Help*` is selected; `*Lossage*` is
  not. Their mode is `Help`, not `Fundamental`.

## Where it lives

- **`oso-core`:**
  - `editor/windows/display.rs` (private module): `Editor::display_buffer` and its steps.
  - `editor/windows/pop_up/places.rs`: the threshold of 160 columns, the windows the tangle
    pop-up takes and the largest window are shared with it.
  - `buffer/mode.rs`: `Mode::Help`.
- **Public items** (approved in principle):
  - `Editor::display_buffer(&mut self, buffer: BufferId, reuse: impl Fn(&Editor, &Window) ->
    bool, select: bool) -> Result<WindowId, TooSmall>`;
  - `Mode::Help`.
- **`oso`:**
  - `commands/help.rs`: `show_internal` makes a `Help` buffer and shows it through
    `display_buffer`, with the mode list as `reuse`, and returns the window.
  - `dispatch/describe.rs` selects it; `dispatch/lossage.rs` does not, and sets the cursor in
    `*Lossage*`'s window.
  - `bindings/help.rs`: `HELP_MODE`, help-mode's keys; `dispatch/keymaps/modes.rs` reads them
    for `Mode::Help`.

## Consequences

- `C-h k` then a key shows `*Help*` beside the selected window, selected; `q` deletes the window
  and selects the one before. `C-h l` shows `*Lossage*` beside, and the person keeps typing
  where they were.
- From an Org buffer, help comes in place of it, and `q` shows it again, as in the author's
  Emacs.
- Help shown again stays in its window, so `C-h k` twice makes one window, not two.
- The next help commands, and `C-x 4` when it comes, have a display to call.

## Follow-ups

- `C-h e` in another window, not selected, as Emacs's `view-echo-area-messages`, if the author
  wants it (Q3 (b)).
- `*Git keys*` through the display, if wanted.
- `describe-function`, `describe-variable`, `describe-mode`, `where-is` and `apropos`, each
  shown through it. `describe-mode` came with ADR 0284; `describe-function`, `where-is` and
  `apropos-command` with [ADR 0290](0290-describe-function-where-is-and-apropos-command.md).
- A compilation-like buffer in the mode list when oso has one.

## Alternatives considered

- **`other_or_split_below` as it is:** it never splits at the right and never reuses an Org
  window or the selected one, so help would land where the author's Emacs does not put it.
- **Always below, as a pop-up:** simpler, but on a wide frame Emacs splits at the right, and
  the author reads help beside the code.
- **One `select` for both commands:** Emacs differs between helpful's commands and help-mode's;
  following each keeps the author's habit.
