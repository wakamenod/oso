# 0306. A second line on `*Spaces*` rows: what runs, the model and the context

- Status: Accepted (the author, 2026-12-13, through the orchestrator): each answer as
  recommended; "At the right edge, as amended" (2026-12-20); amended by 0140 (a narrow row,
  2026-12-21)
- Date: 2026-12-13

## Context

The second of the four agent UI items the author picked from the romacs agent UI survey
(2026-12-13). See ADR 0304 for the set.

romacs' board gives every session two lines: a state mark, the title and a time; then, dim, the
project, the state word or the tool running, the workers' rollup, the model and the context's
share.

### What oso does today

- **A session's row** in `*Spaces*` is its open mark, its indent and guides, a state mark (which
  spins while it works), its label cut in the middle, its place where there is room, and its age
  at the right edge (`crates/oso/src/sessions/list/row.rs:1-5`, `:64-152`).
- **A second line, its reason,** shows only where the person has something to do: needs input or
  failed (the recap), not resumed, nested sessions needing input, or a state that may be old
  (`row.rs:173-205`; ADR 0140).
- **The age** counts from the state's start (`app/sessions/watch.rs:412`), so while a session
  works it is already the turn's running time, in whole units (`45s`, `3m`;
  `sessions/list.rs:529-534`).
- **The rows' data** is `Entry` (`sessions/list.rs:74-108`), built from the hosted table at
  `app/sessions/watch.rs:409-443`. It has no model, context or tool.
- **A native session knows these already.** `StatusLine` keeps the model that answered last, the
  context the last answer read, and each model's window
  (`sessions/native/status.rs:88-108`). The modeline note shows them as `Haiku 5.5 · default ·
  ctx 3% · …` (`status.rs:1-6`). Its rows know which tools run (`render/tools.rs:235`).
- **A TUI session** is the CLI's terminal. oso reads its screen for state and a recap, but not
  its model or context.
- **The pane** is 44 columns unless `[sessions] pane_width` says otherwise, from 24 to 80
  (`sessions/width.rs:1-12`).
- **`*Spaces*` is withheld from agents:** its recaps are sessions' screen text
  (`app/sessions/watch/view.rs:8-10`, `:142-154`).

## Decision

### The line

A native session's row may have a dim second line under its label, in the reason's place:

```
▶ fix-login                       3m
    Bash · opus-4-5 · ctx 72%
⚠ docs-pass                       1m
    Bash asks to run
✓ api-tests                      12m
```

- **What it says,** each part once known, joined by ` · `:
  - **what runs:** the same words as ADR 0304's (`Bash`, `Read ×3`, `Agent`, `thinking`,
    `writing`), only while a turn runs;
  - **the model,** as the footer names it, held to ASCII (`wire::status_line::readable`);
  - **the context's share,** `ctx 72%`, in `Face::Warning` from 70% and `Face::DiagnosticError`
    from 90%, as the note's window share is coloured from 70% (ADR 0165, part 3a, amended).
- **The reason comes first.** A session with a reason (needs input, failed, not resumed, nested
  waiting, state may be old) shows its reason, as today, and not this line. What the person
  must act on is never pushed down by detail.
- **The age stays the turn's time.** While a session works, its age at the right edge already
  counts the turn. The line does not repeat it.
- **Cut to the pane's width** from the end: the context's share is kept, then the model; what
  runs is cut first, then dropped. Nothing wraps.
- **Which sessions:** native sessions oso hosts. TUI sessions and sessions run outside oso have
  no line: oso does not know their model or context, and its screen reading guesses state, not
  tools.

### When it shows (Q1)

- **`[sessions] pane_details = "working"`** (default): the line shows under a session that is
  working, or waiting on a request (with its reason). An idle session stays one line, so the
  pane does not double in height.
- **`"all"`:** under every native session that has a known model.
- **`"none"`:** today's pane.
- **`i` in `*Spaces*`** (`sessions-toggle-details`, `Person`) steps through the three for this
  oso. The setting is the start value. `i` is free in the pane's keymap
  (`bindings/agent_sessions.rs:170-201`).

### When it is drawn again

