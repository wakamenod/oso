# 0245. `q` deletes a window made to show a buffer

- Status: Accepted, amended by 0280; amended 2026-12-17 (`q` forgets the buffer it leaves, see
  "Amendment (2026-12-17)")
- Date: 2026-12-07

## Context

The author decided on 2026-12-07 that `q` (`quit-window`) should delete a window that was split
off to show a buffer, as Emacs does. Today `Editor::quit_window` never deletes a window
([ADR 0171](0171-one-buffer-order-for-the-editor.md)). It shows the buffer the window showed
before and buries the one it leaves. A window split off by `Editor::other_or_split_below`
starts as a copy of the window it came from, places included
([ADR 0112](0112-window-splits.md), question 5). So `q` there shows the other window's buffer,
and the frame is left with two windows on it. For example, `o` in dired opens a file in a new
window below; `q` in that window leaves two windows on the listing. The PDF outline of ADR
0231 step 5d-1 (`*Outline NAME*`) does the same after `q`, `M-RET` or
`C-c C-q`.

### What Emacs does

From Emacs 32's `window.el`, described here; no code is copied.

- **What `display-buffer` records.** Each time `display-buffer` shows a buffer, it records
  where it put it in a `quit-restore` window parameter. The record has four parts:
  - how the window came: `window` (made by a split), `frame` or `tab` (made with a new frame
    or tab), `other` (a window that showed another buffer, reused), or `same` (a window that
    already showed this buffer);
  - for a reused window, the buffer it showed before, that buffer's start, point, and the
    window's height or width;
  - the window selected at that moment;
  - the buffer shown.

  A window made this way also starts with an empty list of previous buffers.
- **A window that already has a record.** When `display-buffer` reuses such a window for
  another buffer, it keeps the first record and writes a second one,
  `quit-restore-prev`, for the reuse. When it shows the same buffer again, it only changes
  the kind to `same` and updates the selected window.
- **`switch-to-buffer`, `C-x b`, `find-file` and `previous-buffer` record nothing.** These
  do not go through `display-buffer`.
- **What `quit-restore-window` does (`q` is `quit-window`).** It checks these cases in order:
  1. A dedicated window is deleted if it can be.
  2. A window the record says was made for this buffer is deleted. This holds only if all of
     these are true: it still shows that buffer; it has no other live buffer among its
     previous buffers; and it is not the frame's only window (Bug#12764).
  3. If `quit-restore-window-no-switch` is set (default nil, since Emacs 31), the window is
     deleted rather than showing a buffer it never showed.
  4. A reused window whose record (`quit-restore-prev` first, then `quit-restore`) names the
     buffer it shows gets back its previous buffer, with that buffer's start and point. It
     also gets back its old height, when the window is still split the same way. Then that
     record is cleared.
  5. Otherwise it calls `switch-to-prev-buffer`. If there is no buffer to switch to, it
     deletes the window.

  After cases 1–3, and after case 4 when the window was selected, it selects the window the
  record says was selected, if that window still exists. The buffer left is buried (`bury`)
  or, with a prefix (`C-u q`), killed. The option `quit-window-kill-buffer` (Emacs 31) can
  ask for a kill without the prefix, for chosen modes.
- **Killing a buffer.** With `kill-buffer-quit-windows` nil, the default, a kill deletes
  only dedicated windows. Any other window showing the buffer switches to a previous buffer
  and stays. The records that name the killed buffer are dropped. With the option set, a
  kill goes through `quit-restore-window` and may delete the window.
- **What a person does in between:**
  - `C-x o` and resizing leave the record alone. `q` still deletes the window, and then
    selects the window that was selected when the buffer was shown, not the one before
    `q`.
  - `C-x b` in the window changes the buffer, so the record no longer matches. `q` then
    switches buffers. Coming back to the shown buffer does not make the window deletable
    again, because the window now has a previous buffer.
  - `C-x 1` in the window makes it the frame's only window, which is never deleted.
  - `split-window` does not copy the record to the new window.
- **Restarts.** desktop and `window-state-get` do not save `quit-restore`, so a restored
  window is never deleted by `q`.

### Where oso shows a buffer in another window

