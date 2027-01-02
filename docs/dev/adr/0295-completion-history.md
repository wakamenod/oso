# 0295. The completion popup puts items chosen before first

- Status: Accepted, amended by 0383
- Date: 2026-12-13

## Context

The completion popup at point ([ADR 0138](0138-language-servers.md), steps 9 and 9b) shows a
server's items in the server's order: by `sortText`, else the label, as the protocol says, then
as they came (`oso-lsp/src/protocol/completion.rs`), the word typed matched by ADR 0076's
matcher, an exact match first and the items that start with the word before the rest
(`complete.rs`, `complete/front.rs`).

ruby-lsp 0.26 gives no `sortText`. Its answer for `Array.` holds 72 methods, `new` among them,
so oso sorts them by label, and the popup opens on `<`, `<=`, `<=>`, `==`, `===`, `>`, `>=`,
`[]`, `alias_method`, `allocate`, with `new` far below. The author asked on 2026-12-13 that the
methods one uses come first, as in their Emacs, and that this survive restarts.

What other editors do, from their public sources:

- **eglot** (`lisp/progmodes/eglot.el`, `display-sort-function`) sorts by `sortText`, so with
  none it keeps the server's order: `yaml_tag`, `>`, `>=`, … for ruby-lsp.
- **VS Code** sorts by `sortText`, else the label, as oso does, and selects the item chosen
  last for the same prefix (`editor.suggestSelection`, `recentlyUsed` by default).
- **corfu-history** (`extensions/corfu-history.el`) replaces Corfu's sort: candidates in the
  history first, scored by recency with repeats counting more, decaying with age; the rest
  after them by length, then text. One global history, recorded when a candidate is inserted,
  kept across sessions with `savehist-mode`.

No server data puts `new` first; what the person chose before does.

## Decision

The popup puts the items the person inserted before first, by recency and frequency, one
history per major mode, as `corfu-history` does with Corfu's defaults; the rest keep the order
they have now. It is always on. The history is kept in oso's state directory, so it survives
restarts and is shared by the instances of the same user.

### What is recorded

- An item's **label**, and nothing else of it (no detail, no text it inserts, no file, no
  position), when it goes in from the popup: by `RET` or `TAB`, a click on its row, or as the
  previewed row under another key (ADR 0238), which all go in through
  `Editor::completion_popup_insert`. Nothing when the popup closes with nothing inserted, nor
  for the common prefix `TAB` puts in while the matches share one.
- With the buffer's **major mode**, by the name its modeline shows (`Ruby`, `Rust`). The file
  can hold names no build of oso knows, so a name is kept by its shape alone: at most 32 bytes,
  no control character.
- Never from a buffer that **may hold secrets**: the popup does not open there, and the record
  checks it again, as the buffer may have been judged secret since the popup opened.
- Only the person's inserts: the agent channel sees nothing of the popup (ADR 0138, Q8) and
  inserts nothing from it.
- A label longer than `COMPLETION_LABEL_MAX` (128 bytes), or holding a control character, is
  not recorded.

### Score and order

- Each history keeps its last `COMPLETION_HISTORY_LENGTH` (100) inserts, the newest first, repeats kept,
  as Emacs's `history-length` and corfu-history with `history-delete-duplicates` nil.
- An entry's score is its newest place in the history (0 the newest), lowered by
  `round(10 * exp(-i / 100))` for each older repeat at place `i` (corfu-history's
  `corfu-history-duplicate` 10 and `corfu-history-decay` 10). Lower comes first; a tie keeps the
  order the popup had. The newest entry is always first.
- The order: an exact match of the word typed stays first, as now; then the matching items in
  the history, by score; then the rest as now, those starting with the word first, then the
  server's order. With no word typed, as after `.`, the history leads.

### The file

- **Where:** `completion/completion-history` in the per-user state directory, so
  `OSO_STATE_DIR` moves it with the rest. A directory of its own, as `browser/` and `org/`
  are, because the agent channel's list of files it never opens knows a file by its name and
  its directory's, and the state directory's own name is whatever `OSO_STATE_DIR` says.
- **Format:** the first line `{"version":1,"cleared":<ms>}`, its version and its last clear,
  then one JSON object a line,
  `{"mode":"Ruby","label":"new","at":1765600000000}`: an insert, with when it was made in
  milliseconds since the epoch, always later than every one this instance knows, as
  `prompt-history`'s stamps. The newest first.
- **Bounds:** at most 100 inserts a mode, at most `COMPLETION_HISTORY_MODES` (64) modes, the
  least recently used dropped first, and at most `MAX_BYTES` (1 MiB) in all, which 64 × 100
  lines of a 128-byte label stay under; past it the oldest lines are not written. A line past
  those, or one that holds no whole entry, or a mode or label the record would not keep, is
  left out, and only how many were is logged.
- **Private, whole or not at all:** read and replaced as `sessions` and `prompt-history` are,
  with `sessions::record`'s helpers: only in a private directory, only a regular file of this
  user's with one name, at most `MAX_BYTES`; replaced whole through `completion-history.part`
  of mode `0600`, so that the file is whole or as it was.
