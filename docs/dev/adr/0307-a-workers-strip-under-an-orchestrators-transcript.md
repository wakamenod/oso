# 0307. A workers strip under an orchestrator's transcript

- Status: Accepted (the author, 2026-12-13, through the orchestrator): each answer as
  recommended. "ADR 0306's detail" is a worker's word, by ADR 0306's "At the right edge, as
  amended" (2026-12-20). Amended by 0352 (a worker's row may say `report N`; built for `*Spaces*` 2026-12-28, the
  strip is not built yet).
- Date: 2026-12-13

## Context

The third of the four agent UI items the author picked from the romacs agent UI survey
(2026-12-13). See ADR 0304 for the set.

In romacs, a chat with live workers (delegated sessions, its harness's subagents, background
commands) lists them just above the composer, under `Threads (N)`, each with a moving mark, its
title and its state. The chat's actions menu numbers them `1` to `9` to open one.

### What oso does today

- **Workers show only in `*Spaces*`,** nested under the session that started them (ADR 0140).
  In an orchestrator's transcript they appear only as its `SendMessage` rows and the peer
  messages' rows (ADR 0200).
- **Who is whose:** `Hosted.parent` (`crates/oso/src/sessions/hosted.rs:61`) is set by the
  start tools. A space's record holds its current and earlier orchestrators, found by
  `live_orchestrator` and `orchestrator_of` (`app/sessions/spaces/orchestrator.rs:340-360`).
  ADR 0302 (accepted) defines a worker as a hosted session whose `parent` is an orchestrator of
  its space, current or earlier. Its wake goes to the current one.
- **The to-do strip** is the `Strip` dock, `*todo: NAME*`: one line folded, or up to
  `OPEN_ROWS` = 6 rows opened by `C-c C-t` (`sessions/native/todo.rs:1-18`, `:32`;
  `app/sessions/hosting/native/todo.rs:1-15`). It is internal, read-only and withheld from
  agents (`:168-175`).
- **Docks:** `DockSlot` has `Strip`, `Card` and `Composer` (`oso-core/src/window/dock.rs:11-18`,
  ADR 0170). The strip gives up rows first in a short host.
- **Showing a session:** `sessions-show` shows a `*Spaces*` row's session in the window selected
  last (`commands/agent_sessions/list.rs:62-67`).
- **Keys:** no plain digit, and no `C-c` digit, is bound in a transcript or a composer. Only
  `M-0` to `M-9` are bound, to `digit-argument` (`bindings/prefix.rs:10-19`).
- **ADR 0302's wakes:** the queue holds at most one wake per orchestrator, which joins the ends
  that come while it waits. It may wait past the rates (`wake waits Nm`), or because wakes are
  off.

## Decision

### Where

- **The `Strip` dock gets a second section:** the strip's buffer holds the to-dos (if any) and
  then the workers (if any). The dock, its slot and its place stay as they are, so `DockSlot`
  does not change (Q1).
- **Which sessions have it:** a native session with at least one worker that is not archived.
  - **Workers** are hosted sessions whose `parent` is this session.
  - For the space's current orchestrator, workers also include those whose `parent` is an earlier
    orchestrator of the space, as ADR 0302's wakes count them.
  - A TUI session has no docks, so its workers stay in `*Spaces*`.

### Folded: one line

```
▸ Workers 4 · ⚠1 ▶2 ✓1 · wake waits (2 ended) · C-c C-t list
```

- **The count and the state rollup** use `*Spaces*`' marks and faces (`sessions/list/marks.rs`),
  most urgent first: waits on you, failed, working, then done or idle, then stopped.
- **The wake part** (ADR 0302), only when one applies: `wake waits (N ended)`; `wake waits 4m`
  past the rates; `wakes off` for this orchestrator.
- **With the to-dos**, the folded strip is two lines: the tasks, then the workers.

### Opened: a row per worker

```
▾ Workers 4 · wake waits (2 ended)                     C-c C-t fold
  1 ⚠ docs-pass     Bash asks to run                         1m
  2 ▶ fix-login     Bash · ctx 72%                           3m
  3 ▶ api-tests     thinking · ctx 31%                      40s
  4 ✓ lint-pass     ended · in the wake                     12m
```

