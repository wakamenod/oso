# 0305. The composer says what its send key does, and its edge takes the mode's colour

- Status: Accepted (the author, 2026-12-13, through the orchestrator): Q1 and Q3 by ADR 0308's
  Q1 and Q3; Q2 (a), Q4 (a). The words' place, the edge's colour and the placeholder are amended by
  ADR 0308's "One row under its text, as amended" (2026-12-19): the words are in a row inside the
  float, the edge says who has the keys, and the placeholder names none. "Alternatives considered":
  `RET` sends with a setting, by ADR 0340. The words while a turn runs by "What stops a turn, as
  amended" (2026-12-24), below. The steering rows by "The words once steering is built" (2026-12-27).
- Date: 2026-12-13

## Context

The fourth of the agent UI items the author picked from the romacs agent UI survey (2026-12-13;
item 8 of the survey's ranking). See ADR 0304 for the set.

romacs' floating composer has a header that says what sending does now (`↪ steer` while a turn
runs, `» editing queued`, `sending...`, a slash command's summary) and the keys that fit
(`RET send  C-c C-q queue  ESC hide`). Its rim takes the permission mode's colour: red for
bypass, amber for auto.

### What oso does today

- **The placeholder** says `Write to Claude · C-c C-c sends · C-c C-o transcript`, with the keys
  as bound (`app/sessions/hosting/native/composer/placeholder.rs:56-66`). It shows only in an
  empty composer, and says `sends` whatever the session is doing.
- **The footer** says the mode in words and colour, and the model
  (`app/draw/tiled/footer.rs:1-9`). The mode's tone picks its face: quiet `Prompt`, edits
  `SessionCode`, plan `DiagnosticInfo`, auto `Warning`, bypass or unknown `DiagnosticError`
  (`:46-54`; `sessions/native/footer.rs:28-42`, `:153-158`).
- **The rules** above and below the composer are always in `Face::Prompt`
  (`app/draw/tiled/composer.rs:17-23`, `:42-63`).
- **`C-c C-c`** sends while idle and queues while a turn runs
  (`commands/agent_sessions/composer.rs:103-104`; `sessions/native/queue.rs:201-221`). With the
  session ended it queues and pauses. While a queued message is being edited, it puts the
  message back.
- **ADR 0303 (accepted)** changes this: while a turn runs, `C-c C-c` steers, `C-u C-u C-c C-c`
  queues for the turn's end, and `C-u C-c C-c` interrupts. A slash command, or a steer while
  the person's messages are queued, queues instead. A request that waits takes the composer's
  text as its answer. Where the CLI cannot be steered, `C-c C-c` queues.

So the same key now does five things, and nothing on screen says which one it will do.

## Decision

### The bottom edge says what `C-c C-c` does now

Right-aligned on the composer float's bottom edge (ADR 0308), as ADR 0304 puts words on its top
edge:

```
────────────────────────── C-c C-c steers · C-u C-u C-c C-c queues · C-u C-c C-c interrupts ──
```

| When | Words |
|---|---|
| Idle, running | `C-c C-c sends` |
| A turn runs, steering works | `C-c C-c steers · C-u C-u C-c C-c queues · C-u C-c C-c interrupts` |
| A turn runs, the person's messages queued (ADR 0303, Q3) | `C-c C-c queues behind 2 · C-u C-c C-c interrupts` |
| A turn runs, the text is a slash command | `C-c C-c queues: commands run between turns` |
| A turn runs, this CLI cannot be steered | `C-c C-c queues for the turn's end · C-u C-c C-c interrupts` |
| Editing a queued message | `C-c C-c puts it back · C-c C-k leaves it as it was` |
| A request waits and takes the text (ADR 0182) | `C-c C-c answers the request` |
| Starting | `C-c C-c queues until it starts` |
| Ended or stopped | `C-c C-c queues until it runs again` |
| The queue is full (20) | `queue full` |
| The composer is secret (a yank, ADR 0165) | `C-c C-c sends nothing: secret` |

- **The keys are the bindings now,** looked up in the composer's keymap as the placeholder looks
  them up. The prefixes are written with `universal-argument`'s key. A rebound key changes the
  words. An unbound one is left out with its part.
- **When the row is narrow,** the parts after the first drop from the end. The first part
  always shows.
- **Faces:** keys in the footer's key face, words in `Face::Prompt`. `queue full` and `secret`
  use `Face::Warning`.
- **The words follow the text as it is typed:** whether it is a slash command is checked as part
  2d does, on the text's first line. The check is cheap, and it runs only when the text or the
  session's state changes.
- **The placeholder** keeps its words, with `sends` replaced by the same first part
  (`Write to Claude · C-c C-c steers`), so an empty composer and a written one agree.

### The edge takes the mode's colour

- The float's edge is drawn in the face the footer gives the mode's tone (`footer.rs:46-54`),
  except in the quiet tone, which keeps ADR 0299's `Face::FloatEdge` (ADR 0308, Q3). So `accept edits` is the code colour,
  plan is the info colour, auto is amber, and bypass or an unknown mode is red. The frame
  around what the person writes says what it will run under.
- **Words on the edge keep their own faces.** Only the edge's line takes the mode's colour.
- **The edge is decoration:** it has no contrast floor, as `PaneEdge` has none (ADR 0298). Its words
  keep 4.5:1, which a theme test checks in every theme.
- **The card, the strip and the request's line** stay as they are: only the composer floats.

### What agents and sockets see

As ADR 0304: drawn, in a docked window that is left out of `screen` and `state`, and painted
over in the agent's picture. The dev socket's `composer.edges.bottom` (ADR 0304, 0308) gives the words, for e2e
flows.

### What stops a turn, as amended

Amended on 2026-12-24, the author's choice, through the orchestrator. While a turn ran, an empty
composer said `C-c C-c queues for the turn's end · C-u C-c C-c interrupts`, but both keys answered
`The message is empty`, and nothing stopped. The row above the composer says `C-c C-k stops`
(ADR 0304, as amended by ADR 0327), so the same act had two verbs.

What holds now, while a turn runs:

- **With text,** `C-u C-c C-c` `stops and sends`, in place of `interrupts`, in each row of the table:
  `C-c C-c queues for the turn's end · C-u C-c C-c stops and sends`.
- **With no text,** or with white space alone, which the queue refuses too, the row says nothing of the
  send key. The row above the composer names the key that stops the turn. Where the queue is paused,
  its heading says that an empty `C-c C-c` sends the next.
- **`queue full` and `secret`** are said as before, with text or none.
- **Narrow,** the parts drop as before. The second is 5 cells longer, so it goes 5 columns sooner.

### The words once steering is built

Written on 2026-12-27, with ADR 0303's step 2. While a turn runs and there is text:

| When | Words |
|---|---|
| Steering works | `C-c C-c steers · C-u C-u C-c C-c queues · C-u C-c C-c stops and sends` |
| The text is a slash command | `C-c C-c queues: commands run between turns · C-u C-c C-c stops and sends` |

- **The mark** before the text is `↳` while the send key steers, with text or none: the mark that the
  message then has in the transcript (the author, 2026-12-27).
- **The other rows** stay. A CLI that cannot be steered, and a session on opencode, have the words of
  "cannot be steered". So has a ninth message not read yet; the echo area says why once it is queued.

## Questions

The options as they were put, the recommended first:

1. **Where the words go.** (a) The lower rule. (b) The placeholder only. (c) The footer's left.
   Answered by ADR 0308's Q1: the float's bottom edge.
2. **How much to say while a turn runs.** (a) All three keys while there is room. (b) Only the
   first part (`C-c C-c steers`); `C-c ?` lists the rest.
3. **Which rules take the mode's colour.** (a) Both, except in the quiet tone. (b) Only the lower
   rule. (c) Neither. Answered by ADR 0308's Q3: the whole edge, `FloatEdge` in manual mode.
4. **The quiet tone (manual mode).** (a) ADR 0299's `FloatEdge`, as other floats have. (b) The
   success colour.

### Answers (the author, 2026-12-13, through the orchestrator)

- **Q1, Q3:** by ADR 0308.
- **Q2 (a):** all three keys, while there is room.
- **Q4 (a):** `FloatEdge` in manual mode.

## Changes to accepted ADRs

- **ADR 0170, "An empty composer's placeholder, as amended":** its `sends` follows ADR 0303's
  kinds, as above.
- **ADR 0170, as amended by ADR 0308:** the composer float's bottom edge carries what the send key
  does, and its edge is drawn in the mode's colour unless the mode is quiet.
- **ADR 0303, "What the person sees":** the composer says beforehand which of the three kinds
  `C-c C-c` will be.

## REVIEW.md gates

- **The agent channel:** none, as ADR 0304.
- **The control socket:** `get-state`'s `composer.edges.bottom` (dev builds only; shared with
  ADR 0304).