- The list is marked stale, as today, only when a shown line's words change: a tool starts or
  ends, the model or the context's share changes, a session starts or stops working. A turn
  with many tool calls can change it several times a second. Such changes are joined to the
  pane's next frame of the spinner (8 a second, `sessions/spinner.rs:11-12`), so the list is
  rendered at most at the spinner's pace, and only while the pane is shown.
- The data reaches `Entry` as a new field, `detail: Option<Detail>`, built beside `recap` in
  `app/sessions/watch.rs:409-443`. `sessions::list` stays plain data in, text out.

### What agents see

`*Spaces*` stays withheld from agents. The agent channel's `session_state` and `session_list`
give nothing new. An orchestrator learns a worker's state from them and from ADR 0302's wake,
as today.

## Questions for the author (recommended answer first)

1. **Which rows get the line.** (a) Working ones by default, with `"all"` and `"none"` as
   settings and `i` to step through them. (b) Every native session, always. (c) Off by default.
2. **What it holds.** (a) What runs, the model, and the context's share. (b) Also the cost
   (`$0.31`). (c) Also the project or the branch, as romacs' board shows: the tree already
   places a session under its worktree.
3. **TUI sessions.** (a) No line. (b) The terminal's title (`row_title`), which is the program's
   text.
4. **The turn's time.** (a) The age, as today. (b) A finer `1m 32s` on the second line while it
   works: the pane would then be drawn again every second.

### Answers (the author, 2026-12-13, through the orchestrator)

1. (a) Working rows by default, with `"all"` and `"none"` as settings, and `i` to step through
   them.
2. (a) What runs, the model, and the context's share.
3. (a) No line for TUI sessions.
4. (a) The age stays the turn's time; no per-second line.

## Changes to accepted ADRs

- **ADR 0140, the reason's line** (shown only where the person has something to do, or the state
  may be old): a native session may also have a detail line, under the setting. A reason takes
  its place.
- **ADR 0131, the list's model:** `Entry` gains `detail`. The board that ADR 0126 plans is still
  a second renderer of the same model.

## REVIEW.md gates

- **The agent channel:** none. `*Spaces*` is withheld, and no tool's reply changes.
- **Not touched:** the control socket (the dev socket's `*Spaces*` text gains the lines, which
  e2e flows read as text), dependencies, `unsafe`, process spawning, file writing, the trust
  model.
- **`just public-api`:** none. `sessions::list` is in the tip crate.

## Pull requests

1. **The line, pure:** `Detail`, the row's second line, its cut and faces, and the reason's
   precedence. Unit tests and text snapshots in `sessions::list`.
2. **The data and the setting:** `Entry.detail` from the native session, the stale rule joined
   to the spinner's frame, `[sessions] pane_details`, `sessions-toggle-details` on `i`, and its
   help line.
3. **Docs:** `docs/user/sessions.md`, the pane's keys.

## Verification without window runs on the MacBook

- **Unit tests:** the line for each state, the reason's precedence, the cut at 24, 44 and 80
  columns, the context's faces at 69%, 70% and 90%, a model name that is not ASCII, and the
  three settings.
- **Text-grid snapshots** of the pane with working, waiting, idle and TUI sessions.
- **A rate test:** 50 tool starts within one frame render the list once.
- **e2e** with the fake `claude` (CI or `just e2e-remote`): `*Spaces*`' text, read from the dev
  socket, shows `Bash · <model>` while the fake runs a tool, and one line after the turn.

## Consequences

- The pane answers "what is each session doing, on what, how full" without opening a session.
- Working sessions take two lines, so a busy space shows fewer sessions at once. `"none"` and
  `i` give back today's density.
- The pane is rendered more often while tools run, at most at the spinner's pace.

## Alternatives considered

- **A board drawer** (romacs): a second surface beside `*Spaces*`, sorted by urgency. ADR 0126
  plans a board. This ADR gives the existing pane the same facts first.
- **Right-aligned on the first row:** a 44-column pane has no room after the label and the age.
- **The recap as the line** (the CLI's own spinner text from a TUI session's screen): it is the
  program's text, and native sessions have none.

## At the right edge, as amended

