# 0238. Corfu's order, preview and completion at point

- Status: Accepted, amended by 0269, 0299 and 0379
- Date: 2026-12-06

## Context

[ADR 0236](0236-the-completion-popup-s-first-row-takes-ret.md) made the completion popup's first
row take `RET`, as Corfu's `corfu-preselect` `valid` does. It left three more differences from
Corfu for the author to decide. On 2026-12-06 the author chose all three:

- (a) matches that start with the word come first, as `corfu-move-to-front` `prefix`;
- (b) the selected candidate is previewed in the buffer, as `corfu-preview-current` `insert`;
- (c) `C-M-i` inserts the candidates' common prefix first, as Emacs's `completion-at-point`
  does with Corfu.

What Corfu does, from `emacs -Q --batch` (Emacs 32.0.50) with the author's settings
(`corfu-auto`, `corfu-auto-prefix` 3, `corfu-cycle`), Corfu's drawing stubbed out, on synthetic
lists kept in the order given, as a language server's are:

- **Order.** An exact match of the typed text shows first, then every match that starts with
  it, then the rest, each group in the order given. The test is case-sensitive, as
  `completion-ignore-case` is nil. `pri` over `xprint`, `print_x`, `sprint`, `printy` shows
  `print_x`, `printy`, `xprint`, `sprint`.
- **Preview.** It shows only while the selected candidate is not the first, preselected, one.
  Moving back to the first row takes it away.
  - It is an overlay, not text: the candidate is displayed in place of the typed part of the
    word, or after point when nothing is typed. It has no face of its own, and the cursor shows
    after it.
  - The buffer's text, its modified flag and its undo list do not change.
  - `C-g` takes it away, the text as typed.
  - Any command but Corfu's own first inserts the previewed candidate, which closes the popup,
    and then runs: a typed `x` gives `printlnx`, `DEL` gives `printl`, a motion moves from
    `println`, and `C-x C-s` saves `println`. So the preview itself never reaches a save, but a
    save commits it first.
  - The insert is one undo step: after `x`, one undo takes the `x` away, and the next gives
    back what was typed.
  - `RET` and `TAB` on a previewed row insert it as on any row.
- **`completion-at-point`** (`C-M-i`):
  - With one match that is exactly the typed text it says `Sole match` and opens nothing.
  - With a common prefix longer than what is typed, it inserts that prefix first: `pri` over
    `println`, `printf`, `printx` becomes `print`, and the popup opens over the three.
  - With the common part already typed (`print` over `println`, `printf`), nothing changes and
    the popup opens.
  - With one match that is not exact (`printl` over `println`), it inserts that match whole and
    opens nothing.
  - An automatic popup never does any of this.

**The author's own buffers differ.** The author's Corfu is on only in one chat mode, not in
buffers lsp-mode follows. And lsp-mode completes in its own style, `lsp-passthrough`, whose
`try-completion` gives back the typed text unchanged. With Corfu in such a buffer, `C-M-i` would
never insert a common prefix, and Corfu would open even for a sole exact match. The author
chose (c) and ADR 0236's sole-match rule as Emacs and Corfu behave with Emacs's own completion
styles.

## Decision

Each of the three is built in its own pull request, in this order.

