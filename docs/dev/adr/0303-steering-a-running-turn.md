# 0303. Steering a running turn

- Status: Accepted (the author, 2026-12-13, through the orchestrator): each answer as
  recommended; the author confirmed the three keys by name. Step 1 measured (2026-12-13). Amended by 0305 (the composer says beforehand which kind `C-c C-c` will be).
  Step 2 is built for Claude Code, and changes sections 1, 2 and 5 where "Step 2, as built" says so
  (three answers of the author, 2026-12-27).
- Date: 2026-12-13

## Context

While a native session's turn runs, the person can only queue a message for the turn's end, or
interrupt the turn and send it next. They cannot add an instruction that the agent reads at its next
step, as Claude Code's own terminal lets them.

### What oso does today

- **Native sessions write only while idle** (ADR 0165, part 2a). `C-c C-c` in the composer calls
  `Queue::send` (`crates/oso/src/app/sessions/hosting/native/composer.rs:288-291`), which sends at
  once only when the process runs and no turn does (`sessions/native/queue.rs:203-221`), and
  otherwise queues: at most 20, one going at each turn's end (`Queue::idle`, `queue.rs:257-283`;
  the one place it goes from, `send_waiting_queues`, `composer.rs:438-478`). Every write goes
  through `App::deliver` (`composer.rs:378-425`), as the stream's `user_message`
  (`sessions/native/wire.rs:323`) on the writer thread (`sessions/stream.rs:285`, at most 16 lines
  waiting).
- **`C-u C-c C-c` sends now by interrupting:** `Queue::send_now` puts the message first
  (`queue.rs:225-246`) and the turn is interrupted (`app/sessions/hosting/native/interrupting.rs:40`);
  the message goes once the interrupted turn's `result` comes. The turn's work so far stops.
- **"Being sent"** (ADR 0165): a written message stands in the transcript's tail until its replay
  (`--replay-user-messages`) makes it the person's row; a turn that ends with no replay marks it
  `✗`.
- **The composer answers a request:** while a card or a question waits in the conversation, its
  line takes the composer's text as the answer in the person's words (ADR 0182;
  `sessions/native/request/choices.rs:72-76`).
