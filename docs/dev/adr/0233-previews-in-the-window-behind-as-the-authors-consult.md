# 0233. Previews in the window behind, as the author's consult

- Status: Accepted
- Date: 2026-12-06

## Context

[ADR 0232](0232-c-x-b-previews-in-the-window-behind.md) moved `C-x b`'s preview out of the float
into the window behind it, as consult-buffer does, through a stand-in that only drawing reads.
Its recent-file rows draw their first lines there on `C-M-n` and `C-M-p` (as built, PR B).

The other lists that preview still split the float, as [ADR 0088](0088-switching-and-killing-buffers.md)
set out, and preview on every move: `C-.` (ADR 0071, ADR 0088), `M-g i`
([ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)), `M-s l`
([ADR 0154](0154-consult-line.md)), `project-search`
([ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md)), `M-?` and a
`M-.` with several answers ([ADR 0138](0138-language-servers.md)), `M-y`
([ADR 0091](0091-multiple-cursor-keys-and-m-y.md)), `M-g d`, `session-search` and the past
prompts. `goto-line` ([ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md)) and
`C-x C-r` ([ADR 0148](0148-recent-files.md)) have no preview.

On 2026-12-06 the author chose to match their Emacs for the rest, through the coordinator. There:

- **Preview on every move:** `consult-mark` (`C-.`), `consult-imenu` (`M-g i`), `consult-line`
  (`M-s l`), `consult-goto-line` (`M-g M-g` only; `M-g g` is plain `goto-line`) and
  `consult-yank-pop` (`M-y`).