Amended on 2026-12-20, the author's choices. Nothing of this ADR was built before. Since
[ADR 0140](0140-a-spaces-pane-with-sections-and-guides.md), "A calm pane, as amended", a session is
one line, and only one that waits for the person, or did not resume, takes a second. So what a
session does goes on its one line, before its age:

```text
 ▾ shop front
   ⠧  fix-login                   Edit · 3m
   ⠧  search-index            Read ×3 · 12m
   ⠧  ⇄ refund-window             Bash · 2m
   ⠧  release-notes          thinking · now
   ⠧  nightly-import                    11m
   ○  dark-mode                          1h
```

(`nightly-import` is a TUI session, so its age is alone.)

What holds now, in place of "The line", "When it shows" and "When it is drawn again":

- **Which rows.** A native session oso hosts, while its state is working. Every other row is as it
  was: a TUI session's and one run outside oso's say their age alone, as oso does not know their
  tools.
- **What it says** is one of oso's own words, never text of Claude's, of a tool or of its server:
  - a tool that runs, from its input's first byte to its result: `Bash`, `Read`, `Edit` (also
    `MultiEdit` and `NotebookEdit`), `Write`, `Grep`, `Glob`, `Web` (`WebFetch` and `WebSearch`),
    `Agent` (also `Task`), `Skill`, and `tool` for any other, an MCP server's among them;
  - `Read ×3` for several under one word, `3 tools` for several words;
  - with no tool running, `thinking` while a thinking block streams, `writing` while a reply does,
    and `compacting` while the conversation is compacted;
  - nothing between two of these.

  Only the session's own calls count. A subagent's are its call's, `Agent`.

  The row above the composer says what runs too
  ([ADR 0327](0327-how-a-conversation-reads.md)), by the tool's own name in up to 24 cells, so an
  MCP server's tool is `server:tool` there. In the pane it is `tool`, as the place is 10 cells wide
  and such a name would be cut to a few letters.
- **It never moves the row.** A working native row keeps a place of 10 cells for the word, full or
  empty, and lays out its name and what follows it beside that place. So a word that comes, goes or
  grows changes nothing to its left. No word is longer than 10 cells (`compacting`, `Agent ×99+`).
  The cost: in a pane of 44 columns a worktree's name of more than about 20 cells is cut in the
  middle while its session works, and a branch beside a name seldom fits.
- **It does not flicker.** A word stays for a second at least, and then the newest takes its place,
  or none; the turn's end ends it at once. A tool that ran for less than that may never be said.
- **A narrow row** gives the place up, whole, where it gives up a state's word today (ADR 0140):
  after the session's own name and the branch, before a pull request, `space X?` and the age.
  Grouped by state, it goes before the space's name too, as only that says where a session runs: at
  44 columns most rows there say their age alone.
  Whether the place fits depends on the row, not on the word: beside a long name it takes a pane of
  about 38 columns, and more where the row is further in, so at 30 most rows say their age alone.
- **The model and the context's share are not in the pane.** The session's own header and footer say
  them.
- **No setting and no key:** `pane_details` and `i` (Q1) are not built, as the words cost no line.

**When it is drawn.** The spinner makes the list again 8 times a second while a working row is in
view, and the words come with it, so they wake nothing more. With `[sessions] spinner = false`, a
changed word makes the list again, at most once a second for each session, and only while the pane
is in sight. No timer runs while nothing works.

**Built in:**

- `sessions/native/doing/word.rs`, a private module in the tip crate: `Word` says the word now due.
  What runs it reads from the turn's rows, by the same code as the row above the composer, and only
  once an event came that may change it.
- `Entry.doing` in `sessions/list.rs`, set beside the recap; its place in `sessions/list/page.rs`.
- No new crate, crate edge, public item or dependency.

A session that came over `oso-restart` in the middle of a call says nothing until its next event.

**What agents see:** nothing new. `*Spaces*` stays withheld, and no tool's reply changes.

### Changes to accepted ADRs

Each passage stays as written; what holds now is above.

- This ADR, Q1 (the line, the setting and `i`) and Q2 (the model and the context).
- [ADR 0307](0307-a-workers-strip-under-an-orchestrators-transcript.md), "ADR 0306's detail": a
  worker's word.
