# 0309. A subagent's calls under its call, failed calls open, and one "waits on you"

- Status: Accepted (the author, 2026-12-13, through the orchestrator): each answer as
  recommended. Amended by 0327 (2026-12-20): the rows in its sketches have columns.
- Date: 2026-12-13

## Context

The author asked for more of romacs' agent UI (2026-12-13, through the orchestrator). From the
survey's `02-chat-approval.png`: a subagent's calls hang under its card; a failed call shows its
first error lines at once; and a line says `⚠ waits on you: <keys>` while the session waits on
the person. romacs is GPL-3.0, read for ideas only.

In romacs, a subagent's card is a row with the subagent's title and model, and its calls hang
under it on a `│` rule. A failed call is red with `✗`, and its first output lines show under it,
then `... N more lines · RET shows all`. The divider above the composer says
`⚠ waits on you: C-c C-y allow · C-c C-d deny · C-c C-p goes to it`.

### What oso does today

- **A subagent's messages are rows one level deeper,** with oso's `│ ` guide in their first
  columns (`crates/oso/src/sessions/native/rows.rs:16-18`, `:355`, `:435`; `render.rs:58-59`,
  `:204`). But **rows are only appended** (`rows.rs:335-352`; `rows/changes.rs:10-18`: `Added`
  at the end, `Changed`, `Grew`). So a subagent's calls stand wherever they arrive, after
  whatever the main thread or another subagent did meanwhile. Two subagents run in parallel
  interleave their rows, each with the same `│`, and nothing says which is whose.
- **The Agent call's row** shows the subagent's live progress line while it runs
  (`render/tools.rs:71-78`). Its result is the subagent's report.
- **A failed call** is one folded line, `✗ $ Bash · cargo clippy · error`
  (`render/tools.rs:57`, `:324`). `TAB` opens it to its input and the first `RESULT_LINES` = 12
  lines of its result (`:31`, `:459-466`).
- **What Claude or a tool says is dim** on a row, and oso's words are not, so a result cannot
  spell an outcome as oso says it (`render/tools.rs:9-11`).
- **A finished turn folds to one line** that counts what it did, `1 denied` among it
  (ADR 0200; `render.rs:286-329`).
- **A request that waits** has a block at the transcript's end, with an amber title band
  `⚠ Bash asks to run`, and a docked line with the keys as chips:
  ` y  allow   n  deny   N  deny, saying why   RET  its input   i  write`. Where point is not,
  it says `Bash asks to run   C-c C-j  answers it` (ADR 0182, "The line"). ADR 0304
  (proposed) adds `⚠ waits on you · C-c C-j goes to it` to the composer float's top edge while the line
  stands under the float with a draft (ADR 0308).

## Decision

### 1. A subagent's calls under its call (Q1, Q2)

- **A subagent's rows are part of its Agent call's row,** drawn under the call's line with the
  `│ ` guide, in the order they came. They no longer stand where they arrived. The call's row
  is found by the `parent_tool_use_id` the stream gives (`wire.rs:174`), as a result is found by
  its call's id. A message whose parent is unknown stays a row of its own, as today.
- **So the rows stay append-only:** a subagent's event is a `Changed` of its call's row, which
  redraws that row alone. No row is put in above another, and the tail's places (ADR 0182)
  move only by the row's growth, as a streaming reply's do.