- **The CLI already takes input mid-turn.** A peer's `SendMessage` that comes while a turn runs is
  given to the model inside that turn, kept as a `queued_command` attachment (ADR 0200, "A message
  from another session, as amended", measured on CLI 2.1.332). So an orchestrator already steers its
  workers, framed by the CLI as another session's message.
- **A TUI session** is the CLI's own terminal: the person types there, and the CLI's own rules apply.

### What Claude Code documents (read 2026-12-13)

- **The terminal UI:** Enter while Claude works queues the message without interrupting; it goes to
  Claude "as soon as the current tool calls finish, within the same turn", and what is still queued
  at the turn's end goes next, in order. Slash commands and `!` commands wait for the turn's end.
  `Ctrl+Enter` (`chat:sendNow`) interrupts a turn that is only writing, or moves background-capable
  work to the background, and Claude reads the message next; `Ctrl+X Enter` (`chat:queueSubmit`)
  waits for the turn's end. Esc interrupts; what is queued is kept and sent.
  (code.claude.com/docs/en/interactive-mode, "Queue messages while Claude works" and "When Claude
  Code sends what you queued"; /docs/en/keybindings, "Chat actions".)
- **Streaming input (the SDKs, over the same `claude -p` stdin):** a message sent during tool calls
  reaches Claude once they finish, in the same turn; if the turn ends first, it starts the next.
  `SDKUserMessage` has an optional `priority`: `next` (or none) is that, `later` waits for the turn's
  end, `now` interrupts. Injected turns whose origin is a peer's are replayed (`isReplay`), and a
  `result`'s `user_message_uuids` lists the messages the turn answered.
  (/docs/en/agent-sdk/streaming-vs-single-mode; /docs/en/agent-sdk/typescript, `SDKUserMessage`,
  `SDKUserMessageReplay`, `SDKResultMessage`.)
- **Not documented:** whether the raw CLI reads `priority` on stdin (the SDKs write the same
  JSON, so it most likely does), and whether a mid-turn message is replayed when written or when
  read. Both are measured in step 1.

### What romacs does

Every send has a kind, `steer`/now, `queue` or `interrupt` (the message goes to the queue's head,
then the turn is interrupted); each driver says whether its harness can be steered, and Claude is by
default (`lisp/agents/romacs-agent-queue.el:49-104`, `:575-597`; `romacs-agent-log.el:284-316`).
GPL-3.0; read for ideas only.

## The author's answers (2026-12-13)

Through the space's orchestrator, each the recommended (a):

- **Q1 and Q2:** `C-c C-c` during a turn steers (`priority: "next"`), `C-u C-u C-c C-c` queues for
  the turn's end, and `C-u C-c C-c` interrupts, as today.
- **Q3:** a steer while the person's messages are queued queues behind them.
- **Q4:** only the person steers; orchestrators keep `SendMessage`. The agent channel is unchanged.
- **Q5:** a steer the turn ended before reading starts the next turn, and is `✗` only if that turn
  does not take it either.
- **Q6:** no taking back a steer for now.

## Decision

### 1. Three ways to send, for a native session

| Key in the composer | While a turn runs | While idle |
|---|---|---|
| `C-c C-c` | **steer**: written now; Claude reads it after the current tool calls, in this turn (Q1) | sent, as today |
| `C-u C-u C-c C-c` (later) | **queue**: oso holds it for the turn's end, as `C-c C-c` does today (part 2a's queue, unchanged) | sent |
| `C-u C-c C-c` | **interrupt**, then sent next, as today | sent |

- **Steer is a write now**, through `App::deliver` and the writer thread, with `priority: "next"`
  (step 1 checks it is read; without it the default is the same). Nothing else changes in the line.
- **Steering is the person's alone** (Q4): only `native-composer-send` from the composer, which is
  withheld from agents, steers. The agent channel gains nothing. An orchestrator steers a worker with
  `SendMessage`, as it already does, framed by the CLI as another session's.
- **Not steered, but queued** (and said in the echo area: "Queued for the turn's end: a command
  runs between turns"), as the CLI holds them itself: a text that is a slash command (part 2d's
  list), and while the queue holds messages of the person's, so that the person's messages keep
  their order (Q3).
- **A request first.** While a card or a question waits, `C-c C-c` answers it as ADR 0182 has it;
  steering is for when no request's line takes the composer.
- **When steering cannot be told to work** (step 1 finds a CLI that does not read the message
  mid-turn, or a version older than the one measured), `C-c C-c` queues as today, and the echo area
  says once a session: "This claude takes messages only between turns: queued".

### 2. What the person sees

- **At the write:** the message stands in the tail as being sent (ADR 0165), marked `↳` for "into
  the turn under way" in place of `…`, in the quiet face.
- **When Claude reads it:** its replay makes it the person's row where the stream puts it, splitting
  the turn's folded rows there, as a peer's mid-turn message does (ADR 0200, Q3).
- **When the turn ends before Claude read it:** the CLI starts the next turn with it. So a steered
  message is not `✗` at its turn's end, as "Being sent" has it for others: it waits for its replay
  until the *next* turn's end, and is `✗` only then (Q5).
- **Taking it back:** once written it is the CLI's; oso cannot take it back. Until the CLI read it,
  an interrupt with `cancel_queued` (the CLI's `interrupt_cancel_queued_v1` capability) would drop
  it; that is left for later. Built since: see "Step 2, as built", "A stop".
- **The modeline** says `steered` until the replay, as it says `interrupting`.

### 3. TUI sessions

The person types in the CLI's own terminal, so the CLI's own rules hold: Enter steers, `Ctrl+X Enter`
waits, `Ctrl+Enter` sends now. oso adds nothing but checks, in step 3, that `Ctrl+Enter` reaches the
TUI as the key the CLI reads (oso's terminal reports keys by the kitty keyboard flags the program
pushed, `crates/oso-term/src/snapshot.rs:314`), and binds nothing over it. oso's own sends into a
TUI (`paste_into_session`, a bracketed paste never submitted, ADR 0121 Q17) are unchanged.

### 4. Wakes never steer

A wake ([ADR 0302](0302-a-workers-turn-end-wakes-its-orchestrator.md)) is written
only while its orchestrator is idle. oso writes nothing mid-turn but the person's steered message.

### 5. A restart

A steered message is in the CLI's hands once written. A native session carried over `oso-restart`
with its pipes (ADR 0281) keeps it, and the restart's state carries what waits for its replay (`sent`,
`crates/oso/src/carry/native_carried.rs:53-76`), so its row comes as before. It holds no restart; a
message queued with `C-u C-u C-c C-c` still does (ADR 0281, §3).

## Changes to accepted ADRs

- **ADR 0165, part 2a** ("oso writes to the session only while it is idle. A message sent while a
  turn runs … waits in oso's queue"): the person's `C-c C-c` while a turn runs is written now, as a
  steer; `C-u C-u C-c C-c` queues as `C-c C-c` did. Everything else oso writes still waits for idle. The
  queue's rules, rows and keys are unchanged.
- **ADR 0165, "Being sent, as built"** ("A turn that ends with no replay … reads `✗`"): a steered
  message reads `✗` only when the turn after it also ended with no replay.
- **ADR 0165, part 2c** (`C-u C-c C-c`): unchanged; it is now one of three kinds.
- **ADR 0200, "A message from another session, as amended"** (Q3, a split turn): a steered message
  of the person's splits a turn the same way.

## REVIEW.md gates

Approved by the author on 2026-12-13 (Q4), as stated here.


- **The agent channel.** Unchanged: no tool steers, and the composer stays withheld. No new
  command: `native-composer-send` takes the new prefix and keeps its reach (`Person`). Q4 (b) or (c) would add an agent route and is a gate of its own.
- **The trust model.** Unchanged: only the person's own text from the composer goes mid-turn, and it
  goes as their message already would at the turn's end. The author approves that a steered message
  may reach Claude between two tool calls of a turn the person started, where before it could not.
- **Not touched:** process spawning, file writing, the control socket. Step 1's probe runs the
  person's `claude` outside oso, by hand, as ADR 0165's probes did.

## Steps (pull requests)

1. **Measure** (no code): on the current CLI, with `--model haiku`, a scratch directory and a
   made-up task with a few tool calls, write a second user message mid-turn, with and without
   `priority`: is it read in the same turn, when is it replayed, does `result` list it in
   `user_message_uuids`, what does a slash command do. Recorded below, in "Step 1, as measured".
2. **Native steering:** `Queue` gains the steer outcome and `C-u C-u C-c C-c`; the being-sent `↳` and its
   `✗` rule; the version check and fallback; the modeline. Unit tests in `sessions::native::queue`
   and the tail; one e2e flow with the fake `claude` that writes a message mid-turn and replays it.
3. **TUI keys:** check `Ctrl+Enter` and `Ctrl+X Enter` reach a TUI session; a unit test of the
   terminal's key encoding under the kitty flags the CLI pushes.

## Step 1, as measured (2026-12-13)

Six runs of CLI 2.1.346, `--model haiku`, in an empty scratch directory, with
`-p --input-format stream-json --output-format stream-json --verbose --include-partial-messages
--replay-user-messages --no-session-persistence --setting-sources=project --strict-mcp-config
--tools Bash --allowedTools 'Bash(sleep:*)'`; $0.0054 in all. The task ran `sleep 2` three times,
one call each, then said `DONE`; the second message ("Also: end your final reply with the word
BANANA.") was written as the first `tool_use` came. Each message carried `"session_id": ""` and
`"parent_tool_use_id": null`, as the SDKs' do.

| Case | Written mid-turn | What the CLI did |
|---|---|---|
| A | no `priority` | Read at the next tool boundary, in the same turn: its replay (`isReplay: true`) came 2.3 s after the write, right after the `tool_result`; one `result` (4 turns) answered both, ending `DONE … BANANA` |
| B | `"priority": "next"` | As A; the field is taken on raw standard input |
| C | `"priority": "later"` | Not read in the turn: after its `result`, a new `system/init`, the replay, and a second turn with its own `result` |
| D | `"priority": "now"` | The turn cut about 0.3 s after the write, its `result` `subtype: success`, `is_error: false`, `terminal_reason: aborted_streaming`; the process stayed, and the message started a new turn, which did the task again |
| E | `/context` | Not taken into the turn: it ran after the turn's `result`, as its own `result` (0 turns, no replay line), its answer as assistant text |
| F | no `priority`, while the turn only wrote text | Not read in that turn: it started the next, replayed at its start |

Not seen in any case: `result.user_message_uuids` (null) and a stream event's
`user_message_uuid`. Nothing on standard error; every process ended with status 0.

What it settles for this decision:

- A steer is a write while a turn runs; `"priority": "next"` is sent, though the default is the
  same.
- The replay comes when Claude reads the message, so section 2's `↳` line stands until then and
  the person's row lands where Claude took it.
- Q5 (a) is what the CLI does: a steer the turn ended before reading starts the next turn.
- A slash command waits for the turn's end in the CLI itself, as section 1 queues it in oso.
- With no uuid lists, oso matches a replay by the text it wrote, as "Being sent" does.
- `"now"` is a same-process interrupt whose cut turn reads `success`; a later use of it must
  judge the turn by `terminal_reason`, not `subtype` (left for later, as "Alternatives
  considered" says).

## Step 2, as built (2026-12-27)

Measured again on CLI 2.1.358, with a local server in the model's place.

### The author's answers (the author, 2026-12-27)

1. **`C-c C-k` with a steered message not read yet** stops the turn, and the message goes back to the
   composer.
2. **`C-u C-c C-c` with a steered message not read yet:** both reach Claude at once, in the order
   written.
3. **`↳`** marks it in both places: the message in the transcript, and the composer while its send key
   steers.

### An id in place of the text

Each steered message carries a `uuid` that oso makes, and oso knows what became of it by that id
alone, never by its text. This replaces "oso matches a replay by the text it wrote" in step 1's
findings, for a steered message; others are still matched by text. The reasons:

- Two messages not read at a turn's end come back as one text under the second's id: the first is
  replayed alone, then `A` and `B` joined with a line break. By text, the second never comes.
- The same words sent twice cannot be told apart by text.
- An interrupt names what it dropped by id, and gives no text.
- The CLI's transcript keeps the id too (a `queued_command`'s `source_uuid`), so a resumed or carried
  session shows the message once.

What says that a message was read: its replay, or its id in `user_message_uuids`, which this CLI gives
on `system/init`, `assistant` and `result` (step 1 saw none on 2.1.346).

### When it steers

- **The CLI:** 2.1.358 or later, the version measured, compared as three numbers, and only one whose
  capabilities name `interrupt_cancel_queued_v1`. Any other queues, and the echo area says so once a
  session.
- **At most 8 messages not read yet.** The next is queued, and the echo area says why.
- **A picture** cannot be steered yet: the composer writes text alone.
- **On opencode** other rules hold, as it takes a message but does not say when it was read:
  [ADR 0341](0341-agent-drivers-per-session.md), "As built, step 8.4".

### After a turn that left one unread

The CLI starts the next turn with it (8 ms at most, measured). Until that turn starts the session counts
as busy, so that nothing queued goes ahead of it and nobody is told that the session is idle. If no
turn starts within 5 s, the message reads `✗` and the session is idle. oso sends nothing again by
itself: the CLI may have read it.

### A stop

- **The person's stop drops what was not read:** `C-c C-k` writes the interrupt with
  `"cancel_queued": true` while a steered message waits. The answer lists the ids dropped. It comes
  before the interrupted turn's `result`, and no turn starts.
- **Where the messages go:** into the composer, in the order written, one after another on lines of
  their own, if it is empty and nothing is edited in it. A composer that holds text keeps it as it is:
  each message then stands at the transcript's end after `✗`, `stopped before claude read it`, and `M-p`
  in the composer brings it back. Neither text is lost, and the two are never joined.
- **One that Claude read first** is not in the list, and stays a sent message.
- **What others sent** and the CLI holds unread, such as a peer's message, is dropped too: the request
  has no way to name whose. oso shows no word of that.
- **An older CLI, or no answer:** only a CLI with the capability steers, so there is always a request to
  drop with. If the request goes unanswered, oso falls back to the signal (ADR 0165, part 2c), and the
  process ends with what it held: the newest message goes to a free composer, as any does whose process
  ended.

### A send now after a steered message

`C-u C-c C-c` interrupts without `cancel_queued`, and writes its message at once as a steered one. The CLI
starts the next turn with the earlier messages, and reads this one after them. It is not held for the
turn's end, as it would then go after the whole turn the earlier ones start. A slash command is held so
all the same, and so is a ninth message; the echo area says that it goes once Claude has answered the
earlier ones.

### A restart

Section 5 holds. The restart's state also carries, for each message not read, its id and whether its
turn ended (`steers`, left out when there is none, so its version is unchanged). An older oso ignores
the field, and matches the message by text as any other. One that a stop dropped is not carried: the
composer or `M-p` has it. A session's host (ADR 0312) keeps its log from such a message on until it is
read or dropped, so an oso that attaches it after a crash knows it too.

## Verification without window runs

- Unit tests: the queue's three kinds in each state (running, starting, ended, paused, editing, a
  request waiting), and the tail's `↳` and `✗` rules from recorded streams.
- The e2e flow uses the fake `claude` and runs in CI or with `just e2e-remote`.
- Step 1's probe, by whoever runs probes for oso-2; a few US cents.

## Questions

For the author; the recommended answer first.

1. **What `C-c C-c` does while a turn runs.** (a) Steers, as the CLI's own Enter does; the queue
   is a prefix away (Q2). (b) Queues, as today; the prefix steers. (c) Asks each time.
2. **The other kind's key.** (a) `C-u C-u C-c C-c`, beside `C-u C-c C-c`'s interrupt: one send
   command, three kinds by prefix. (b) A key of its own; `C-c C-l` is taken by session mode's
   `space-session-switch`, so the author names one.
3. **A steer while the person's messages are queued.** (a) It queues behind them, keeping their
   order. (b) It steers anyway, ahead of them.
4. **Who may steer.** (a) The person only; orchestrators keep `SendMessage`, which the CLI already
   takes mid-turn. (b) Also an orchestrator, with a tool `session_steer` for its own workers, its
   text framed as an agent's and counted under ADR 0178. (c) Also through `draft_set`-like drafts the
   person confirms.
5. **A steer the turn ended before reading.** (a) It starts the next turn, as the CLI does, and is
   `✗` only if that turn does not take it either. (b) oso marks it `✗` at the first turn's end.
6. **Taking back a steer before Claude reads it.** (a) Not now. (b) `C-c C-k` on its tail line
   interrupts with `cancel_queued`, where the CLI has it.

## Consequences

- The person corrects a turn in flight without losing its work. Today's queue stays one key away.
- A steered message changes what the turn does after the current tool calls, so a turn's folded
  line may hold two of the person's messages; ADR 0200's split keeps them apart.
- oso leans on documented SDK behaviour for the raw CLI; step 1 measures it, and a CLI that does not
  read mid-turn falls back to the queue.

## Alternatives considered

- **Steer only by interrupt** (today): it stops tool calls the person wanted to finish.
- **`priority: "now"`** in place of oso's interrupt: it is the CLI's own, and with a human origin it
  moves background-capable work aside rather than stopping it; it is left for later, as `C-u C-c C-c`
  already works on every CLI with a fallback.
- **Steering for agents through oso:** the CLI's `SendMessage` already does it, with its own framing
  and limits; a second route would carry an agent's words as the person's.
