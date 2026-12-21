# 0335. Conflict markers shown and resolved in place

- Status: Accepted (the author, 2026-12-21, from pictures of a draft)
- Date: 2026-12-21

## Context

When git stops a merge, a rebase, a cherry-pick, a revert or a stash pop on a conflict, it writes
the conflicting lines into the file between markers: a line of seven `<` with the upper side's
label, the upper side's lines, with `merge.conflictStyle` `diff3` or `zdiff3` a line of seven `|`
and the base's lines, a line of seven `=`, the lower side's lines, and a line of seven `>` with
its label. A git status lists such a file under Unmerged paths, and `s` stages it once it is
resolved ([ADR 0127](0127-source-control-and-github.md), step 3a).

Today the file opens as plain text in its own mode: the markers and the sides look like the code
around them, nothing moves from one conflict to the next, and keeping a side is a hand edit of
several lines. `open-questions.md` lists "a conflict-resolution view (smerge-style)" as open.

oso already draws a diff's sides: a review's bands
([ADR 0199](0199-the-reviews-diff-aligned-and-marked.md)), a git status's, and a diff file's
([ADR 0334](0334-a-diff-mode-for-unified-diff-files.md)), with the bands `DiffAdded`,
`DiffRemoved` and `DiffChanged`, under highlighted text that every built-in theme's tests hold
at 6:1 on them, and faded text, as a language server's unnecessary code
([ADR 0138](0138-language-servers.md)).

The author asked on 2026-12-21 for conflicts to be shown and resolved in the file, in the spirit
of Emacs's smerge-mode: the sides tinted and the markers quiet, keys to move between conflicts
and to keep a side, each an edit undone in one step, and word when the last is resolved.

## Decision

### A minor mode, `smerge-mode`

- **A layer over the buffer's own mode,** as the `lsp` layer is: a Rust file keeps Rust's mode,
  highlighting and keys, and gains the conflict keys and tints. The modeline says `SMerge` after
  the mode's name; `describe-mode` lists its keys (ADR 0284). `M-x smerge-mode` turns it off and
  on by hand, reach `Look`.
- **It turns on by itself** when a file is opened or read again (revert, or a change on disk)
  and its text holds a whole conflict, below. It turns off when the last conflict in the buffer is
  resolved, by its keys or by hand, and on again when an edit, an undo among them, brings a
  whole conflict back. A buffer that may hold secrets does not turn it on by itself: its mode
  shows no hint of its text (ADR 0334, "Which files").

### What a conflict is

- **A marker** is a line that starts with exactly seven of one character: `<`, `|` or `>`
  followed by the end of the line or a space and a label, or `=` alone on its line. A `CR`
  before the line's end is allowed.
- **A conflict** is, in order, an upper marker, lines, at most one base marker (`|`) and lines,
  a middle marker (`=`), lines, and a lower marker (`>`). Any side may be empty. An upper marker
  before the conflict ends starts a new one there; any other marker out of this order ends none
  and starts none. A file that only shows one marker, or a lone `=` line under a heading, never
  turns the mode on.
- Only a line's first eight bytes are read to tell a marker.

### Finding them, never on the UI thread

- **At a load or a reload,** the thread that decodes the file reads each line's start as it
  decodes it, with no second pass, and keeps the line starts of every whole conflict's markers,
  at most 10,000 conflicts. A file with none costs one comparison per line.
- **The buffer keeps the list,** which follows edits as marks do. A marker whose line no longer
  starts as a marker when it is used drops its conflict.
- **While the mode is on, or after it turned itself off,** an edit whose new text puts a marker
  at a line's start has the list made again, from an O(1) copy of the text, on a thread of its
  own (`oso-conflicts`); its answer is taken if no edit came since, and asked again otherwise.

### Tints

- Only the rows in view are looked at, from the list, as a status's bands are: the upper side on
  `DiffRemoved`'s band, the base on `DiffChanged`'s, the lower side on `DiffAdded`'s, each the
  same in every row of its side, as Emacs's smerge faces are red, yellow and green.
- **Markers are quiet:** their rows take the headers' band, and their text is faded, as a
  server's unnecessary code is.
- The text keeps its own colours over the bands; no face is added. Highlighted text is held at
  6:1 on the three bands already. The theme tests gain faded text on the headers' band, held to
  faded text's floor, 4.5:1, in every built-in theme.
- The gutter's line numbers take the bands, as in a review.

### Keys and commands

Under `C-c ^`, the prefix Emacs's smerge-mode uses (`C-c` and a punctuation character are a minor
mode's, by Emacs's conventions):