- **Each row:** its number, its mark, its name (ADR 0155's clean name), then its reason if it has
  one, else ADR 0306's detail, then its age. A TUI worker shows its state word alone.
- **`in the wake`** marks a worker whose end the waiting wake holds.
- **The numbers are stable:** workers are numbered in the order they started, so a number does
  not move under the person's fingers as states change. The marks carry the urgency (Q3).
- **At most 9 rows.** More workers end with `… 3 more · C-c C-p sessions`. Only rows that are
  shown have a number.
- **Rows:** opened, the strip holds at most 12 rows, as the card does (ADR 0170): the tasks keep
  up to 6, and the workers up to 10, their head among them. When both are opened and need more
  than 12, the tasks fold to their head first.
- **The marks stand still** in the strip: a spinning mark would rewrite the strip's text 8 times
  a second. ADR 0304's top edge of the composer's float carries the session's one spinner.

### Keys (Q2)

- **`1` to `9`** in the transcript and in the strip, and **`C-c 1` to `C-c 9`** in the composer,
  show worker N. They are free in those keymaps today.
- **`RET`** on a worker's row in the opened strip shows that worker.
- **Showing a worker** puts its transcript (or terminal) in another window, and selects it. With
  one window it splits as `C-x 4 b` does. The orchestrator stays in view (Q4).
- One command, `native-session-show-worker` (`Person`), takes N from the key that ran it, or
  from the row at point.
- `C-c C-t` opens and folds the whole strip, as it does now.

### Updating it

- The strip is written again when a worker's mark, reason, detail or age (to the minute) changes,
  when one starts or is archived, and when the wake's part changes. Text the same as last written
  is not written again, as the to-do strip does today. It is written only while a window shows
  the orchestrator.

### What agents see

The strip's buffer is internal, read-only and withheld from agents, as the to-do strip's is. Its
docked window is left out of `screen` and `state` (ADR 0294). What it shows is oso's own:
cleaned names, oso's state words, cleaned tool names. No worker's text enters it. The
orchestrator itself already learns its workers' states through `session_list`, `session_state`
and ADR 0302's wake, so the strip gives agents nothing new.

## Questions for the author (recommended answer first)

1. **Where the workers go.** (a) A second section of the existing strip: no new dock slot and no
   change to `oso-core`'s public API. (b) A dock slot of their own, `DockSlot::Workers`: an
   `oso-core` public API change, approved again under ADR 0170's signatures.
2. **The digit keys.** (a) `1`–`9` in the transcript and the strip, `C-c 1`–`C-c 9` in the
   composer. (b) Only through a menu (`C-c ?` and a digit), as romacs does: one key more each
   time.
3. **Numbering.** (a) Stable, by start order. (b) By urgency, as romacs' board sorts: the
   numbers move as states change.
4. **Where a worker shows.** (a) In another window, keeping the orchestrator in view. (b) In the
   window selected last, as `sessions-show` does from `*Spaces*`.
5. **Workers of workers.** (a) Not listed: a worker's own workers are under it in `*Spaces*`,
   and in its own strip. (b) Nested under their parent in the strip.
6. **Opened or folded at first.** (a) Folded, opened by `C-c C-t`. (b) Opened while any worker
   waits on the person.

### Answers (the author, 2026-12-13, through the orchestrator)

1. (a) A second section of the existing strip; `DockSlot` does not change.
2. (a) `1`–`9` in the transcript and the strip, `C-c 1`–`C-c 9` in the composer.
3. (a) Stable numbers, by start order.
4. (a) In another window, keeping the orchestrator in view.
5. (a) Workers of workers are not listed.
6. (a) Folded at first, opened by `C-c C-t`.

## Changes to accepted ADRs

- **ADR 0170, "A docked window"** (the `Strip` slot holds the to-do strip) and "Rows" (the strip
  at most 6 rows): the strip also lists the session's workers, and opened it holds up to 12 rows.
- **ADR 0165, part 3e, the to-do strip** (shown while the list has an item): the strip shows
  while the list has an item or the session has a worker. `C-c C-t` opens and folds both
  sections.
- **ADR 0302, "It shows as a row":** a waiting wake is also shown in the orchestrator's workers
  strip, with the ends it holds.

## REVIEW.md gates

- **The agent channel:** none. The strip is withheld, the new command is `Person`, and no tool
  changes.
- **Not touched:** the control socket (the dev socket lists the strip's docked window as it
  lists every docked window, ADR 0170), dependencies, `unsafe`, process spawning, file writing,
  the trust model.
- **`just public-api`:** none with Q1 (a).

## Pull requests

1. **The section, pure:** the folded line and the opened rows from typed facts (workers, marks,
   reasons, details, wake), their cuts and faces, numbering, and the 12-row share with the
   tasks. Unit tests and text snapshots, in `sessions::native::workers` (a new private module
   in the tip crate).
2. **The app:** finding the workers (with ADR 0302's earlier orchestrators), the strip's buffer
   holding both sections, when it is written again, `native-session-show-worker` and the keys.
3. **The wake's part,** after ADR 0302's step 2: `wake waits`, `in the wake`, `wakes off`.
4. **Docs:** `docs/user/sessions.md`, the orchestrator's keys.

## Verification without window runs on the MacBook

- **Unit tests:** each state's row, the rollup's order, more than 9 workers, the 12-row share,
  stable numbers as states change, the wake's parts, a TUI worker, and earlier orchestrators'
  workers counted for the current one only.
- **Text-grid snapshots** of a session with to-dos and workers, folded and opened.
- **Key tests:** `3` in the transcript and `C-c 3` in the composer show worker 3 in another
  window; a digit with no such worker says so in the echo area.
- **e2e** with the fake `claude` (CI or `just e2e-remote`): an orchestrator starts two fake
  workers; the strip's text, read from the dev socket, lists them, and `2` shows the second.

## Consequences

- An orchestrator's window shows its workers' states where the person reads and writes, and a
  worker is one key away.
- The strip can grow to 12 rows. It is still the first dock a short host gives up.
- Digits in a transcript now do something. A person who types into the transcript by mistake
  shows a worker, rather than getting a read-only error.

## Alternatives considered

- **Rows in the transcript's tail** (romacs' `Threads (N)`): they scroll away, and they would
  rewrite the transcript's buffer on each worker's change.
- **A floating list on a key:** it is not seen until asked for, which is what `*Spaces*` already
  offers.
- **Subagents and background commands as workers** (romacs): the CLI's subagents already show on
  their `Agent` row (`render/tools.rs:71-78`), and oso sees no background command of the CLI's.