- **(a) The popup's order.** The popup shows an exact match of the word first, then the matches
  whose text (the item's `filterText`, else its label) starts with the word, case-sensitively,
  then the rest, each group in the server's order. It is ordered again each time the word is
  matched: when the popup opens, as the word is typed, and when an incomplete list is asked for
  again. The first row is selected, as before. The prompts' lists keep their own order
  (ADR 0076).
- **(c) `C-M-i` completes first.** An answer that `C-M-i` asked for, never an automatic one:
  - with one match, the word as typed, says `Sole match` (ADR 0236);
  - with one match otherwise, inserts it as `TAB` would, at each cursor whose word is the
    primary's, its edits besides its own coming with its resolve, and opens nothing;
  - with several matches whose insert texts share a prefix longer than the word, which starts
    with the word, case-sensitively, inserts that prefix in place of the word as one undo step,
    at each cursor whose word is the primary's, and opens the popup over them;
  - otherwise, as when an item replaces a range other than the word, opens the popup as before.
- **(b) The preview.** While the selected row is not the first, the text that row would insert
  is drawn in place of what it replaces, on the primary cursor's row only, as an input method's
  preedit is. It is drawn in the text's face, and the cursor after it. It is no edit: the
  buffer's text, its modified flag and its undo list stay, and what an agent reads of the
  buffer never holds it.
  - `C-n`, `C-p`, the arrows, `TAB`, `RET` and `C-g` are the popup's own. `C-g` takes the
    preview away with the popup, the word as typed.
  - Any other command of the person's first inserts the previewed row, as `TAB` would, and then
    runs: typing, `DEL`, a motion, a save, `M-x`. So do a key nothing binds, a menu, and a press
    or turn of the mouse.
  - An agent's command, and the popup closing for any other reason, take the preview away
    without inserting it: an agent never makes the person's choice.
- **As amended by [ADR 0379](0379-snippets-in-completion.md) (2026-12-30):** a row with arguments to fill in shows
  its name alone, and any key but `TAB` and `RET` puts in that. The common prefix is worked out over the names.
- **Where (b) differs from Corfu with lsp-mode:** Corfu previews the candidate's label, as
  `push(…)`, and lsp-mode then inserts the item's text, as `push`. oso previews the text the row
  inserts.
- **Public API:** (a) adds none. (c) adds `CompletionPopupAnswer::invoked`. (b) adds
  `Preedit::preview`, `Preedit::hides`, `Preedit::is_preview`, `Editor::completion_preview` and
  `Editor::commit_completion_preview`.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it. The status of each ADR
named gains `0238`.

- [ADR 0138](0138-language-servers.md), "Matching is oso's own matcher (ADR 0076), on the item's
  `filterText` or label, keeping the server's order (`sortText`), as vertico keeps a list's": an
  exact match first, then the items that start with the word, then the rest, each group in the
  server's order.
- ADR 0138, "`C-M-i` (`completion-at-point`) opens it at any time": and inserts a single match,
  or the matches' common prefix first, as (c) says.
- ADR 0138, "Keys while it is open", "a key that moves the cursor out of the word, or any other
  command, closes it": and inserts a previewed row first, as (b) says.
- [ADR 0236](0236-the-completion-popup-s-first-row-takes-ret.md), "Also move prefix matches ahead
  of the rest … Left out of this change": decided here.

## Consequences

- With a prefix-heavy list, the person's next row is more often the one they are typing.
- Moving to another row and typing on commits that row, as in Corfu: the word as typed comes
  back with `C-g`, or one undo after the commit.
- The preview needs a splice that hides the replaced columns beside the preedit's, in the
  display model's row reading, the renderer and the text-grid snapshots.

## Alternatives considered

- **Corfu as the author's lsp-mode buffers would have it,** no common prefix and a popup for a
  sole exact match. Rejected by the author: Emacs's own completion styles are the reference.
- **Preview the label, as Corfu with lsp-mode.** Rejected: what is previewed would not be what
  goes in.
- **Preview at every cursor that shares the word.** Rejected: the preedit shows at the primary
  only, and Corfu has one point.
- **Keep each group in the order from the input before.** Rejected: once a match leaves the
  prefix group it would stay ahead of matches the server put before it.

## As built

### (a) The popup's order (2026-12-06)

- `Candidates::prefix_first` (`complete/front.rs`, `pub(crate)`) puts the matches in the order
  above after each input the popup matches, and finds the exact match again. Each group is put
  back in the order given, as matching narrows over the matches in the order they show.
- The editor's popup calls it as it opens and as it follows the word. Nothing else uses it.
- Tests: the groups and their order, the exact match, case, and narrowing in `complete`; the
  popup's order as it opens and narrows in the editor.

### (c) `C-M-i` completes first (2026-12-06)

- `CompletionPopupAnswer` gains `invoked`, which the host sets for the ask that is not quiet:
  `C-M-i`'s. `Editor::open_completion_popup` then hands an answer that opened to
  `complete_invoked` (`popup/expand.rs`).
- A sole match goes in through `completion_popup_insert`, as `TAB` puts it. When it has no
  edits besides its own yet, `take_completion_resolve` gives it to the host once, so its resolve
  is asked for after the insert and its edits join the insert's undo step (step 9b).
- The common prefix is worked out over the matches' insert texts, in whole characters. It goes
  in as one edit at the primary and at each other cursor whose word is the same, through the
  same test of the other cursors' words as an item's insert (`others_with_word`), and the popup
  follows the new word.
- Tests: the prefix in, one undo step back; an exact match first after it; the common part
  already typed; a sole match whole, its resolve asked once; an automatic answer; case; items
  that replace more than the word; several cursors. The `C-M-i` end-to-end flow gains the
  prefix and the sole match.

### (b) The preview (2026-12-06)

- The preview is a preedit that hides cells: `Preedit::preview(text, hides)` is drawn at the
  word's start in place of the `hides` cells of the word before the cursor, and what follows
  moves by its cells less those. An input method's preedit hides none. So `row_clusters`, the
  screen's rows, wrapped lines (`spliced_rows`), the cursor box, the frame's cells, the
  diagnostics' underlines, the renderer and the text-grid snapshots all draw it through the
  preedit's path. The screen maps the line's columns through it in one place
  (`window/screen/splice.rs`).
- The renderer draws its clusters in the text's face, uncoloured, with no underline.
- `Editor::completion_preview` (`popup/preview.rs`) gives it while the popup's selected row is
  not the first. It is worked out as the popup opens, moves and follows the word, and drawn only
  while the popup, its row, the buffer's revision and the primary cursor are those it was worked
  out for, in the selected window, with no prompt or isearch open. The preedit takes its place
  only by committing it.
- A row whose text replaces more than the text before the cursor on its line, or holds a line
  break, shows none, as a preview hides only cells before the cursor.
- `Editor::commit_completion_preview` inserts the row as `TAB` does, as one undo step of its
  own, its resolve asked after if it was not asked yet. The dispatcher calls it before a
  command of the person's that is not the popup's own (`C-n`, `C-p`, the arrows, `TAB`, `RET`,
  `C-g`), typing among them, and in `close_all`, for an unbound key, a menu or the mouse. An
  agent's command, or one the host runs, closes the popup and inserts nothing. An input
  method's composition commits it first, so the composition goes on after it.
- `get-state`'s popup gains `preview`, its text or null.
- Tests: the splice that hides, in a row, a wrapped line, the screen's columns and the cursor
  box; the preview shown off the first row only, with no edit, gone with the popup or a moved
  cursor; its commit as one undo step; a composition committing it; rows that replace past the
  cursor. The text-grid snapshots draw it, `x` putting it in and two undos giving the word
  back, and `C-g` dropping it. The end-to-end flow previews a row, then types after it.