From the code at `f7a9cbd01`. Code in tests is left out.

- **Through `Editor::other_or_split_below`**
  (`crates/oso-core/src/editor/windows/beside.rs:24`): the next window in `C-x o`'s order,
  or a new one split below.
  - dired `o` and `C-o`: `crates/oso/src/app/dired/visit.rs:37`, `:67`, `:154`
    ([ADR 0134](0134-a-directory-editor.md)).
  - `RET` on a path in a native transcript:
    `crates/oso/src/app/sessions/hosting/native/visit.rs:335`, `:374` (ADR 0198, ADR 0170).
  - The review's jump to the source, outside the review layout: `RET`, `M-RET` and
    `C-u RET`, at `crates/oso/src/app/reviews/visit.rs:327`, `:503` (ADR 0122 Q2/Q3,
    ADR 0160, ADR 0201).
  - A page's text (`t`, `*Page: HOST*`): `crates/oso/src/app/browser/text.rs:259`, through
    `App::other_window` at `crates/oso/src/app/browser/other.rs:73` (ADR 0206).
  - A judge's page (`jejeje-browse-problem`, `jejeje-submit`):
    `crates/oso/src/app/browser/other.rs:147` and `judge_or_other` at `:243` (ADR 0191,
    ADR 0227). It reuses a window that already shows a judge's page. Failing that, it splits
    to the right with `Editor::split_window` (`:263`), or calls `other_or_split_below`.
  - The PDF outline (ADR 0231 step 5d-1, merged after this was drafted):
    `display_outline` and `pdf_window` in `crates/oso/src/app/images/host/pdfs/outline.rs`.
- **Through layouts that keep a record of their own.** `q` there is the feature's own
  command, not `quit-window`.
  - The review layout swaps in a whole tree and puts back the one before on `review-quit`
    (`crates/oso/src/app/reviews/slot.rs:323`, `:425`; ADR 0160). Inside the layout it has
    the slot (`slot/windows.rs:57`, `:181`) and the window below it for `review-ask`
    (`slot/windows.rs:87`, `:113`, `:160`; `slot/below.rs:93`; ADR 0169, ADR 0184).
  - The review's files pane and commits strip: `Splits::split_aside`, closed by `q` in
    the pane (`crates/oso-core/src/editor/reviews/files.rs:156`, `:219`; `commits.rs:185`;
    ADR 0122 step 6b, ADR 0167).
  - The review's old and new panes, a pair (`crates/oso-core/src/editor/pairs.rs:86`;
    ADR 0122 steps 10–11).
  - The floating terminal: `split_frame_below`, closed by the same key
    (`crates/oso/src/app/terminals/float.rs:242`, `:259`; ADR 0202).
  - The tangle question's pop-up: `pop_up_below` and `close_pop_up`, which put the tree back
    exactly (`crates/oso-core/src/editor/windows/pop_up.rs:85`;
    `crates/oso/src/app/org/question.rs:106`, `:149`; ADR 0228 step 6).
- **Outside the tree:**
  - the side window (`*Spaces*`, ADR 0121);
  - docked windows (composer, cards, requests; ADR 0170);
  - the browser area (`place_page`, `crates/oso-core/src/editor/windows/area.rs:196`;
    ADR 0234);
  - buffer floats (ADR 0193).
- **In the selected window:**
  - `*Help*` and `view-lossage` (ADR 0150);
  - `*Messages*` (`C-h e`);
  - emergency copies;
  - every git buffer (ADR 0127);
  - terminals and their copy mode;
  - the LSP rename preview;
  - the sessions' lists;
  - images and PDFs.

  xref, references, `M-g d`, project search and `imenu` are completion floats, not windows.
  `C-x 4` and rules for where a buffer is shown are still open
  (`docs/dev/open-questions.md`, "After window splits").

`quit-window` is `crates/oso/src/commands/buffers.rs:64`, `:173` (`Reach::Person`), over
`Editor::quit_window` (`crates/oso-core/src/editor/walk.rs:63`). `q` is bound to it in:
- dired (`commands/dired.rs:201`);
- the git status, log, discard list, graph, blame, and pull request and issue buffers
  (`commands/vcs.rs:172`, `vcs/commit.rs:129`, `vcs/discard.rs:53`, `vcs/graph.rs:44`,
  `vcs/blame.rs:37`, `vcs/pr.rs:31`, `vcs/pr/issue.rs:23`);
