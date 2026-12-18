# 0280. Layout undo for each space

- Status: Accepted (the author, 2026-12-12, through the orchestrator: the recommended answer
  on each question, step 1's public items and the amendment of ADR 0112)
- Date: 2026-12-12

## Context

An accidental `C-x 1`, `C-x 0` or `q` loses a layout the person built by hand. oso cannot get it
back: `open-questions.md` ("After window splits") lists "undoing a change of layout, as Emacs's
`winner-mode`", and [ADR 0112](0112-window-splits.md) left it for later. The author chose it on
2026-12-12 from a survey of another Emacs-like editor.

### What oso has today

From the code at `245dce027`.

- **One tree a frame** ([ADR 0112](0112-window-splits.md)): `Splits` holds window ids, runs and
  weights, and pairs (ADR 0122) as one child. `Editor` keeps the windows. `WindowId` is never
  reused within a session.
- **One tree a space** ([ADR 0121](0121-agent-sessions-and-spaces.md)): each space keeps a
  `WindowTree` (`crates/oso-core/src/editor/sessions/trees.rs`): its `Splits`, its windows with
  their cursors, views and places, its selection order and its pairs.
  `Editor::swap_window_tree` swaps it whole with the frame's. Spaces off (ADR 0194) is one more
  tree.
- **Trees kept behind the frame's** (`crates/oso/src/sessions/spaces/kept.rs`): `space-zoom`
  keeps the tree from before it, and the review layout (ADR 0160) keeps the tree from before it
  and names its own windows by id. They nest.
- **Outside the tree:** the side window (ADR 0121), docked windows (ADR 0170), the browser area
  of each space (ADR 0234, ADR 0253), buffer floats (ADR 0193), the floating terminal (ADR 0202),
  prompts and completion.
- **Records that name windows by id:** ADR 0245's quit-restore record (on the `Window`, with the
  id of the window selected when it was made), the review layout's slot and ask window, and the
  floating terminal's window below the frame (`terminals.float_window`, `app/terminals/float.rs`).
- **Restarts and quits:** `oso dev`'s handoff carries only the tree in the frame, with new window
  ids (ADR 0121, ADR 0245). A quit forgets every layout (ADR 0253).

### What Emacs does

From Emacs 32's `winner.el`, as its doc strings and compiled code read; no code is copied.

- `winner-mode` keeps a ring of window configurations **for each frame**, at most
  `winner-ring-size` (200).
- A configuration is saved after a command that changed the frame's windows: their shape, sizes
  and buffers. Nothing is saved while the minibuffer is active.
- `winner-undo` (`C-c <left>`) steps back through the ring, one configuration a key, and says
  "Winner undo (N / M)". It skips a configuration that looks like the one shown. At the end it
  says "No further window configuration undo information".
- `winner-redo` (`C-c <right>`) works only straight after `winner-undo`. It puts back the
  configuration from before the run of undos and says "Winner undid undo". After any other
  command it says "Previous command was not a `winner-undo'". The configuration an undo reached
  is then saved like any other, so a later undo can come back to the one before.
- **Points:** a window keeps the point its buffer has now, not the one saved with the
  configuration.
- **Buffers no longer wanted:** windows on `winner-boring-buffers` (by default `*Completions*`)
  are deleted after a restore. As far as the compiled code reads, windows whose buffer was killed
  are dealt with the same way, and a configuration that leaves nothing to show is skipped.
- `winner-dont-bind-my-keys` drops the two keys. With `repeat-mode`, `<left>` and `<right>` alone
  repeat them.
- Its doc string warns that it does not know about tab switching, and may put one tab's old
  configuration into another tab; `tab-bar-history-mode` keeps a history for each tab instead.
  oso's spaces are its tabs, so the history must be per space from the start.

### Another editor