| Key | Command | Does | Reach |
|---|---|---|---|
| `C-c ^ n` | `smerge-next` | to the next conflict's upper marker | `Look` |
| `C-c ^ p` | `smerge-prev` | to this conflict's, then the one before | `Look` |
| `C-c ^ u` | `smerge-keep-upper` | keep the upper side | `Change` |
| `C-c ^ l` | `smerge-keep-lower` | keep the lower side | `Change` |
| `C-c ^ b` | `smerge-keep-base` | keep the base, in a conflict with one | `Change` |
| `C-c ^ a` | `smerge-keep-all` | keep upper, base and lower, in that order, with no marker | `Change` |
| `C-c ^ RET` | `smerge-keep-current` | keep the side the cursor is on | `Change` |
| `C-c ^ C` | `smerge-combine-with-next` | join this conflict and the next, the lines between going into each side | `Change` |

- **A count** moves that many conflicts. With nowhere to go the cursor goes as far as there is,
  and the echo area says `No next conflict` or `No previous conflict`.
- **A keep** acts on the conflict the cursor is in, from its upper marker to its lower marker's
  line end, with every cursor (multiple cursors): each cursor's conflict once, however many
  cursors are in it, all in one `apply_edits`, so one undo takes them back. The cursor goes to
  the start of what was kept. Outside a conflict it says `No conflict here`.
- **After a keep,** the echo area says how many are left: `Kept the lower side; 2 conflicts
  left`. After the last it says `No conflicts left: save, then s in the status stages it`, short
  enough for a narrow window, and the mode turns off. Nothing runs git by itself.
- The moves and keeps read the buffer's list, never the text from its start; finding the
  conflict at a cursor is a search in the list.

### The agent channel

The moves are `Look` and the keeps `Change`: an agent may resolve a conflict through the
channel, as it may type, and the person sees each keep in the buffer and undoes it as one step.

## Where it lives

- **`oso-core`:** `conflict` (new): a marker, the line reader a load runs, a conflict's sides,
  what a keep writes and the moves; `buffer/conflicts.rs`, the list in the buffer, filled by
  `load::Builder` and a reload and following edits; the tints beside a status's bands
  (`editor/reviews/cells.rs`); the modeline's `SMerge` (`editor/status/state.rs`).
- **`oso`:** `commands/smerge.rs`, `bindings/smerge.rs` (the `C-c ^` layer in the minor-mode
  place, beside `lsp`, chosen in `dispatch/keymaps.rs`), `app/conflicts.rs` (the thread that makes
  the list again), and the faded rows in `app/draw/tiled.rs`.
- **`oso-render`:** `faded()` keeps its floor on the headers' band too, and the theme test reads
  it there; no new colour.
- **No new crate, crate edge or dependency.** `oso-core` gains a public module, `conflict`, on the
  layer of `diff` (`guardrails/layers.txt`), and its public API the module's items and the
  buffer's.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- **[ADR 0127](0127-source-control-and-github.md), step 3a:** an unmerged file opened from the
  status shows its conflicts in smerge-mode; `s` still stages it.
- **[ADR 0138](0138-language-servers.md), keys in buffers a server follows:** the minor-mode
  place holds the `smerge` layer above the `lsp` layer when both are on. **Faded text:** it
  keeps 4.5:1 on the headers' band too, where a conflict's markers are faded.

## Consequences

- A conflict reads at a glance in every theme, with no new colour to check but faded text on the
  headers' band.
- Resolving takes `C-c ^ n` then `C-c ^ u` or `C-c ^ l`, and `C-/` takes a keep back whole.
- A document that shows a whole conflict at line starts, as a guide to git might, turns the mode
  on; `M-x smerge-mode` turns it off. oso's own docs cannot: a repository check refuses a marker
  at a line's start in any file.
- Markers longer than seven characters (`conflict-marker-size`) are not read.

## Alternatives considered

- **Turn it on only when git says the file is unmerged,** as Emacs's vc does: opening a file
  would then run git, or read `.git` on the UI thread, and a stash pop or a copy of a conflicted
  file would get nothing.
- **Look only at the start of the file:** a conflict at line 2,000 of a lock file would be missed;
  reading line starts as the load decodes them costs no second pass.
- **Read the conflicts around the view at each frame, with no list:** a side longer than the
  bound above the view would lose its tint while scrolling.
- **A major mode, read-only with letter keys, as diff mode:** the file is the person's code, to be
  edited between keeps, and its own mode's highlighting and server are wanted.
- **Letters alone after `C-c ^`, as Emacs's `repeat-mode` repeats smerge's keys:** oso has no
  `repeat-mode` yet (`open-questions.md`).
- **A key that stages the file after the last keep:** it would run git from a file's buffer; the
  status's `s` does it where git's other keys are.