- `*pulls: SPACE*` (`commands/agent_sessions/pulls.rs:27`);
- a conversation (`bindings/agent_sessions.rs:210`);
- images and PDFs (`bindings/images.rs:67`, `:121`).

The PDF outline's `M-RET` and `C-c C-q` also call it (ADR 0231, step 5d-1).

A restart carries each tiled window's buffer, cursors and scroll, the layout and the selected
window (`crates/oso/src/carry/layout.rs`). It does not carry places. It gives the windows new
ids (`crates/oso/src/app/handover/import.rs:356`).

## Decision

The author chose (a) on each of the questions under [Questions](#questions) on 2026-12-07,
through the coordinator, and approved the public items under [Where it lives](#where-it-lives)
and the e2e flows under [Consequences](#consequences). The author's Emacs sets neither
`quit-restore-window-no-switch` nor `kill-buffer-quit-windows`. Its
`display-buffer-base-action` reuses a window, a window of the same mode or the window used
before; `*compilation*` goes to a side window at the bottom, and vterm in a direction. Those
rules for where a buffer goes are not decided here (below, Follow-ups).

### What is recorded

- **A window picked to show a buffer gets a record.** This covers a window picked by
  `Editor::other_or_split_below`, and by the judge's pages' own pick (a split to the right,
  or the reuse of a window that shows a judge's page). It is what Emacs's
  `display-buffer-record-window` records:
  - **made** or **reused**: whether the window was split off for this, or was there already;
  - **before**, for a reused window: the buffer it showed. Where it was in that buffer is
    already in its places (ADR 0088), so nothing more is kept;
  - **selected**: the tree's window selected when it was picked, before any selection the
    pick makes;
  - **shown**: the buffer it was picked for, which is filled in as described next.

  `C-x 2`, `C-x 3`, `C-x b`, `M-,`, a click and every other show record nothing (question 1).
- **The record names its buffer at the window's first show of another buffer.** dired's `o`
  and the review's jump pick the window first and show the buffer after, sometimes through a
  file visit. A record still without a buffer when the person's next command begins is
  settled then. A made window's record names the buffer the window shows at that point,
  because Emacs records a made window even when it shows the buffer it was split from. A
  reused window's record is dropped, because Emacs's `same` with no record before records
  nothing.
- **A window that has a record and is reused gets a second one.** This is Emacs's
  `quit-restore-prev`. The first record stays. For example, dired `o` on `a.c` splits off a
  window, then `o` on `b.c` reuses it: `q` shows `a.c` again, and a second `q` deletes the
  window. A third reuse replaces the second record, as in Emacs. A reuse for the buffer the
  window already shows only updates **selected**.
- **A record is forgotten** in these cases:
  - when the window shows a buffer other than the one its record names, except a show that
    `q` makes from the second record;
  - when the buffer it names is killed.

  This is simpler than Emacs, which keeps the record and checks it at `q` (see "Where oso
  does not follow Emacs", point 2).
- **A split copies no record.** `Window::split_off` leaves it out, as Emacs's `split-window`
  does. A space's kept tree and a zoom keep their windows, records included.

### What `q` does

`Editor::quit_window` checks these in order, in the tree's selected window. From the side
window it acts on the tree's window, as today.

1. **The second record names the buffer shown, and its "before" buffer still exists.** The
   window shows that buffer again, where it was there (its places). The second record is
   dropped, and the window named as selected in it is selected.
2. **The record is "made", names the buffer shown, and the window can be deleted.** The
   window is deleted, as `C-x 0` deletes it. Then the window named as selected is selected.
   A window cannot be deleted when it is the tree's only window, half of a pair (ADR 0122),
   or in a pair that fills the frame or lies beneath a prompt.
3. **The record is "reused", names the buffer shown, and its "before" buffer still
   exists.** As in 1, with the first record.
4. **Anything else.** As today (ADR 0171): the buffer the window showed before, from its
   places, else the most recent other buffer a person goes to. The selection stays.

In every case the buffer left is buried, as ADR 0171 has it. With `C-u` (question 2), it is
killed instead, by `C-x k`'s rules. A buffer with unsaved text or a running program is asked
about, and an internal one or a session's composer is kept. Either way, the window is dealt
with first, as Emacs's `quit-window` does.

**Which window is selected after 1–3** (question 3): the one the record names, if it still
exists, has cells and is not the side window. ADR 0121 lets only a click, `windmove` or the
side window's own command select the side window. A docked window and the browser area's
windows can be selected again. Otherwise the selection is what `delete_window` leaves after
2, and the quit window stays selected after 1 and 3.

**The order of the buffers** (ADR 0171) changes as follows:
- the buffer `q` puts back in a window does not rise, as today;
- the buffer left is buried, as today;
- selecting the recorded window raises its buffer, as any selection does, because Emacs's
  `window--quit-restore-select-window` selects it with a record.

**Kills do not delete windows** (question 4). With Emacs's default, a kill shows another
buffer in each window and drops the records that name the killed buffer. oso already shows
another buffer (ADR 0171) and now also forgets the record.

**`quit-restore-window-no-switch`** is not adopted (question 5). Emacs's default is nil.

### Each area

- **dired `o` and `C-o`, a transcript's path, the review's jump outside its layout, a page's
  text, judges' pages:** recorded. `q` deletes the window they split off, or puts back the
  window they reused. A page buffer gives its keys to the page, so only `M-x quit-window`
  reaches it there.
- **The PDF outline (ADR 0231 step 5d-1):**
  - when it is shown through `other_or_split_below`, it is recorded;
  - `q` (pdf-tools' `quit-window`) and `M-RET` (`pdf-outline-follow-link-and-quit`) quit
    as above;
  - `C-c C-q` (`pdf-outline-quit-and-kill`) is `quit-window` with a kill, as pdf-tools
    calls it.

  5d-1 merged first, so this change takes it up: `C-c C-q` quits, then kills the outline
  buffer the key was typed in.
- **The review layout, its slot and the window below it, its files pane, commits strip and
  panes, the floating terminal, the tangle pop-up:** no record. Each keeps its own way of
  closing (ADR 0122, ADR 0160, ADR 0167, ADR 0202, ADR 0228). Each of them already puts the
  tree back more exactly than a record would.
- **The side window, docked windows, the browser area and buffer floats:** no record. They
  keep their own rules for closing (ADR 0121, ADR 0170, ADR 0234, ADR 0193). The side
  window and an area window are never deleted by `q`.
- **Windows an agent's command opened:** recorded as a person's are, with the tree's
  selected window as **selected**. `quit-window` stays `Reach::Person`, so only a person
  deletes a window this way. An agent's selection that is put back (ADR 0120, ADR 0121)
  changes no record.
- **A restart** carries no record, as Emacs's desktop carries none. The new windows have new
  ids and no places. After a restart `q` acts as in 4.

### Where oso does not follow Emacs

1. **A reused window's height is not put back.** oso's displays never resize a window they
   reuse. The tangle pop-up, the only one that evens windows, puts back its own sizes.
2. **The record is forgotten at the first show of another buffer.** Emacs keeps it, and at
   `q` checks that the window shows the same buffer and has no other previous buffer. For a
   made window the result is the same. For a reused window, Emacs still puts back its buffer
   after `C-x b` away and back, and oso does not. The gain is that no record can name a
   buffer that is long gone.
3. **A made window keeps the places it was split with** (ADR 0112, question 5). Emacs gives
   a window made by `display-buffer` no previous buffers. oso does not need that rule: once
   the window shows another buffer, the record is gone. And when a made window cannot be
   deleted (after `C-x 1`), `q` still goes back to the buffer it was split from, rather than
   to some other buffer.
4. **No dedicated windows, frames or tabs.** oso has none, so cases 1 and 3 of
   `quit-restore-window` and the `frame` and `tab` kinds have nothing to act on.
5. **The side window is never selected after `q`** (ADR 0121).
6. **A window of a pair is never deleted by `q`.** `C-x 0` deletes both windows of a pair,
   which a `q` meant for one buffer should not do.
7. **The layouts and pop-ups above keep their own records**, which put back more than
   Emacs's does: the whole tree, scrolls and sizes.
8. **No `quit-window-kill-buffer`.** `C-u q` is the only way to kill.
9. **Kills never delete** (question 4), as Emacs's default.

## Changes to accepted ADRs

- [ADR 0171](0171-one-buffer-order-for-the-editor.md), "**`q` (`quit-window`) buries** (Q2
  (a)). It shows the buffer the window showed before, or with none the most recent other
  buffer a person goes to": first, a window made to show the buffer is deleted, and a
  reused one gets back its buffer, as described above. Otherwise, as written. The selected
  window may change.
- [ADR 0112](0112-window-splits.md), "**What the new window starts with (question 5):** …
  the places": still, and with no record. "`C-x 4` … and rules for where a buffer is shown
  … are left for later": the record and `q` are decided here; `C-x 4` and the rules for
  where a buffer goes are still open.
- [ADR 0231](0231-images-and-pdfs.md), step 5d-1, "**Quitting keeps the window:** … oso's
  `quit-window` deletes none, for every buffer, so the outline follows it": the outline still
  follows `quit-window`, which now deletes the window `o` split off.
- [ADR 0134](0134-a-directory-editor.md), "**`q`** puts the window back to the buffer it
  showed before, leaving the listing": or deletes it, when `o` or `C-o` elsewhere split it
  off for the listing.

## Where it lives

- **`oso-core`:**
  - `window/quit_restore.rs` (private): the records (`Came`, `QuitRestore`), named at a show
    or settled as a command begins, and a private field on `Window` for them.
    `Window::show` names or forgets them, and `Window::split_off` starts with none.
  - `editor/windows/quit_restore.rs` (private): `Editor::note_display`, settling the records
    in `begin_command`, and which window `q` selects again.
  - `editor/windows/beside.rs`: `other_or_split_below` notes its own displays.
  - `editor/walk.rs`: `quit_window` as above.
  - A kill needs nothing of its own: the show that moves a window off a killed buffer forgets
    its records, and `q` checks that a buffer before still exists.
- **Public items** (approved):
  - Changed: `Editor::quit_window(&mut self) -> Option<BufferId>`, which was `()`. It
    returns the buffer left, for `C-u q`'s kill, or `None` when it did nothing.
  - New: `Editor::note_display(&mut self, window: WindowId, made: bool)`, for the judge's
    pages' own pick in `app/browser/other.rs`.
- **`oso`:**
  - `commands/buffers.rs`: `quit-window` takes a prefix argument, and with one kills the
    buffer it left, or the one it stays on, through `C-x k`'s `kill`.
  - `app/browser/other.rs`: notes the judge's reuse and its split to the right.
  - The `quit-window` doc string says that it may delete the window.

## Consequences

- `o` in dired, then `q`, leaves one window on the listing, with the listing selected, as in
  Emacs. The same holds for a transcript's path, a review's jump and a page's text.
- The record costs a few words per window, and a check at each show of a new buffer.
  Typing costs nothing.
- `C-u q` kills, which it did not do before.
- **Tests:**
  - **`oso-core`, on the window tree:**
    - a made window is deleted, and the window recorded as selected is selected;
    - after `C-x o` elsewhere, or a resize, `q` still deletes it, and selects the recorded
      window;
    - after `C-x b` in it, `q` shows the buffer before and deletes nothing;
    - after `C-x 1`, nothing is deleted and the window goes back to the parent's buffer;
    - a reused window gets back its buffer, with its cursor and scroll, and the recorded
      window is selected;
    - two records: the first `q` shows `a.c`, the second deletes the window;
    - a record whose "before" buffer was killed, or whose selected window was deleted,
      falls back as described;
    - a window of a pair, and the only window, are not deleted;
    - a split copies no record;
    - a record still without a buffer at the next command: settled for a made window,
      dropped for a reused one;
    - a kill forgets the record;
    - the order of the buffers: the buffer left is buried, and the recorded window's buffer
      rises.
  - **`oso` commands:** `C-u q` kills; on unsaved text it asks; it keeps an internal buffer.
  - **e2e** (`crates/oso/tests/e2e/dired.rs`, a protected file, approved): dired `o` on a
    directory, then `q` there, gives one window with the listing selected. `C-o` on one
    directory and then another reuses the window split off. Then `q` in it shows the first
    directory again and selects the listing, and a second `q` deletes the window. In
    `pdfs.rs`'s outline flow, `M-RET` from the outline leaves one window, on the PDF.
  - A space's kept tree holds its `Window`s as they are, records included, so a switch of
    spaces needs no test of its own.

## Questions

1. **What records a window:**
   - (a) only the displays that pick a window for a buffer (`other_or_split_below` and the
     judge's pick), as Emacs's `display-buffer` (recommended);
   - (b) also the new window of `C-x 2` and `C-x 3`. Emacs does not do this, and `q` there
     would close a window the person made.
2. **`C-u q`:**
   - (a) kills the buffer by `C-x k`'s rules, asking for unsaved text (recommended);
   - (b) not now: `q` only.
3. **The window selected after `q` deletes or puts back:**
   - (a) the one selected when the buffer was shown, where it still exists, never the side
     window, as Emacs does (recommended);
   - (b) `C-x 0`'s rule, the window selected most recently.
4. **A kill of the buffer a made window shows:**
   - (a) shows another buffer in the window, as today and as Emacs's default
     `kill-buffer-quit-windows` nil (recommended);
   - (b) deletes the window, as with `kill-buffer-quit-windows` t.
5. **`quit-restore-window-no-switch`:**
   - (a) not adopted, Emacs's default nil (recommended);
   - (b) t: `q` deletes a window rather than show a buffer it never showed. The author's
     Emacs does not set it.
6. **`*Help*`,** which oso shows in the selected window (ADR 0150), unlike Emacs, which shows
   it in another window:
   - (a) left as it is; the record applies once `C-x 4` and the rules for where a buffer is
     shown come (recommended);
   - (b) shown through `other_or_split_below` in this change, so that `q` closes it.

## Follow-ups

- `*Help*` in another window, as Emacs's `help-mode` shows it with `display-buffer`, so that
  `q` closes it (question 6): done in [ADR 0247](0247-help-in-another-window.md).
- `C-x 4` and the rules for where a buffer goes, as the author's `display-buffer-base-action`
  and `display-buffer-alist` have them (`open-questions.md`, "After window splits"). Each
  takes up the record of this ADR.

## Alternatives considered

- **Delete a window when its places hold no other buffer,** as Emacs does with
  `prev-buffers`. This needs no record, but it deletes windows that `C-x 2` made too, and it
  cannot tell a reused window's buffer from its earlier ones.
- **A record held by each feature,** as the floating terminal and the tangle pop-up keep
  theirs. Each `q` would need its own, and the five displays would duplicate one rule.
- **Put the record into `other_or_split_below`'s callers with an explicit buffer.** The pick
  and the show are apart in dired and the review's jump (the show goes through a file
  visit), so the core settles the record at the show instead.

## Amendment (2026-12-17): `q` forgets the buffer it leaves

The author reported that `q` in a git status did not leave it. `q` in a buffer opened from the
status, such as its graph, log or pull request, showed the status again, and the window kept
its place in the buffer it left as its most recent. `q` in the status then took that place
first, as case 4 above does, and showed that buffer again, so the two `q`s went back and forth.
Emacs's `quit-restore-window` calls `unrecord-window-buffer`, and `switch-to-prev-buffer` with
`bury` takes the buffer out of the window's `prev-buffers`, so a second `q` goes past it. The
author chose, on 2026-12-17, to do as Emacs does, rather than keep the place at the end of the
window's places.

- **When `q` shows another buffer in a window that stays (cases 1, 3 and 4), the window forgets
  its place in the buffer it leaves.** A second `q` there goes past that buffer, to the one
  before. The buffer is still buried in the editor's order, as before.
- **Coming back to that buffer in that window starts where another window was in it, or at its
  start** (ADR 0112), not where this window left it. Other windows keep their places in it.
- **Case 2 and `C-u q` change no further:** the window or the buffer is gone.
