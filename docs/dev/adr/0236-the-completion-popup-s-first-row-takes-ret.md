# 0236. The completion popup's first row takes `RET`

- Status: Accepted, amended by 0238, 0379 and 0383
- Date: 2026-12-06

## Context

[ADR 0138](0138-language-servers.md) gave the completion popup at point Corfu's keys. It bound
`RET` only after the selection was moved, "so an automatic popup never takes a newline": until
then `RET` closed the popup and broke the line. The first row is still drawn selected from the
start. The author reported on 2026-12-06 that the first `RET` on a fresh popup breaks the line,
and that `RET` inserts the item only after a move with the arrows. Their Emacs (Emacs 32.0.50)
uses Corfu with `corfu-auto`, `corfu-auto-prefix` 3 and `corfu-cycle`. It leaves
`corfu-preselect` at its default, `valid`, so the first `RET` inserts the first candidate.

What Corfu does, from `emacs -Q --batch` with the author's settings, Corfu's drawing stubbed out,
on synthetic buffers and candidate lists:

- **`valid` selects the first candidate.** It selects the prompt only when the typed text is a
  valid completion and is not the first candidate, or when nothing matches. Corfu moves an
  exact match to the front by default (`corfu-move-to-front`), so for a completion in the buffer
  the first candidate is always selected. With `pri` typed over `printf`, `println` and `print`
  in that order, the popup opens on `printf` and `RET` inserts it.
- **`RET` (`corfu-insert`) inserts the selected candidate and closes the popup.** When the typed
  text is itself a candidate, it shows first and is selected, and `RET` leaves the text as it is
  and breaks no line.
- **`TAB` (`corfu-complete`)** inserts the selected candidate. In a field with no boundaries, as
  a language server's, it then finishes and closes. **`C-g` (`corfu-quit`)** closes and keeps
  the text as typed.
- **Cycling** with the first candidate selected goes round the candidates only, never the
  prompt: `<up>` from the first selects the last.
- **A popup that has just appeared by itself** has the same keys, so `RET` inserts its first
  row at once. One exception: `corfu-auto` opens nothing when the only match is the typed text
  itself. With longer matches beside it, the popup opens with the exact one first and selected.
  Once a popup is open, typing on to a sole exact match keeps it open on that match.
  `completion-at-point` in that case says `Sole match` and opens nothing.

## Decision

- **`RET` is in the popup's layer from the start, as `TAB` is,** and inserts the selected item,
  the first until the selection moves. The popup has one keymap again. The layer that added
  `RET` after a move, and `CompletionPopup::moved`, go.
- **No popup opens with nothing to complete:** with no popup open, an answer whose only match is
  the word as typed (the item's `filterText`, else its label, equal to it) opens no popup. An
  automatic ask then says nothing; `C-M-i` says `Sole match`. So `RET` breaks the line after a
  word typed whole, as in the author's Emacs. An answer that comes while a popup is open, as an
  incomplete list's, opens as before. As amended by [ADR 0379](0379-snippets-in-completion.md)
  (2026-12-30): where the item has more to put in than the word, such as `()`, `C-M-i` puts it in.
- **Public API:** `oso_core::editor::CompletionPopup::moved` is removed. Nothing is added.
  `Editor::open_completion_popup` gives `Err(Some("Sole match"))` for the new case.

## Changes to accepted ADRs

Each passage stays in ADR 0138 as written; what holds now follows it. ADR 0138's status gains
`0236`.

- ADR 0138, "Keys while it is open": "`RET` inserts it only after the selection was moved;
  otherwise it closes the popup and runs `RET`'s command, so an automatic popup never takes a
  newline": `RET` inserts the selected item, the first from the start, as `TAB` does. A popup
  never opens when its only match is the word as typed, so `RET` after a word typed whole
  breaks the line.
- ADR 0138, "Changes to accepted ADRs", on ADR 0008: "`C-n`, `C-p`, `TAB`, `C-g`, and `RET`
  once the selection was moved, are its keys": `C-n`, `C-p`, `TAB`, `RET` and `C-g` are its
  keys.

## Consequences

- An automatic popup now takes the `RET` typed right after three letters and a pause, as Corfu
  does for the author. Typing a word whole and then `RET` still breaks the line when the server
  offers only that word.
- One public method fewer in `oso-core`. The dev `get-state` popup loses its `moved` field,
  which no flow read.

## Alternatives considered

- **Keep `RET` after a move only,** as `corfu-preselect` `prompt` does in part. Rejected: the
  author asked for their Corfu's behaviour. Even `prompt`'s `RET` closes the popup without
  breaking the line.
- **Insert on `RET` but keep opening for a sole exact match.** Rejected: the popup would then
  take the line break after a word typed whole, where the author's Emacs shows no popup.
- **Also move prefix matches ahead of the rest** (`corfu-move-to-front`'s default), preview
  the selected candidate inline, and have `C-M-i` insert the common prefix first. Left out of
  this change: they are separate differences from Corfu, to put to the author on their own.