- **While the subagent runs,** its call's row shows its line, its progress, and its last 3
  nested lines (calls, or its reply's last line), with `… 9 earlier` above them:

  ```
  ▾ ◆ Agent · Explore the auth flow · 11 tools · 40s
    │ … 8 earlier
    │ ≡ Read src/auth/session.rs · 120 lines
    │ / Grep "refresh_token" · 6 matches
    │ … $ Bash · cargo test auth
  ```

- **When it ends,** the row folds to its line, `▸ ◆ Agent · Explore the auth flow · 11 tools ·
  1 failed · 1m 04s`. `TAB` opens all its nested rows, each folding on its own as today, and
  the report under them.
- **A nested call still folds, groups and fails** by the same rules as the main thread's. The
  read group (`Read ×3`) groups within one subagent only.
- **Counting** is unchanged: ADR 0200's folded line counts a subagent's calls in its call's
  (`rows/turns.rs:20-24`).
- **Cost:** a subagent's event redraws one row of at most 5 lines while it runs. Opened after
  it ends, the row holds all its calls, drawn once.

### 2. Failed calls open (Q3)

- **A call that failed** (`ToolState::Failed`: its result is an error) shows its first 4 result
  lines under it at once, dim, as `TAB` would, then `… 18 more lines · TAB shows all` in oso's
  face. Its row is drawn open as it fails. `TAB` folds it as usual.
- **Not opened:**
  - a call the person interrupted or denied (its row already says why: `denied`, the person's
    reason, or `interrupted`);
  - a call that names a path outside the session's directory, or one that may hold secrets
    (`rows.rs:19-24`): it stays folded, as its output may be what the person keeps out of
    view;
  - a failed call inside a subagent while the subagent runs: its line shows `✗` among the last
    3 lines, and opens with the rest.
- **When the turn folds** (ADR 0200), its failed calls fold with it. The folded line already
  says `1 failed`, and `TAB` opens the turn with them still open.

### 3. One "waits on you" (Q4)

oso already shows romacs' line: the request's block and its docked line, with keys. What
changes is that the same words open it in every place, so that the person learns one phrase:

- Amended 2026-12-19 by ADR 0308's "A request in the row, as amended": the request's line says
  `⚠ Bash asks to run` and the keys that answer, in the composer's float, and nothing is said on the
  float's edge.
- **The request's line,** where point is not: `⚠ waits on you · Bash asks to run · C-c C-j
  answers it`. Where point is, its keys are unchanged.
- **The composer float's top edge** (ADR 0304, 0308) says `⚠ waits on you · C-c C-j goes to it`.
- **ADR 0307's workers strip** marks the worker `⚠` with its reason.
- **`*Spaces*`'s reason line** keeps its own words. A row says which session it is, and
  `waits on you` would add nothing there.

## Questions for the author (recommended answer first)

1. **Where a subagent's calls go.** (a) Under its call, as part of its row. (b) As today, where
   they arrive, with the guide naming the subagent (`│ Explore ·`). This is cheaper, but parallel
   subagents still interleave.
2. **While a subagent runs.** (a) Its last 3 lines under its call. (b) All of its lines, open, as
   romacs shows them. (c) Only its progress line, as today; its calls open on `TAB`.
3. **Failed calls.** (a) Open with their first 4 lines, except interrupted, denied, outside or
   secret paths. (b) Open with up to 12 lines. (c) As today, folded.
4. **The words "waits on you".** (a) The request's line and the composer's edge open with them.
   (b) Keep each place's words.

### Answers (the author, 2026-12-13, through the orchestrator)

1. (a) A subagent's calls go under its call, as part of its row.
2. (a) While it runs, its last 3 lines show.
3. (a) Failed calls open with their first 4 lines, except interrupted or denied calls, calls on
   paths outside the project or that may hold secrets, and a running subagent's failed call.
4. (a) "⚠ waits on you" opens the request's line and the composer's edge.

## Changes to accepted ADRs

- **ADR 0165, "The rows' look"** (a subagent's messages are rows one level deeper): they are
  part of their call's row, under its line.
- **ADR 0182, "The line"** (`Bash asks to run   C-c C-j  answers it` where point is not): it opens
  with `⚠ waits on you · `.
- **ADR 0200:** a subagent's nested rows fold with its call's row, and a turn's failed calls are
  open inside it.
- **native-sessions-ux.md, proposal 5** ("its own calls are folded one level under it"): open
  while it runs (the last 3) and folded once it ends.

## REVIEW.md gates

- **The agent channel:** none. The transcript is withheld from agents (ADR 0294, ADR 0182).
- **Not touched:** the control socket, dependencies, `unsafe`, process spawning, file writing,
  the trust model.
- **`just public-api`:** none. This is the tip crate's `sessions::native`.

## Pull requests

1. **Failed calls open:** the rule and its exceptions in `render/tools.rs` and `rows.rs`. Unit
   tests and snapshots. This is small and can go first.
2. **Nested rows:** a subagent's messages kept in its call's row; the running tail and the end's
   fold; parallel subagents. Unit tests over recorded streams with two parallel subagents, and
   `fuzz_tests.rs` gains nested events.
3. **The words:** the request's line and ADR 0304's edge share one constant.
4. **Docs:** `docs/user/sessions.md`, `docs/dev/native-sessions-ux.md`.

## Verification without window runs on the MacBook

- **Unit tests** over recorded streams, made up as the fixtures are
  (`sessions/native/fixtures`): two subagents in parallel stay under their own calls; a message
  with an unknown parent stays apart; a failed call opens, and each exception stays folded.
- **Text-grid snapshots** of a turn with a running subagent, an ended one, and a failed Bash.
- **The fuzz test** keeps its invariants with nested events: every row is drawn once, and the
  tail's places hold.
- **e2e** with the fake `claude` (CI or `just e2e-remote`): a fake subagent's calls read from the
  transcript's text over the dev socket sit under its call.

## Consequences

- Parallel subagents read as separate stories, and their calls no longer clutter the main
  thread's order.
- A failure's cause is on screen without a key. Turns with many failing calls grow longer, which
  the turn's fold bounds once it ends.
- A subagent's call row can be long once opened. It is drawn once, not on every event.

## Alternatives considered

- **Inserting rows under the call** as they come: it changes rows' indices mid-buffer, which the
  folds, the tail's places and point all depend on (`rows/changes.rs`).
- **A subagent's calls in a buffer of their own:** one more buffer to open for each subagent.
- **Opening every result:** the transcript would be mostly output. Failures are what the person
  looks for.