- **Not touched:** dependencies, `unsafe`, process spawning, file writing, the trust model.
- **`just public-api`:** none beyond ADR 0304's gap in the float's edge.

## Pull requests

ADR 0304's PR 2 brings the drawing both ADRs need. This ADR is built after it, on ADR 0303's step 2.

1. **The words, pure:** the table above as a function of the queue's state, the turn, the text's
   first line and the keys. Unit tests only. It can be built before ADR 0303's step 2, with its
   steering rows behind the same version check.
2. **Drawing:** the bottom edge's words, the placeholder's first part, the edge's colour, and the
   theme test.
3. **Docs:** `docs/user/sessions.md`.

## Verification without window runs on the MacBook

- **Unit tests:** every row of the table, rebound and unbound keys, narrow widths, and a slash
  command typed and taken back.
- **Scene tests:** the edge's colour for each tone, and the words' faces.
- **A theme test:** the words keep 4.5:1 on the composer's fill in every theme.
- **e2e** with the fake `claude` (CI or `just e2e-remote`): `composer.edges.bottom` reads
  `C-c C-c sends` idle, the steer words while the fake's turn runs, and the editing words after
  `e` on a queued row.

## Consequences

- The person knows what the send key will do before pressing it, through ADR 0303's three kinds
  and the cases where a steer queues.
- The edge becomes a second place that says the mode, in colour only. The footer's words remain
  the place that says it in words, so the colour is not the only signal (WCAG 1.4.1).
- Each new send outcome needs a row in this table.

## Alternatives considered

- **A floating composer with a header** (romacs): it covers the transcript, and oso chose a
  docked composer (ADR 0170).
- **Rebinding `RET` to send:** oso's composer is a buffer where `RET` is a newline (ADR 0165).
  The words name the real key instead.
- **A key-hint popup on `C-c`:** shown only after the person starts the chord, which is too
  late to choose between steering and queueing.