- **Preview only on `C-M-p` and `C-M-n`:** `consult-ripgrep`, `consult-git-grep` and
  `consult-grep` (oso's `project-search`), `consult-xref`, `consult-bookmark` and the recent files.
- `consult-flymake` and `consult-flycheck` are not bound.

consult's rules, read in consult 3.10 and probed in `emacs -Q --batch` with a scratch `HOME` on a
synthetic file of 200 lines (`consult--jump-preview`, `consult-goto-line`,
`consult--goto-line-position`, `consult--file-preview`):

- A place's preview moves point in the window the minibuffer came from, and Emacs scrolls the
  line into view. It lays `consult-preview-line` over the whole line, `consult-preview-match`
  over each match, and draws a box cursor in the window, which is not selected.
- When the preview ends, point is back where it was and no overlay is left.
- `consult-goto-line` shows line numbers while it reads (`consult-goto-line-numbers` is `t`). It
  previews as digits are typed, takes `line:column`, puts a line past the end on the last one,
  and says `Enter a number.` for anything else, with no preview.
- A file's preview opens it as a temporary buffer, or shows the buffer that visits it. A file just
  opened shows from its start; a place in it, at the place.
- `consult-yank-pop` previews by inserting the selected kill at point, in
  `consult-preview-insertion`, and takes it out when the preview ends.

## Decision

The author chose this on 2026-12-06, through the coordinator, with the answers below.

### What every preview behind shares

- **ADR 0232's stand-in, never the window:** what the window shows, its cursors, marks, view,
  places, the buffer order and all the agent channel and `get-state` say of windows stay as they
  are until `RET`. `C-g` puts nothing back, as nothing moved.
- **The float does not split** for the commands below: the list takes the float's width.
- **A place is drawn as consult draws it:** the window's buffer from a view that shows the place,
  as Emacs scrolls point into view (the window's own view if the place is in it, else the place's
  line about halfway down); a hollow cursor at the place; the place's line in `CurrentLine`'s face
  across the window's width, as hl-line's; and the matches in view in isearch's faces, the
  place's own in the current match's.
- **A buffer that may hold secrets, or one not judged yet, is never drawn behind,** as ADR 0232
  says: the window keeps what it drew, and the selected row's annotation says `may hold secrets`.

### Previews on every move (PR C, PR D, PR F)

- **`C-.`, `M-g i` and `M-s l` (PR C)** draw the window's buffer at the selected row's place as
  the selection moves. `M-s l` marks its matches as its preview did.
- **`M-g M-g` (PR D)** becomes `consult-goto-line`: a prompt that previews the line typed, at its
  start or at `line:column`, as digits are typed. A line past the end previews the last one; other
  text says `Enter a number.` beside the answer and previews nothing. While it reads, the window
  behind shows line numbers, as `consult-goto-line-numbers` does, if it does not already. `RET` goes
  there as `goto-line` does. **`M-g g` stays `goto-line`,** with no preview, and so does `avy-goto-line`'s
  digit (ADR 0116).
- **`M-y` (PR F)** draws the window's buffer with the selected kill inserted at each cursor, or
  in place of the text a `C-y` or `M-y` just inserted, as `RET` would, in the face of a preview's
  insertion. A secret entry is never drawn.

### Previews on `C-M-n` and `C-M-p` only (PR E)

- **`project-search`, `M-?`, a several-answer `M-.` and `C-x C-r`** preview nothing as the
  selection moves. `C-M-n` and `C-M-p` (`preview-completion`) draw the selected row's place behind:
  - a file a buffer visits: that buffer from memory, unsaved edits and all, at the place;
  - any other file: its lines read through the reader ADR 0232's recent files use, around the
    place, the line about halfway down and marked, with nothing opened;
  - `C-x C-r`: from the first line, as `C-x b`'s file rows.
- **What a row cannot show is said beside the answer**, as on `C-x b`'s file rows: `may hold
  secrets` for a name that may hold them, which is never read, and `not read` for a file the reader
  cannot read.
- What is drawn stays as the selection moves, until the next key or a row that previews its own.

### What stays

- **`M-g d`, `session-search` and the past prompts** keep their split preview, on every move.
  `C-x k` previews nothing, as before.
- **`project-search` still starts at two characters,** as ADR 0114 set, though the author's
  `consult-async-min-input` is 1 (Q6).

### The dev socket

- **`completion.behind_kind`** gains `place` (a buffer at a row's place) and `insertion` (`M-y`).
  `consult-goto-line`'s prompt reports `behind` and `behind_kind` as a completion does.

### Where it lives

- **`oso-core`:** ADR 0232's stand-in in `editor/behind.rs` gains a place (an offset, the line to
  mark and the matches to draw) that each list's module names for its selected row: `marks.rs`
  and `definitions.rs` (`PlaceList`), `project_search/lines.rs`, `project_search.rs`,
  `servers/xref_list.rs`, `recent_files.rs` and `yank_pop.rs`. `consult-goto-line` names its place
  from the answer. Each module stays private; any new public function is reported with its PR.
- **`oso`:** the window fills the line's band and the matches from the stand-in
  (`app/draw/tiled.rs`, through `Editor::place_cells`), and keeps what is docked in it and its
  footer (`app/draw/tiled/preview.rs`, `footer.rs`); the float stops splitting where
  `CompletionStyle::preview` is cleared; `consult-goto-line` in `commands/motion.rs` and `bindings/motion.rs`.
- No new crate, crate edge, dependency, public module or public trait.

### Tests and measures

- Each PR adds `oso-core` tests of the stand-in at the place (nothing the window holds changes,
  `C-g` leaves it, secrets never drawn), text-grid snapshots of the window behind the float, and a
  step in a `just e2e` flow where one drives the command (`lines`, `prompts`, `recent_files`; a
  new one for `project-search`, which no flow drives yet). No flow drives `C-.` or `M-g i`; their
  core tests and `C-.`'s snapshot cover them.
- `just perf`'s `M-s l` moves are reported: a move now lays out a window of rows, not 18.

## Steps

One pull request each, in this order; each updates `ui.md` as built.

1. **PR C:** the stand-in at a place; `C-.`, `M-g i` and `M-s l`.
2. **PR D:** `consult-goto-line` on `M-g M-g`.
3. **PR E:** `C-M-n`/`C-M-p` for `project-search`, the xref lists and `C-x C-r`; their split goes.
4. **PR F:** `M-y`. It is the hardest: the window draws a text that is not the buffer's. Drawing
   only the window's rows, with the insertion spliced into the rows where it falls, keeps it
   bounded; the syntax colours after it are moved by its length, not parsed again. If that
   costs more than a move's budget, PR F says so and asks before going further.

## Step 2 (PR D), as built

Built on 2026-12-06.

- `M-g M-g` runs a new command, `consult-goto-line`, whose argument is a new `ArgSpec::Line`: the
  dispatcher opens its prompt with `Editor::open_line_prompt`, and a numeric prefix argument stands
  for the line as it does for `goto-line`. The command finds its place with
  `Editor::typed_line_offset`. Both are new public functions of `oso-core`.
- The prompt reads text, not a number, so that `12:3` can be typed. Its answers go to a history of
  their own, `consult-goto-line`, so that `M-g g` never offers a `line:column` it refuses.
- `Enter a number.` shows after each key while the text names no line. `RET` on such text says it
  again and leaves the prompt open. A negative prefix argument goes to the first line, as
  `goto-line`'s does.
- The window behind takes the gutter that line numbers need while the prompt reads, a column of
  signs included, as wide as the window's own if that is wider. The window itself keeps its own.
- In the dev socket the prompt reports `behind_kind` and `behind_at` beside its `kind`, since it
  has no `completion`.
- Not done: a line inside a fold previews with the fold closed, where consult opens it for the
  preview. `RET` opens it, as `goto-line` does.

## Step 3 (PR E), as built

Built on 2026-12-06.

- `CompletionStyle` gains a public field, `behind_on_key`: with `behind`, the window beneath draws
  the selected row only on `C-M-n` and `C-M-p`. `project-search`, the xref lists and `C-x C-r` set
  it. `Editor::drawn_excerpt` also gives the stand-in's cursor, where the hollow cursor sits in
  the lines read. These are the only changes to `oso-core`'s public items.
- A press is kept in `editor/behind/keyed.rs`, beside `C-x b`'s from ADR 0232. The lines read
  for any of these lists come back through the one reader ADR 0232 added (`Lister::Keyed`, which
  was `Lister::Recent`). Once read, an open buffer of the same file, by device and inode, is drawn
  in their place, as the split did.
- The matches drawn are the query's as it was at the press. An open buffer's place follows edits
  made behind the float, through the log a language server's buffer keeps; with no log it is only
  kept within the text.
- A press on a row that may hold secrets says so beside the answer and keeps what was drawn, as
  `C-x b` keeps the last safe buffer.
- In `C-x C-r`, a file a buffer visits draws that buffer where the window would be in it, and
  nothing if it is the window's own.
- In the agent channel's `state`, a list of a server's places gives no `preview` now, as the
  person sees none until a press. `M-g d`'s list still gives its preview's rows.
- Erratum (2026-12-06, "Tests and measures"): flows already drove `project-search` (`projects.rs`)
  and the xref lists (`lsp.rs`). Each now presses `C-M-n` and checks `behind_kind`, as
  `recent_files.rs` does for `C-x C-r`. No new flow was needed.

## Step 4 (PR F), as built

Built on 2026-12-06.

- `Editor::drawn_insertion` gives the host the text drawn: its display model, its highlights,
  the buffer and revision its rows are shaped as, and where the primary cursor is in it. The
  cursor is the one field beyond the plan, as the host has no other way to place it.
  `Editor::insertion_cells` gives the cells of what was put in, which the host fills in the
  region's face. These are the only new public items.
- The text is a copy of the buffer's display model and highlights with the entry spliced in
  (`Buffer::spliced_display`, crate-private): O(log n) a cursor plus the bytes put in, with
  nothing parsed. The rows are shaped as the prompt's buffer's, at a revision of their own.
- Where it goes is `RET`'s: in place of what the last yank inserted while the text and cursors
  are as it left them, else at each cursor, or over each region while regions show. A piece
  goes to each cursor when there are as many. A read-only buffer, or a yank past
  `kill::MAX_YANK`, draws nothing.
- The gutter numbers the lines drawn and shows no diagnostics' signs, whose places are the
  buffer's. The other cursors' boxes are not drawn; the primary's is hollow.
- The dev state's `behind_kind` says `insertion`, with no `behind_at`, for a list that shows
  its completion; a `M-y` list's is still left out whole, and no screenshot is taken while one is
  open (ADR 0091). So the e2e checks that the window's own text stays as it was, and the
  text-grid snapshot stands in for the stills.

## Questions

Put to the author through the coordinator, the recommended option first.

1. **The split:** (a) it goes for these seven commands; (b) kept beside the preview behind. The
   author chose (a).
2. **The commands not listed:** (a) `M-g d`, `session-search` and the past prompts as today, and
   `M-y` behind too, in a later PR, as consult-yank-pop; (b) all of them as today. The author
   chose (a).
3. **The place's look:** (a) a hollow cursor, the line in hl-line's face across the window, and
   isearch's faces on the matches; (b) the cursor only. The author chose (a).
4. **`consult-goto-line`:** (a) on `M-g M-g` only, with line numbers while it reads, `M-g g` plain;
   (b) on both keys. The author chose (a).
5. **Bookmarks:** (a) out of scope, as oso has none. The author chose (a).
6. **`project-search`'s first search:** (a) at two characters, as ADR 0114 set; (b) at one, as the
   author's `consult-async-min-input`. The author chose (a).
7. **An open buffer on a keyed row:** (a) shown from memory, unsaved edits and all, as consult and
   the split preview do; (b) read from disk. The author chose (a).
8. **The record:** (a) one ADR for the four PRs. The author chose (a).

## Changes to accepted ADRs

Each passage below stays in its ADR as written; what holds now follows it. When this ADR is
accepted, the status of each ADR named here, and of ADR 0232, gains `0233`. The author accepted it on
2026-12-06.

- [ADR 0088](0088-switching-and-killing-buffers.md), "The preview", and ADR 0232's "The split,
  the divider and the bar that ends at it hold for `C-.` and the other previews": they hold only
  for `M-g d`, `session-search` and the past prompts. `C-.` previews behind.
- [ADR 0154](0154-consult-line.md), "The preview splits the float as `C-.`'s does (Q7)": `M-s l`
  previews behind.
- [ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md), "`imenu` on
  `M-g i` lists them with a preview": behind.
- [ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md), "`goto-line` on `M-g g` and
  `M-g M-g`": `M-g M-g` is `consult-goto-line`.
- [ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md), "The preview splits
  the float as ADR 0088's does": `project-search` previews behind on `C-M-n` and `C-M-p` only.
- [ADR 0138](0138-language-servers.md), "Several answers open the centred float with a preview"
  and "`M-?` … lists the references in the same float with a preview": behind, on `C-M-n` and
  `C-M-p` only. `M-g d`'s preview is as before.
- [ADR 0148](0148-recent-files.md), "`Open recent file:` … and no preview": `C-M-n` and `C-M-p`
  draw a row's first lines behind.
- [ADR 0091](0091-multiple-cursor-keys-and-m-y.md), "The preview takes the right 3/5 of the
  float": `M-y` draws the insertion behind (PR F).
- `ui.md`, "Preview inside the popup": only `M-g d`, `session-search` and the past prompts split.

## Consequences

- Every list the author uses through consult previews where their Emacs does, with the list at
  the float's full width.
- Moving through `project-search` and the xref lists reads no file: a read happens on a key.
- Nothing a preview draws moves the window, so `C-g` and an agent's view are as before.
- A move in `C-.`, `M-g i` and `M-s l` lays out a window of rows instead of 18.
- Two looks of a preview stay: the split for `M-g d`, `session-search` and the past prompts.

## Alternatives considered

- **Moving point and putting it back on `C-g`, as consult does:** rejected for ADR 0232's
  reasons; the marks, the view and what agents read would move with it.
- **Keeping the split and adding the window behind:** two previews of one row, and narrower rows.
- **`consult-goto-line` on `M-g g` too:** not what the author binds.
- **`M-y` drawn by inserting into the buffer and undoing it:** an edit an agent, a save and the
  undo history would see.
