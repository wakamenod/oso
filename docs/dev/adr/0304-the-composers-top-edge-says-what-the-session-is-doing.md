# 0304. The composer's top edge says what the session is doing

- Status: Accepted (the author, 2026-12-13, through the orchestrator): Q1 by ADR 0308's Q1,
  Q2 to Q4 (a), Q5 (b). Amended by 0327 (2026-12-20): the words are drawn on the row above the
  composer, a running turn's without `working`, and the stop key `stops`. Amended by the
  author through 0355 (2026-12-25): the transcript's marks of what runs turn too; and on 2026-12-26 the
  mark draws as the two arrows of `*Spaces*`.
- Date: 2026-12-13

## Context

The first of the agent UI items the author picked from the romacs agent UI survey (2026-12-13;
romacs is GPL-3.0, read for ideas only). The others are ADR 0305 (what `C-c C-c` does), ADR 0306
(a second line on `*Spaces*` rows), ADR 0307 (a workers strip), ADR 0308 (the composer floats
over the transcript), ADR 0309 (subagents, failed calls) and ADR 0310 (questions in one float).

In romacs, one line between the transcript and the composer changes its words with the session:
an animated run while it works, `⚠ waits on you: <keys>` while something waits, `plan ready: <key>
proceeds` for a plan, `failed` in red. The chat's header adds the turn's running time and the
key that stops it, ticked once a second.

### What oso does today

- **The modeline note says nothing while a turn runs.** It says `starting`, `interrupting`,
  `stopped`, `failed`, `compacting` and how many wait, then the status line
  (`crates/oso/src/app/sessions/hosting/native/note.rs:1-7`, `:66-90`). ADR 0300 moves this
  row to the pane's header without changing its words.
- **The transcript shows a static mark.** A running or streaming tool's row starts with a
  green `…` (`crates/oso/src/sessions/native/render/tools.rs:55-56`). Between two events
  nothing moves. Nothing says how long the turn has run or which key stops it.
- **The tail after the rows** holds what is being sent, a compaction under way, the queue and
  a request's block (`crates/oso/src/sessions/native/tail.rs:20-34`). This text is in the
  transcript's buffer, so it scrolls away when the person reads above it.
- **The composer** is drawn today with two rules, in `Face::Prompt`
  (`crates/oso/src/app/draw/tiled/composer.rs:42-63`). ADR 0308 makes it a float over the
  transcript, in ADR 0299's frame, whose top and bottom edges carry words.
- **Interrupting:** `C-c C-k` in the transcript (`bindings/agent_sessions.rs:55`), and
  `C-c C-k` in the composer when no queued message is being edited
  (`commands/agent_sessions/composer.rs:111-113`).
- **`*Spaces*`' clock** has a spinner of 10 frames at 8 a second and a blink, with one
  deadline, running only while a spinning or blinking row is in view
  (`crates/oso/src/sessions/spinner.rs:1-30`, `sessions/list.rs:26`).
- **What agents see:** a native transcript is always withheld, and the composer is left out
  (`channel/sight.rs:76-93`; ADR 0294). The agent's picture paints over every pixel except the
  gutter and text of a window the agent may read (`channel/picture.rs:2-5`).

## The author's answers (2026-12-13)

Through the space's orchestrator:

- **Q1:** follows ADR 0308's Q1 (b). The words go on the composer float's top edge.
- **Q2 (a):** the mark spins.
- **Q3 (a):** while the float does not show, the note says `working Nm`.
- **Q4 (a):** the tool's name only.
- **Q5 (b):** while idle, the edge says the last turn's `done 4.0 s · $0.02` until the next send.
  This was not the recommendation.

## Decision

### Where

- **The composer float's top edge carries the words** (ADR 0308), at the left, like a legend:
  `╭─ ` then the words, then the edge on to the right corner:

  ```
   ╭─ ⠹ working 1m 32s · Bash · C-c C-k interrupts ─────────────────────╮
   │ ↳ also rename the helper                                           │
   ╰──────── C-c C-c steers · C-u C-u C-c C-c queues · C-u C-c C-c interrupts ─╯
  ```

  The bottom edge's words are ADR 0305's.