romacs (<https://github.com/romacs-org/romacs>, GPL; read for ideas only) saves a window
configuration with each window's buffer, positions and sizes. When it restores one, it brings
back the window objects that were deleted rather than making new ones, so anything that named
those windows is valid again. This ADR takes that idea: a window comes back under its old id.

## Decision

The author chose the recommended answer, (a), on each question under [Questions](#questions) on
2026-12-12, through the orchestrator, and approved step 1's public items and the amendment of
ADR 0112's rule on ids. Each point marked (question N) is one of those answers.

### A history for each tree, so for each space

- **The history belongs to the tree in the frame.** `Editor` keeps it next to `splits`, and
  `WindowTree` carries it. `Editor::swap_window_tree` swaps it with the tree. So each space has
  its own, spaces off has its own, and a space switch never mixes them, which is what Emacs's
  warning about tabs asks for.
- **A new tree starts with one entry,** its first layout: a space entered the first time
  (`window_tree_showing`), a zoom's tree (`lone_window_tree`), the review layout's.
- **A zoom and the review layout have their own** (question 7). Inside them, undo steps through
  their changes only. `space-zoom` back out, or `review-quit`, puts back the tree from before
  with its own history, and the zoom's or layout's history is dropped with its tree. A zoom and
  the review layout are not entries in the history they replace: each has its own way back.

### What counts as a change (question 1)

- **The layout is:** the tree's shape and weights, its pairs, which window is in each leaf (by
  id), the buffer each window shows, and the selected window.
- **A change is a difference in any of these but the selected window.** Splits, deletes
  (`C-x 0`, `C-x 1`, `q` deleting a window, ADR 0245), resizes and `balance-windows`, swaps
  (ADR 0235), a window showing another buffer (`C-x b`, `previous-buffer`, a file visit, a
  display, ADR 0245's `q`). `C-x o` alone is no change, as in Emacs.
- **Not a change:** a frame resize (weights stay), cursors and scroll, anything outside the tree
  (the side window, docks, the browser area and its splits, floats, prompts), and a whole-tree
  swap (space switch, `spaces-mode`, zoom, review layout).
- **When it is recorded:** `Editor::end_command` adds the layout when it differs from the
  newest entry. `Editor::begin_command` does the same first, so that a change made between
  commands (a session's show, an agent's `open`, a worker's event) is its own entry and not
  merged into the next command's. Nothing is recorded while a prompt is open, so the tangle
  pop-up (ADR 0228), which puts the tree back exactly, leaves no entry.
- **The check is cheap:** every tree change and every show bumps a layout stamp. The commands
  compare stamps and build an entry only when the stamp moved, in O(windows). Typing does
  nothing.
- Changes an agent makes are recorded as a person's are, as in ADR 0245.

### How deep (question 2)

- **200 entries a tree,** Emacs's `winner-ring-size`. The oldest falls off first.
- An entry is the `Splits` (cloned), the pairs, and a window id and buffer id for each leaf: well
  under a kilobyte for a frame of a few windows.
- **Windows that may come back** (below) are kept once each, by id, while an entry names them,
  without their wrap (a `Window` clone drops it, ADR 0112). The last entry naming one dropping
  off drops it.

### Undo and redo (question 3)

- **`winner-undo`** steps one entry back from where the run of undos stands, skipping an entry
  whose layout is the one shown. It says "Winner undo (N / M)", and at the oldest "No further
  window configuration undo information". The layout shown when the run began is kept, so the
  run can be cancelled.
- **`winner-redo`** right after `winner-undo` puts back the layout from before the run and says
  "Winner undid undo". After any other command it says "Previous command was not a
  `winner-undo'" and does nothing.
- **A run ends** at the first other command. The layout it reached is then recorded as any
  change is, so a later undo goes back past it to the layout before the run.

### What a restore does

- **Windows come back under their old ids** (question 4). A window still in the frame moves to
  its leaf. A deleted window still kept comes back as it was when deleted: cursors, scroll,
  places, way back, and ADR 0245's record. So `q` in a window that came back still deletes it,
  and the review's slot and ask window are found again by their ids.
- **A window still there keeps its cursors and scroll** (question 6), as Emacs keeps points. A
  window whose buffer the restore changes shows that buffer where its places say (ADR 0088), as
  `previous-buffer` would; that show forgets its ADR 0245 record, as any show of another buffer
  does.
- **A window whose buffer was killed is left out** (question 5): its leaf goes as `C-x 0` would
  remove it. An entry that would keep no window is skipped, and the undo goes on to the one
  before. Pages closed in the browser are killed buffers here.
- **The selection** goes to the entry's selected window, unless the side window, a docked window
  or one of the browser area's is selected: it stays, as in a tree swap.
- **Then, as a tree swap settles a tree** (`swap_window_tree`): views settled, cursors clipped to
  the text as it is, a transcript at its end stays at its end (ADR 0165), docks go with the
  window that shows their host (ADR 0170), pairs kept, the frame laid out, the gutter fitted,
  secrets noted as shown (ADR 0112). The selected window's buffer rises (ADR 0171).
- **Refused** inside a prompt with "Not in the minibuffer", as every window command is. A float
  that shows (ADR 0193, ADR 0202) hides first, as any other key of oso's hides it.

### Each area

- **The side window, docked windows, the browser area, buffer floats and the floating terminal's
  float:** outside the tree, never recorded, never touched by a restore.
- **A page in a tiled window** (ADR 0206): its buffer is recorded like any other. A restore shows
  it again, loading it if its view was discarded, as a switch to it would. A page leaves `C-c`
  to oso (`dispatch/page.rs`), so the keys work over a page.
- **A terminal:** its buffer is recorded like any other. In semi-char mode oso keeps the `C-c`
  prefix (`terminal/route.rs`), so the keys work there; in char mode they go to the program, as
  every key does.
- **The floating terminal's window below the frame** (``C-M-` ``, `split_frame_below`) is a tree
  change and is recorded. An undo that removes it is handled as `C-x 0` is today:
  `forget_float_window` (`app/terminals/float.rs`) forgets a window that is gone or shows
  another buffer. A redo that brings it back gives an ordinary window, which the toggle no
  longer deletes; it is not made the float's window again.
- **The review layout:** its own history (above). Its slot and ask window are named by id and
  already checked for being in the tree, so an undo that removes one and a redo that brings it
  back need nothing new.
- **Pairs** (ADR 0122) are part of the layout and come back as pairs.

### Restarts and quits (question 8)

- **Neither carries the history.** A restart gives the windows new ids, so entries naming the old
  ones mean nothing, and a quit forgets every layout (ADR 0253). The tree a restart hands over
  starts with one entry. No file is written, and `carry::STATE_VERSION` is unchanged.

### Commands, keys and reach

| Keys | Command | What it does |
|---|---|---|
| `C-c <left>` | `winner-undo` | steps the tree's layout back one change |
| `C-c <right>` | `winner-redo` | right after `winner-undo`, puts back the layout from before the run |

- **Emacs's names and keys** (question 9), bound globally in `bindings/windows.rs`. Nothing in
  `crates/oso/src/bindings/` binds `C-c <left>` or `C-c <right>` today, in any keymap; the bare
  `<left>` and `<right>` of the sessions list, images and the Windows menu are other keys. A
  configuration can unbind them as `winner-dont-bind-my-keys` does ([ADR 0108](0108-the-user-configuration-file.md)).
- **`<left>` and `<right>` alone do not repeat** until `repeat-mode` is decided
  (`open-questions.md`); `winner-repeat-map` is then the model.
- **Reach `Look`** (question 10), as every window command (ADR 0112): neither edits text or a
  file, and a person can undo either with keys. A restore that brings a secret buffer into view
  makes the channel withhold more, not less.

### Where it lives

- **`oso-core`:**
  - `editor/windows/winner.rs` (private, new): the history, the entries, the kept windows, the
    stamp check, and the restore. `editor/windows.rs` is at 588 of 600 lines, so it gains only
    the `mod` line and the stamp bumps.
  - `editor/sessions/trees.rs`: `WindowTree` carries a history; `swap_window_tree` swaps it; new
    trees start one.
  - `editor/messages.rs`: `begin_command` and `end_command` record.
  - An entry's `Debug` names no buffer and no position, as `WindowTree`'s does (ADR 0063).
- **Public items** (approved): `Editor::winner_undo(&mut self) -> Result<(usize, usize),
  NoLayout>` (the step and the count, for the message) and `Editor::winner_redo(&mut self) ->
  Result<(), NoLayout>`, with `NoLayout` saying which message to give. No new public module or
  trait.
- **`oso`:** `commands/windows.rs` (the two commands, which know whether the command before was
  `winner-undo`) and `bindings/windows.rs`. The floating terminal needs nothing new.

## Changes to accepted ADRs

- [ADR 0112](0112-window-splits.md), "layout undo as Emacs's `winner-mode` … left for later and
  recorded in `open-questions.md`": decided here.
- [ADR 0112](0112-window-splits.md), "**Windows have ids.** `WindowId` is never reused within a
  session, so a deleted window cannot be mistaken for another": still never given to another
  window. A deleted window can come back under its own id through `winner-undo` or
  `winner-redo`, with what it held when deleted (question 4).
- [ADR 0121](0121-agent-sessions-and-spaces.md), a window tree per space: each tree also carries
  its layout history, swapped with it. "`oso dev`'s handoff hands over only the tree in the
  frame": and none of the histories.
- [ADR 0245](0245-q-deletes-a-window-made-for-display.md): a window that comes back keeps its
  record, as a tree swap keeps it. A restore that shows another buffer in a window is a show,
  and forgets the record.

## Consequences

- An accidental `C-x 1` or `q` costs one `C-c <left>`, in the space where it happened, and never
  touches another space's layout.
- Memory: up to 200 small entries per tree, and the deleted windows they name. Many spaces with
  long histories hold a few hundred kilobytes at most; to be measured in step 1.
- A deleted window lives on while the history names it, so whatever it holds (places, a
  buffer's positions) is kept that long. It holds no text.
- `open-questions.md` loses "undoing a change of layout" once this is accepted.
- `docs/user/daily-use.md` gains the two keys next to the window commands.

### Steps, as pull requests

1. **`oso-core`: the history and the restore.** `editor/windows/winner.rs`, the field on `Editor`
   and `WindowTree`, recording in `begin_command` and `end_command`, `winner_undo` and
   `winner_redo`, windows kept for coming back. Tests on the window tree: each kind of change
   recorded once, a `C-x o` not; undo after `C-x 1` brings the windows back with their ids,
   cursors and ADR 0245 records; a killed buffer's window left out, and an entry with none left
   skipped; redo only straight after undo; a run's end recorded; a space switch keeps each
   space's history apart; a zoom and the review layout have their own; nothing recorded under a
   prompt; 200 entries, the oldest dropped with the windows only it named; the stamp means a
   command that changes nothing builds no entry.
   - **Gates:** public API (`guardrails/public-api/oso-core.txt`, a protected file; `just
     public-api`); the amendment of ADR 0112's rule on ids. No file writing, process, channel
     or carry change.
2. **`oso`: commands and keys.** `winner-undo` and `winner-redo` with doc strings, `Reach::Look`,
   `C-c <left>` and `C-c <right>`, the user doc and
   `open-questions.md`. Command scenario tests: the keys in a file buffer, over a page and in a
   terminal in semi-char mode; a float hides first; refused in a prompt; the messages. The
   `verify-in-app` skill: `C-x 3`, `C-x 2`, `C-x 1`, `C-c <left>` gives the three windows back.
   - **Gates:** none of REVIEW.md's if the command tests suffice. An e2e flow
     (`crates/oso/tests/e2e/`) would be a protected file; none is planned, as no seam of the
     input path, the renderer, file opening or the restart changes.
3. **Later, not in this ADR:** `<left>` and `<right>` repeating once `repeat-mode` is decided;
   `u` and `r` in the Windows menu if the author wants them (question 9).

## Step 1, as built

Built 2026-12-12, uncommitted at the time of writing.

- **`editor/windows/winner.rs`** holds `Layouts` (the entries, the kept windows and the run)
  and the `Editor` side: recording, `winner_undo`, `winner_redo` and the restore.
  `editor/windows/winner_tests.rs` has the tests.
- **No stamp.** `begin_command` and `end_command` compare the tree (`Splits::same_tree`, which
  leaves out the gutter it counts) and each leaf's buffer with the newest entry. That compare
  allocates nothing and is O(windows), and no path can forget to bump a stamp.
- **The window selected** at the start of a command is written into the newest entry when the
  layout has not changed, so an undo selects the window that was selected when the change
  began, as Emacs does.
- **The layout a run reached** is taken as the next command begins. If that command is no
  undo, the reached layout is recorded before the command's own.
- **Kept windows** are kept by value, through `Editor::drop_window`, without their wrap
  (`Window::drop_wrap`). `Window` is not `Clone` outside tests, so nothing is copied.
- **An entry that reduces to the layout shown** once the windows on killed buffers are left out
  is skipped, like an entry that would keep no window.
- **Pairs:** `Splits::pairs` is no longer test-only, and it skips a malformed pair instead of
  panicking. A pair in an entry whose two windows are no longer paired comes back as two
  windows of their own (`Splits::break_pair`). A pair the restored layout no longer holds is
  forgotten.
- **Removing windows on killed buffers** works in the cells the frame shows now, as
  `Splits::remove` expects: the entry's tree laid out on a copy of the frame
  (`frame::layout_into`), beside its side window and browser area and as cards while they are
  on, so the window goes as `C-x 0` takes it out. *Amended (the author, 2026-12-18, restored
  weights):* the tree was laid out over the whole frame, without the side window, the browser
  area or cards, and a window that came back beside them could be a cell off from where `C-x 0`
  leaves it. Docked windows are not laid out on the copy, and need not be: they take their
  rows inside their host's outer cells (ADR 0170), which are what the weights read.
- `WindowTree` keeps its `Layouts` boxed, so that `swap_window_tree`'s `Result` stays small
  (clippy's `result_large_err`). Tree swaps settle the outgoing tree's layouts first.
  `settle_buffer` and `settle_view` are now `pub(in crate::editor)`, for the restore.
- **Public API:** exactly the approved items: `NoLayout` (`NoFurther`, `NotAfterUndo`,
  `Prompt`), `Editor::winner_undo` and `Editor::winner_redo`.

## Step 2, as built

Built 2026-12-12.

- **`winner-undo` and `winner-redo`** are in `commands/windows.rs`, with `Reach::Look`. They
  refuse in a prompt with "Not in the minibuffer". On success they say "Winner undo (N / M)" and
  "Winner undid undo", and each failure says the message `NoLayout` gives.
- **The keys are in two keymaps.** `C-c <left>` and `C-c <right>` are global
  (`bindings/windows.rs`), and they are also bound in the terminal's keymap
  (`bindings/terminal.rs`, `TERMINAL`), which a session's terminal shares.
  - The global binding alone did not reach a terminal. In semi-char mode, a `C-c` key that the
    terminal's keymap does not bind goes to the program (ADR 0120), so "In semi-char mode oso
    keeps the `C-c` prefix" above was not enough.
  - With the rows, the keys work there, as Emacs's `winner-mode` keys work over a terminal's
    `C-c`. `C-q C-c <left>` still sends them to the program.
- **Over a page**, `C-c` is already oso's, so the global binding reaches it. A buffer float that
  shows hides first, and the undo acts beneath it.
- **Tests:**
  - the commands through the registry (`commands/windows/tests.rs`);
  - the keys through the dispatcher in a file's buffer, in a terminal, over a page and under a
    float (`dispatch/winner_tests.rs`; the page and float tests only with the `browser` feature).
- **Docs:** `docs/user/daily-use.md` gains a paragraph, and `open-questions.md` drops the item.

## Alternatives considered

- **One history for the frame,** as Emacs's per-frame ring. A space switch would put another
  space's old layout into this one, the problem Emacs's doc string warns of for tabs.
- **New ids for windows that come back.** Simpler, but ADR 0245's records and the review's slot
  would name windows that are gone, and `q` in a window brought
  back would not delete it.
- **Record whole `WindowTree`s,** every window's cursors and scroll in each entry. Heavier, and
  it would move cursors back, which Emacs does not do.
- **Keep the history across quits** in a file. It would need the file-writing gate, and the ids
  it names do not exist after a start. A quit forgets layouts today (ADR 0253).
- **Make zoom and the review layout entries of the space's history.** They already keep the tree
  before them; two ways back to one tree would fight over it (`kept.rs`).

## Questions

The author chose (a) on each, 2026-12-12.

1. **What counts as a change:**
   - (a) the shape, the sizes, which window is where and the buffer each shows, as Emacs
     records (recommended);
   - (b) the shape and sizes only: `C-x b` and file visits record nothing, so the history holds
     only splits, deletes and resizes, and `previous-buffer` covers the rest.
2. **How deep:**
   - (a) 200 entries a tree, Emacs's default (recommended);
   - (b) 50, smaller with many spaces;
   - (c) a `[windows]` setting in the configuration, 200 by default.
3. **Redo:**
   - (a) Emacs's: `C-c <right>` only straight after undos, back to the layout before the run
     (recommended);
   - (b) a step-by-step redo: each `C-c <right>` goes one entry forward while the run lasts.
4. **A deleted window that a restore brings back:**
   - (a) comes back under its old id, with what it held, so ADR 0245's records and the review's
     ids hold again; amends ADR 0112's rule on ids (recommended);
   - (b) is a new window with a new id, starting as a split's new window does.
5. **A window whose buffer was killed since the entry:**
   - (a) left out, and an entry with no window left skipped, as Emacs (recommended);
   - (b) shows what a kill would have shown, as a space switch settles a tree.
6. **Cursors and scroll of a window still in the frame:**
   - (a) stay where they are now, as Emacs keeps points (recommended);
   - (b) go back to where they were at the entry.
7. **Inside a zoom and the review layout:**
   - (a) each has its own history, dropped with its tree (recommended);
   - (b) `winner-undo` refuses there; zoom out or `review-quit` first.
8. **Restarts:**
   - (a) no history is carried, by a restart or a quit (recommended);
   - (b) `oso dev`'s handoff carries the front tree's history, mapping old ids to new: a
     `carry::STATE_VERSION` bump and the restart handoff's e2e flows.
9. **Keys:**
   - (a) `C-c <left>` and `C-c <right>`, Emacs's, and nothing else now (recommended);
   - (b) also `u` and `r` in the Windows menu;
   - (c) no default keys; the configuration binds them. The author's Emacs configuration was not
     read for this draft; if it binds winner elsewhere, those keys instead.
10. **Reach:**
    - (a) `Look`, as every window command (recommended);
    - (b) `Person`: an agent cannot undo the person's layout.