- **Not on every insert:** a thread of its own, `oso-completion-history`, reads the file once at
  start, and writes `QUIET` (2 s) after the last insert, so that a run of inserts writes once.
  A write reads the file first and merges it under `completion-history.lock`, each insert once
  by its mode, label and stamp, so that no instance loses another's. At an exit and at a
  restart's start it writes what waits at once, within `flush_records`' `FLUSH_WAIT` (1 s).
  The lock, held for a write only, is `sessions::record::lock_file`, which the prompt
  history's file now shares.
- **A file it cannot read** (another user's, not a regular file, past `MAX_BYTES`, of another
  version, in a directory that is not private) is never replaced: the history is then in memory
  only for this run, and the echo area and the log say why once, with nothing of what it
  holds.
- **The UI thread never waits** but at an exit or a restart's start. Until the file is read, the
  popup orders by what this instance recorded; once read, the two are merged.
- **The agent channel** never opens, changes or saves the file, by any name a link gives it, in
  any build: it joins `app::agent::sites`' files the person keeps for themselves, as a planted
  history would steer which item `RET` inserts. A process of the same user can still read and
  write it, as it can the other state files.
- **No log:** a label reaches no log and no message; `Debug` gives counts.

### Clearing it

- `M-x completion-history-clear` takes every mode's history out of this instance's memory and
  out of the file, at once, in the form of `native-prompt-history-clear` (ADR 0165): the file's
  first line keeps when it was cleared, and a merge drops every insert stamped at or before
  that, so that another instance does not write back what was cleared. Its echo area says it
  was cleared. A file that cannot be read is not replaced by a clear either; the clear then
  holds for this instance's memory, and the echo area says the file was left as it was.
- It is `Reach::Person` (ADR 0085): it changes what the person keeps, so no agent runs it.

### Dev, tests and restarts

- A dev or e2e instance runs with a scratch `OSO_STATE_DIR`, so it reads and writes its own
  `completion-history`, never the author's. Unit tests of the file use temporary directories;
  the popup's order is tested in `oso-core` with a history set in memory.
- `oso-restart` and `oso dev`'s restart need nothing more: the old instance writes what waits at
  the restart's start, and the new one reads the file as any start does. The restart's carried
  state (ADR 0090) does not change.

### Where the code goes

- `oso-core`, `editor/servers/popup/history.rs`, a private module: the histories in memory, the
  score, the record on an insert, and the reorder, a `pub(crate)` step of `Candidates`,
  `chosen_first`, beside `prefix_first` (`complete/front.rs`). The editor hands the tip crate
  each new insert (`Editor::take_completion_chosen`, a `CompletionChosen { mode, label }`),
  and takes each mode's labels, the newest first, from the history the tip crate holds with
  its stamps (`Editor::set_completion_history`): new public API of `oso-core`, in its API
  snapshot, with the bounds and the two checks of a mode and a label the file's reading
  shares. `ServerRequest::ClearCompletionHistory` asks the host to clear.
- The tip crate: `app/completion_history.rs`, the thread and its jobs (as
  `sessions/hosting/native/prompt_history.rs`), `app/completion_history/history.rs`, the
  stamped inserts, their merge and their clear (as `sessions/prompt_history.rs`), and
  `app/completion_history/file.rs`, the file's read, parse and write (as
  `sessions/prompt_history/file.rs`). The command is in `commands/lsp.rs`. No crate, crate
  edge or layer changes.
  *Since 2027-01-02* the thread, the merge, the clear and the file's reading and writing are in
  `app/stamped/`, for other histories to share; `app/completion_history` has what is this
  history's own. The file did not change.

## Consequences

- After one `Array.new`, the next `Foo.` puts `new` first if `Foo` answers it, in this instance,
  in another one, and after a restart.
- A one-off insert leads at once and fades as others are chosen: recency weighs most.
- The order depends on what was inserted before, so the same answer can show in two orders.
  Tests set the history first.
- The file holds identifiers the person chose in code, by mode, in clear text: `security.md`
  says so beside `prompt-history`. It holds nothing from a buffer that may hold secrets.
- Cost: on each open and each narrowing, one hash lookup per matching item, over at most
  the popup's items; the score table of a mode, at most 100 entries, is rebuilt on the first
  open after an insert. One write at most every 2 s while inserting, at most 1 MiB.
- Docs: `docs/dev/security.md` (the file, beside `prompt-history`), `docs/user/daily-use.md`
  (the popup's order, and where the file is), `docs/dev/ui.md` (the popup), ADR 0138's status.

## Alternatives considered

- **In memory only, as the minibuffer's histories:** no file to write, but a restart loses it;
  the author wants it kept.
- **Carried over a restart (ADR 0090) instead of a file:** a restart only, not a quit, and it
  would change the carried state's format.
- **Operators after identifiers when no word is typed:** cheap, but `new` still shows past row
  10 for `Array.`. It can come later on top of this.
- **Keeping the server's order when it gives no `sortText`,** as eglot: ruby-lsp's order puts
  `yaml_tag` first, no better.
- **One global history,** as corfu-history: a label chosen in one language would lead in
  another. The author chose one per mode.
- **A switch to turn it off:** the author chose none; `completion-history-clear` empties it.