- **This costs no row,** as the edge is the float's own. The words are drawn, not text, so they
  never enter a buffer, the undo list or isearch.
- **When the float does not show** (it is hidden, a short host gave it up, or the request's line
  has its place, ADR 0182): the note says `working 3m` in whole minutes (Q3). The header is then
  drawn again at most once a minute.

### What it says

The first that holds, in oso's words and faces only:

| State | Words |
|---|---|
| Starting | `starting…` |
| Interrupting | `interrupting…` |
| Compacting | `⠹ compacting 12s` |
| A request waits, its line under the float (a draft) | `⚠ waits on you · C-c C-j goes to it`, in the request title's face (ADR 0309's words) |
| A turn runs | `⠹ working 1m 32s`, then ` · ` and what runs, then the stop key |
| A steered message not yet read (ADR 0303) | after what runs: `· steered, not read yet` |
| Failed | `failed`, in the error face |
| Idle after a turn, until the next send (Q5) | `done 4.0 s · $0.02`, dim; `interrupted 12s` or `failed 3s` when the turn ended so |
| Ended, no process, or no turn yet | no words: a plain edge |

- **What runs** (Q4) comes from the main thread's rows: the name of the one tool running;
  `Read ×3` for several of one name; `3 tools` for several names; `Agent` for a subagent;
  `thinking` while a thinking block streams; `writing` while a reply streams; nothing between
  events.
  - Only the tool's name is shown, never its target or input, as the request's line shows only
    the name (ADR 0182, "The line").
  - A name is held to ASCII letters, digits, `_`, `-` and `.`, and is cut at 24 cells.
    `mcp__server__tool` shows as `server:tool`. A name that fails the check shows as `tool`.
- **The time** runs from the turn's start, as the tracker's `Working` gives it: `12s`,
  `1m 32s`, `1h 04m`.
- **The stop key** is the composer's binding of `native-composer-cancel` while no queued message
  is being edited, looked up as the placeholder looks up its keys (`placeholder.rs:56-66`). It
  is left out when the key is unbound, or the edge is too narrow.
- **When the edge is narrow,** parts drop from the end in this order: the stop key, what runs,
  the seconds. The state word and the mark never drop.
- **The idle words** (Q5) are the last turn's `result`, as the transcript's turn footer says
  them (`crates/oso/src/sessions/native/render.rs:287`): its time, then its cost once known, joined by ` · `,
  without the footer's counts of denied calls. They go as the next message is sent, steered or
  queued, or as the process ends.
- **Faces:** the mark and the state word in the running face, the rest in `Face::Prompt`, keys
  in the key face the footer uses. The edge itself is in the mode's colour (ADR 0308, Q3).

### Motion and ticks

- **The mark spins** (Q2) on `*Spaces*`' frames and phase (`sessions::spinner`), so the two
  never disagree. It stands still under `[sessions] spinner = false`, under ADR 0299's
  `[ui] motion = false`, and under macOS's "Reduce motion".
- **One deadline** on the event loop drives both the frames and the seconds, and only while a
  window shows a composer float whose edge has words that move. It stops while oso's window is
  occluded, as the pane's clock stops.
- **A tick redraws only the float's top edge:** the words are shaped again for that one row. The
  transcript and its buffer are not touched.

### What agents and sockets see

- **The agent channel sees none of it.** The words are drawn on the composer's float, which is
  left out of `screen` and `state` (ADR 0294), and the agent's picture paints them over by
  default. This holds for orchestrators too: a worker's progress reaches its orchestrator only
  by ADR 0302's wake and `session_state`.
- **The dev socket's `get-state`** gives the words as drawn in ADR 0308's `composer` object, as
  `edges: {top, bottom}`, for e2e flows. It is dev-only.

