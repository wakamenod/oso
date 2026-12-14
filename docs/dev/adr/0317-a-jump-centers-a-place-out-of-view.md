# 0317. A jump centers a place out of view

- Status: Accepted (the author, 2026-12-14, through the orchestrator): every jump to a place
  in a file; `C-u C-SPC` stays as it is; `goto-line` is a jump; a new ADR amending ADR 0040
- Date: 2026-12-14

## Context

[ADR 0040](0040-buffers-loading-motion-and-scrolling.md) scrolls conservatively: after every
command the window moves by the fewest rows that show the primary cursor. For a motion that
is right: the view keeps still while the cursor walks. For a jump it is not. A place reached by
`RET` in a review, `M-.` or a pick from a list of places lands on the window's first or last
row, its context cut off on one side, and the eye has to find the cursor at an edge. The author
reported this for `RET` and `M-RET` in a review (ADR 0122, "Jump to the source") and asked for
the same rule for every jump to a place in a file.

## Decision

- **A jump to a place out of view centers it.** When a jump lands on a place outside the
  window's view, or in a buffer the jump put in the window, the place's row goes to the middle
  row of the window, as `C-l` puts it (ADR 0058), as far as the first row lets it. A place
  already in view, in the buffer the window showed, does not scroll. Sideways, the window
  follows as before.
- **Out of view** is what the conservative follow would have scrolled for: the window follows
  first, and only if that moved its top up or down (its top's offset or its `vscroll`) does it
  center. So a jump is judged by the rows the window shows, wrapped or not, and by pixels where
  blocks or scaled lines stand among them (ADR 0100, ADR 0246); centering uses the same
  `recenter` as `C-l`.
- **A buffer newly shown** is one the selected window did not show as the jump began, or any
  buffer in a window the jump moved to: a visit to another file, one that waits for its file to
  load, or a jump back into a buffer shown before. It centers even when the place would show from the window's top, since the view
  there was never the person's.
- **One place:** `Editor::follow_jump` (the selected window) and `follow_jump_at` (any tiled
  one) in `editor/view/scroll.rs`. Every jump to a place calls it in place of the plain follow,
  before the command ends; the dispatcher's follow after the command then finds the cursor in
  view and does nothing.
- **The jumps it covers:**
  - Every visit at a place (`Editor::request_visit_at`): `RET` and `C-u RET` in a review to
    the checkout's file, `RET` in a git status, blame or pull request buffer, a project search's
    hit, a session's transcript's file; and `M-.`, `lsp-find-implementation` and a pick from
    the list of places (`M-?`), through `xref_visit`.
  - The history of jumps: `M-.` in the same file, `M-,` and `C-M-,`.
  - `jump-to-register` and `pop-global-mark`, newly shown when they switch buffers.
  - `imenu`, the `C-.` list of marks and `RET` on a line of a buffer's search
    (`go_to_keeping_mark`).
  - `goto-line` (`M-g g`) and `consult-goto-line` (`M-g M-g`), and so the agent channel's
    `open` at a line, which runs `goto-line`; a buffer `open` newly showed centers too.
  - A review's side shown by `M-RET` or `C-u RET`, always newly shown, as its text was just
    put in.
- **The jumps it leaves:** avy's jumps (ADR 0116), whose targets are on screen; isearch, which
  follows its matches its own way (ADR 0082); `M-<` and `M->`, `C-u C-SPC` and `C-x C-x`,
  motion by defuns, paragraphs and sentences, `C-v` and `M-v`, and the mouse, which move
  rather than jump; a prompt's preview, which has its own region; a review's files pane's own
  cursor; a view a restart puts back (`restore_positions`); and the other window of a pair,
  which follows the window that jumped as before (ADR 0122).

### Tests

- `editor/view/jump_landing_tests.rs`: a place in view stays; one above or below lands in the
  middle row; a buffer newly shown centers a place near the top as far as the first row lets
  it; a cursor followed only sideways keeps its rows; and the same in a wrapped buffer and past
  a block, by pixels.
- The paths: a visit at a place and one that waits for its file (`visits/tests.rs`), `M-,`
  back out of view and into another buffer (`servers/jumps/tests.rs`), `jump-to-register`
  (`registers/tests.rs`), and `goto-line` and `consult-goto-line` through the dispatcher
  (`dispatch/screen_tests.rs`).
- No end-to-end flow: the change is in the editor's state, which the unit and scenario tests
  reach; it is checked in the running app for `RET` and `M-RET` in a review and for `M-.`.

## Changes to accepted ADRs

The passage stays in its ADR as written; what holds now follows it. ADR 0040's status gains
`amended by 0317`.

- [ADR 0040](0040-buffers-loading-motion-and-scrolling.md), "Scrolling": "After every command,
  the dispatcher scrolls the selected window by the fewest rows and columns that show the
  primary cursor, as Emacs's redisplay does. Commands do not scroll for it." Now: so it does
  after a motion; a jump to a place follows first, centered on a place out of view or in a
  buffer newly shown, as this ADR says.

## Consequences

- `Editor::follow_jump` joins the public API, for the host's jumps: a review's side, `goto-line`
  and the agent channel's `open`.
- A jump costs one `recenter` more, which wraps at most a window's rows around the cursor: no
  work beyond the view.
- A test that used `M-g g` only to move the cursor far now sees it centered; one that wanted
  the conservative follow moves by lines instead (`dispatch/screen_tests.rs`, `C-M-L`).

## Alternatives considered

- **Centering at every call site:** a dozen places to keep in step, and the next jump would
  forget it. One function that each jump calls in place of the follow keeps the rule in one
  place.
- **Judging "out of view" before the cursor moves,** by the place's row against the top: right
  for plain rows, but it would repeat the follow's rules for wrapped rows, blocks, scaled lines
  and a preedit. Following first and looking at whether the top moved reuses them.
- **A margin instead of the middle,** scrolling so a few lines show past the place: still puts
  the place near an edge, and is not what the author asked for.
- **Centering always, in view or not:** a jump to a line already on screen would move the
  whole view, which is what the conservative follow is there to avoid.