## Questions

The options as they were put, the recommended first. The answers are in "The author's answers".

1. **Where the words go.** (a) In the composer's upper rule. (b) As a tail part at the
   transcript's end. (c) A row of its own. Answered by ADR 0308's Q1: the float's top edge.
2. **The mark.** (a) It spins on `*Spaces*`' frames, still under the motion settings.
   (b) A static `▶`.
3. **When the float does not show.** (a) The note says `working Nm`, in whole minutes.
   (b) Nothing, as today.
4. **What runs.** (a) The tool's name only. (b) The name and a short target.
5. **The idle edge.** (a) No words. (b) The last turn's `done 4.0 s · $0.02` until the next send.

## Changes to accepted ADRs

- **ADR 0170, as amended by ADR 0308:** the composer float's top edge carries the session's state
  words.
- **ADR 0165, part 3a, the note** ("nothing while it runs"): while the composer's float does not
  show, the note says `working Nm`.
- **native-sessions-ux.md, proposal 21** ("a spinner in the running tool's mark only"): the
  composer's top edge carries the session's one spinner. The transcript's rows keep their static
  marks. *Reversed by the author, 2026-12-25:* the marks of what runs turn with it (ADR 0355, "A
  mark of what runs turns").

## REVIEW.md gates

- **The agent channel:** none. The words are drawn and withheld, as above. A test holds that
  neither `screen` nor `state` gives them.
- **The control socket:** `get-state`'s `composer.edges` (dev builds only).
- **Not touched:** dependencies, `unsafe`, process spawning, file writing, the trust model.
- **`just public-api`:** ADR 0299's float frame (`oso-render`'s `FloatStyle` and `Panel`) gains
  a gap in its edge where the words go. This is a signature change, which goes to the author
  before the snapshot is regenerated. ADR 0305 uses the same gap.

## Pull requests

Built after ADR 0308's PR 2, which draws the float's frame.

1. **The words, pure:** `sessions::native::doing` (a new private module in the tip crate) turns
   the session's state, its rows, its queue and the time into the words and their runs, and cuts
   them to a width. Unit tests only. It can go before ADR 0308.
2. **Drawing:** the edge's gap in `oso-render`, the words on the float's top edge, the deadline,
   the note's fallback, and `get-state`'s `composer.edges`.
3. **Docs:** `docs/user/sessions.md` and `docs/dev/native-sessions-ux.md`.

## Verification without window runs on the MacBook

- **Unit tests:** every row of the table, the idle words going at the next send, the order parts drop in, name cleaning (`mcp__a__b`,
  control characters, 300 bytes), the time's format, and the stop key when rebound or unbound.
- **Scene tests (fake atlas):** the edge's gap and the words' cells at 40, 80 and 160 columns.
  Only the top edge changes on a tick.
- **A text-grid snapshot** of a session with a running tool.
- **Sight tests:** `screen` and `state` give none of the words.
- **e2e,** with the fake `claude`, in CI or by `just e2e-remote`: a turn with a slow tool, read
  through `get-state`'s `composer.edges.top` (`working`, the tool's name, the seconds going up),
  then idle (`done` and the turn's time).
- **`perf-remote`:** key-to-present while a turn runs is within today's thresholds. The tick
  adds under 0.1 ms of UI work a second.

## Consequences

- The person sees, without looking for it, that a turn is alive, for how long, on what, and how
  to stop it.
- One more thing moves on screen while a turn runs. It is a single mark, and the motion
  settings stop it.
- What the line can say is fixed by oso, so Claude's text cannot pose as oso's status.

## Alternatives considered

- **A tail part in the transcript** (romacs' place): it scrolls away, and it rewrites the
  transcript's buffer every second.
- **The pane header** (ADR 0300): it is at the window's top, far from where the person writes,
  and it is redrawn on every key that moves the cursor.
- **The footer:** it already holds the mode and the model, and it is the first row a short host
  gives up.
