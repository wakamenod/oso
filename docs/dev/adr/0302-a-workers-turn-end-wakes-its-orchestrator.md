# 0302. A worker's turn end wakes its orchestrator

- Status: Accepted (the author, 2026-12-13, through the orchestrator): each answer as
  recommended; the author confirmed Q1's `end` and Q7's typing path by name. Amended by 0307 (a
  waiting wake shows in the workers strip) and by 0140 (how its row says it, 2026-12-19). Step 1 built (2026-12-13); step 2 split in two, 2a
  built (2026-12-13), 2b built (2026-12-13). Step 3 built (2026-12-13). Step 4 built
  (2026-12-13), with the author's answers of that day that a clean exit and a failed start wake
  no one (sections 1 and 2). "The default rule is `failure`, as amended" (2026-12-15). "An end
  that went well under `failure`, as amended" (the author, 2026-12-20). "A worker with a queued
  message, as amended" (the author, 2026-12-28). Amended
  by 0341 (a turn's end is a driver's common event, 2026-12-22, not built yet), by 0352 (a worker's report,
  built 2026-12-28) and by 0370 (a message that was dropped or not sent, not built yet).
- Date: 2026-12-13

## Context

A space's orchestrator ([ADR 0136](0136-issue-spaces.md), [ADR 0176](0176-native-orchestrators.md))
starts workers with `start_worktree_session` and `session_start`, then ends its turn. Nothing in oso
starts its next turn: the worker has to.

### What oso does today

- **The worker reports with the CLI's own `SendMessage`.** oso relays nothing (ADR 0121, Q18). The
  brief asks for the report: `crates/oso/src/sessions/worktree/brief.rs:262-268` writes "report back
  with SendMessage (to: NAME): what you finished, what is left, … If SendMessage finds no NAME, oso
  may be restarting it: send again in a minute." (ADR 0176, "A report during a restart"; ADR 0255).
- **A peer message starts a turn** in an idle native session, and one that comes while a turn runs is
  taken into that turn by the CLI (a `queued_command` attachment), which splits the turn's rows
  (ADR 0200, "A message from another session, as amended"; `sessions/native/wire/peer.rs:22-38`,
  `sessions/native/render/peer.rs:42-44`). The CLI frames it as another session's message, and such
  a message cannot answer a permission prompt or count as consent (ADR 0121, "Cross-session
  messaging").
- **So a worker that forgets to report, fails, hits a usage limit or dies wakes no one.** The
  orchestrator learns of it only when the person or another message gives it a turn, and then by
  polling `session_state` or `space_status`. ADR 0128's `worker_report` and `run_wait` were accepted
  but never built.
- **oso already knows when every worker's turn ends.** The tracker's `Change.turn_ended`
  (`crates/oso/src/sessions/state.rs:406`, Working to NeedsInput, Done or Idle) reaches the app as
  `Out::Changed` (`app/sessions.rs:222-231`) for native and TUI sessions alike. A native worker's
  `result` line (`sessions/native/wire.rs:344`, mapped at `sessions/native/turns.rs:28`) also says
  whether the turn failed, and what it cost.
- **Who is whose:** `Hosted.parent` (`sessions/hosted.rs:59`), kept as `Remembered.parent`
  (`sessions/record.rs:61`), is set to the calling session by the start tools
  (`app/sessions/tools/asks.rs:250`, `:339`; `tools/space_new.rs:113`; `tools/starting.rs:181`). The
  space's record holds its `orchestrator` and `earlier` ones (`sessions/spaces/stored.rs:129-132`);
  `live_orchestrator` and `orchestrator_of` find them (`app/sessions/spaces/orchestrator.rs:337-360`).
- **Writing to a native session:** only while it is idle. The queue (`sessions/native/queue.rs`, a
  pure state machine; ADR 0165, part 2a) sends one message at each turn's end, never joined, and
  only when `Queue::held` (`queue.rs:266-283`) finds nothing holding it. oso's own sends that are not
  the person's, as a review's confirmed question, go through `App::send_confirmed`
  (`app/sessions/hosting/native/composer/composed.rs:186-228`), which never touches the composer.
- **Writing to a TUI session:** "Only a person types into a terminal" (ADR 0120, Q15). ADR 0185 made
  one exception, for oso's own fixed text: `/add-dir PATH` is typed into an idle TUI orchestrator and
  submitted, only while its input box is empty, the person has typed nothing for a second, no dialog
  or prompt shows, and the box then holds exactly the command
  (`app/sessions/spaces/add_dir.rs:225-261`; `sessions/send.rs:279`, `:411`).

### What romacs does

romacs (GPL-3.0; read for ideas only, nothing copied) wakes a task's parent when the task's turn
ends, under a rule per task: `end`, `failure`, `all` (once every task of the group ended) or `none`.
Ends that come together are joined into one wake; a result whose every paragraph starts with
`[quiet]` wakes no one; the last end delivered is kept per session, so a restart delivers any it
missed (`lisp/agents/romacs-agent-wake.el:15-30`, `:194-245`, `:213-218`;
`lisp/agents/romacs-agent-tools.el:563-590`). Its wake carries the result's text into the parent's
prompt; it has no permission layer of its own (`romacs-agent-tools.el:7-13`), which oso does not
copy.

## The author's answers (2026-12-13)

Through the space's orchestrator, each the recommended (a):

- **Q1:** the rules as listed, default `end`: every turn end wakes, within section 5's 1 a minute
  and 20 an hour.
- **Q2:** a worker wakes its space's current orchestrator.
- **Q3 and Q4:** the wake holds oso's own words only; no worker-written text, and no transcript
  text reaches an agent. The report stays the worker's `SendMessage`.
- **Q5:** the orchestrator changes a rule with `session_wake`, the person with `session-wake`.
- **Q6:** a wake waits while the composer holds text typed in the last 20 s.
- **Q7:** a TUI orchestrator is woken through ADR 0185's typing path, under all its conditions.
  This is the author's approval of the amendments to ADR 0120, Q15 and ADR 0128 below, and of the
  trust-model and agent-channel gates as section "REVIEW.md gates" states them.
- **Q8:** no wake for a worker that waits on the person.
- **Q9:** 1 a minute and 20 an hour per orchestrator, waiting past them.
- **Q10:** a restart carries what waits, with no version bump.

## Decision

### 1. A wake

- **A wake is one message oso writes to an orchestrator** when one or more of its workers' turns
  ended. It starts the orchestrator's turn as a peer message does today. It is never written while
  the orchestrator's turn runs: wakes never steer ([ADR 0303](0303-steering-a-running-turn.md)).
- **Whose:** a worker is a hosted session whose `parent` is an orchestrator of its space, current or
  earlier. Its wake goes to the space's *current* orchestrator, so a successor inherits the workers
  it was handed (Q2). Only an orchestrator is woken: a worker's own workers wake no one.
- **What ends a turn:** the tracker's `turn_ended` into `Idle` or `Done`; a native `result`, success
  or error; a process that failed. Not one: a turn that waits on the person (`NeedsInput`), as the
  person is already asked (Q8); an end the person caused, by an interrupt (`C-c C-k`, or Esc or
  C-c in a TUI's terminal), a stop, or a switch between TUI and native; a clean exit, almost always
  the person's `/exit`; and a start that failed, which its caller already learns from the start
  (the author's answers of 2026-12-13, section 2).
- **While a message waits in the worker's own queue,** the end of its turn wakes no one: one wake
  comes, after the last turn. A failed end wakes at once (the author, 2026-12-28; "A worker with a
  queued message, as amended").

### 2. What the orchestrator receives (Q3)

Only oso's own words and facts, never a word the worker wrote:

```
[oso] Workers of this space changed state. This note is oso's, not the person's, and asks for nothing.
- fix-login: turn ended after 4m12s ($0.31); it sent you a SendMessage this turn.
- docs-pass: failed: usage limit reached, resets 14:00; it sent you no SendMessage this turn.
```

- **Names** are session names, which ADR 0155 cleans to ASCII letters, digits, `.`, `_` and `-`,
  at most 48 bytes; a name that is not clean (a session never renamed, an older record) is given as
  its id's first 8 characters.
- **States** come from a fixed list: `turn ended`, `failed: process ended (exit N)`,
  `failed: API error`, `failed: usage limit reached, resets HH:MM`. Duration and cost are a native
  `result`'s numbers; a TUI worker has neither.
- **The author's answers of 2026-12-13** took two states off the list as first decided:
  - `stopped`: a worker whose process exits cleanly, not by oso's stop, wakes no one; only a
    failed exit does. A clean exit is almost always the person's `/exit` or Ctrl-D, which oso
    cannot tell from the program's own.
  - `failed: did not start`: a failed start wakes no one. The orchestrator that started the
    worker with a tool learns of it in that call's reply, in its own turn.
- **"It sent you a SendMessage this turn"** (or "no SendMessage"): a native worker's own stream
  showed a `SendMessage` tool call to the orchestrator's name in this turn, with a result that is no
  error. It is read from the worker's stream, never from the orchestrator's, so no other session
  can claim it. A TUI worker's line says neither.
- **The worker's words** reach the orchestrator only by the route already marked as another
  agent's: its `SendMessage`, framed by the CLI, which cannot answer a permission prompt or count
  as consent. A native transcript stays withheld from agents (ADR 0294, ADR 0182), so oso hands
  the orchestrator no reply of the worker's (Q4).
- **A worker that reported and ended in the same moment** gives the orchestrator two turns' worth
  of input: the CLI's peer message and the wake. When the peer message has not yet started a turn,
  the wake goes after it, as any queued message does, and says the worker sent it.
- **Escaped** as every text oso composes for Claude is (`sessions::send::for_claude`, ADR 0165 part
  2f), though its fixed form needs none.

### 3. The rule each worker has (Q1)

| Rule | A turn's end … |
|---|---|
| `end` (the default until 2026-12-15) | wakes on each end, failed or not |
| `failure` (the default since, as amended) | wakes only on a failed end; others were kept as `quiet`, and are not kept since 2026-12-20, as amended |
| `all` | wakes once every live worker of the orchestrator with rule `all` has ended its turn; one wake lists them all |
| `quiet` | wakes no one; it is kept and listed in the next wake that goes for another reason, and shown to the person |
| `none` | nothing: no wake, no listing |

- **Set by the orchestrator at the start:** `start_worktree_session` and `session_start` take an
  optional `wake` with one of the five, for the session they start; without it, the person's
  default, `[sessions] wake` in `config.toml` (`end` if unset; `failure` since 2026-12-15, as
  amended). `space_new`'s orchestrator has none.
- **Changed later** by the orchestrator with a new tool, `session_wake {session, wake}`, for a
  worker of its own space only (Q5), and by the person with `session-wake` (`Person`) on a session's
  row or in its buffer, which completes the five.
- **Kept** in the sessions record (`Remembered`, `sessions/record.rs:51-81`) as `wake`, beside
  `parent`; an absent field is the default.

### 4. When it goes: never mid-turn, never over the person

- **Native orchestrator:** the queue gains one wake slot beside the person's messages. Ends that come
  while it waits join it; at most one wake waits per orchestrator. It goes when `Queue::held` finds
  nothing, and also only when:
  - nothing of the person's is queued: the person's messages always go first;
  - no request of the orchestrator's waits on the person (a card or a question, ADR 0182);
  - the queue is not paused: after the person's interrupt, nothing goes until the person sends;
  - the person has typed nothing in its composer for 20 s while the composer holds text (Q6): a
    draft is never touched, as the wake goes on standard input, not into the composer, but a
    person writing is not interrupted by a turn they did not start.
- **It shows as a row**, queued and sent: `▸ Woken by oso · fix-login ended, docs-pass failed`, in
  oso's own face, folded as a peer message's row is (ADR 0200), never as the person's `〉` prompt.
  oso knows its replay by the text it wrote, as "Being sent" (ADR 0165) knows the person's. `d` on
  the queued row drops it; the ends it held are then dropped too, said in the echo area.
- **TUI orchestrator** (Q7): the wake is typed as ADR 0185 types `/add-dir`, under every one of its
  conditions (still the space's running orchestrator; `paste_target` takes it; its turn ended; its
  input box empty; nothing typed for 1 s; no review's Enter waiting), as one line (the notice's
  items joined with `; `, at most 512 bytes, past which it lists the first ones and "and N more"),
  then one Enter
  only while the box holds exactly that line (`holds_command`); otherwise it stays in the box, not
  sent, and the echo area says so. It is its own text, made only by `sessions::wake`, as
  `sessions::send::Command` is made only by `Command::add_dir`.
- **A stopped orchestrator** is not resumed for a wake: it waits, joined, until the orchestrator
  runs, and the space's row in `*Spaces*` shows `wake waits`.

### 5. Loops and rates (Q9)

- A wake goes only to an orchestrator, from its own workers. A worker's next turn needs the
  orchestrator's own act (its `SendMessage`, a session tool) or the person's. So a loop is the
  orchestrator and a worker answering each other, one orchestrator turn per worker turn.
- **Per orchestrator, at most 1 wake a minute and 20 an hour**, sliding windows as ADR 0178's
  (`sessions::wake::A_MINUTE`, `AN_HOUR`; no setting). Ends meanwhile join the waiting wake. Past
  the hour's count it waits until the window frees; the modeline says `wake waits Nm`, and nothing
  waits for the person to type (ADR 0177).
- Wakes are not session tool calls and do not count toward ADR 0178's 30 a minute; the tools a woken
  turn calls count as any turn's do.

### 6. Off

- **For everything:** `[sessions] wakes = false` in the person's `config.toml`, never a space's or
  the sessions' record, which agents' sessions can write (ADR 0176, Consequences). Each look at the
  file applies it; a waiting wake is dropped, said once in `*Messages*`.
- **For one orchestrator:** `session-wakes-toggle` (`Person`) in its buffer or on its row; its
  modeline says `wakes off`. Kept in the sessions record. Ends meanwhile are not kept.
- **For one worker:** its rule `none`.

### 7. The brief

When wakes are on and the starting session is an orchestrator, the worker brief's report-back line
keeps its first sentence (report with `SendMessage`: what you finished, what is left, what stopped
you) and its retry sentence ("If SendMessage finds no NAME, oso may be restarting it: send again in
a minute.") becomes: "If SendMessage fails, end your turn anyway: oso tells NAME that your turn
ended." A wake waits through a restart (8), so the orchestrator learns of the end and can ask the
worker again. A session started by a session that is not its space's orchestrator keeps today's
line.

### 8. A restart

- The rule and the off switch are in the sessions record, which every start reads.
- A wake that waits does not hold `oso-restart`, unlike a queued message (ADR 0281, §3, amended
  2026-12-13): the restart's state carries it as the list of ends it holds (worker id, state,
  duration, cost) and the two windows' instants. A field that guards nothing, so
  `carry::STATE_VERSION` is not bumped: an older build drops it, and those ends wake no one (Q10).
- A native worker carried with its pipes (ADR 0281) whose turn ends while oso restarts is read on
  from `rest`, so its `result` is seen by the new oso and wakes as usual.

## Changes to accepted ADRs

- **ADR 0120, Q15** ("Only a person types into a terminal"): a second exception beside ADR 0185's
  `/add-dir`: oso types its own wake line into an idle TUI orchestrator, under ADR 0185's
  conditions. Agents still never type into a terminal (Q7).
- **ADR 0128, "Results come back two ways (Q3)"** and its Questions' "oso cannot type into a
  coordinator's prompt to wake it": oso wakes an orchestrator on its workers' ends. `worker_report`
  and `run_wait` are not built; the report stays the worker's `SendMessage`, and the wake says
  whether it came.
- **ADR 0121, "The brief"**, as amended by ADR 0176 ("A report during a restart") and ADR 0255: the
  report-back line for an orchestrator's worker, with wakes on, is section 7's.
- **ADR 0165, part 2a** ("One goes on each turn's end, the first, never joined"): the person's
  messages still go one at each end, never joined; the queue also holds one wake, which joins the
  ends it holds and goes only after the person's messages.
- **ADR 0178:** wakes are not session tool calls; `session_wake` counts as a call that changes.
- **ADR 0200:** a wake's row is oso's, not a peer message's nor the person's.
- **ADR 0281, §3:** a waiting wake does not hold a restart; it is carried.

## REVIEW.md gates

Approved by the author on 2026-12-13 (Q7), as stated here.


- **The agent channel.** New: the `wake` argument on `start_worktree_session` and `session_start`;
  the tool `session_wake` (`Change`, asks nothing, counted, own-space workers only, refused for a
  caller that is not the space's current orchestrator); `session_state`'s and `session_list`'s
  `wake`. The tool count in the e2e flow `agent.rs` changes. The new commands `session-wake` and
  `session-wakes-toggle` are `Person`. The author approves the tool's reach. No transcript text
  reaches an agent (Q4 (a)); Q4 (b) would change ADR 0294's "a native session's transcript is
  always withheld" and needs its own approval.
- **The trust model.** For the first time oso starts an agent's turn with words no person or agent
  sent. The author approves: (1) the wake's fixed form and that no worker-written text enters it,
  only cleaned names and oso's own states; (2) that the off switch is the person's `config.toml`,
  and that a forged sessions record can only turn wakes on for its own workers, costing turns, not
  reach; (3) the TUI route as ADR 0185's, typed only by oso's own module; (4) that a woken turn has no
  more reach than a turn a peer's message starts: its permission cards go to the person, and ADR
  0186's answers keep their list.
- **Not touched:** process spawning (a wake resumes nothing), file writing beyond the sessions record
  and the restart state, the control socket.

## Steps (pull requests)

1. **`sessions::wake`, pure:** the rules, joining, the `all` barrier, the two windows, the notice's
   text from typed facts, the name check. Unit tests only; nothing calls it.
2. **Native orchestrators and native workers:** the record's `wake`, `[sessions] wake` and `wakes`,
   the queue's wake slot and its holds, the row, `session-wakes-toggle`, `session-wake`, the
   modeline. e2e: a flow with the fake `claude` that ends a worker's turn and sees the orchestrator's
   stdin get one wake, and none while the person's message is queued.
3. **The agent channel:** `wake` on the start tools, `session_wake`, `session_state`'s fields, the
   brief's line, the MCP instructions; `just public-api` if public items change.
4. **TUI orchestrators and TUI workers, and the restart carry.** The TUI route reuses ADR 0185's
   path and its e2e flow's fakes.

## Step 1, as built (2026-12-13)

`crates/oso/src/sessions/wake.rs` and `wake/notice.rs`, with unit tests; nothing calls them yet.

- **`Wakes`, one per orchestrator:** `ended(ending, rule, all_still_working)` keeps an end and
  says whether a wake is due; `next(holds, now)` says whether it goes or why it waits
  (`Why::Off`, `Busy`, `PersonsQueued`, `Request`, `Paused`, `Typing(left)`, `Minute(left)`,
  `Hour(left)`, judged in that order); `take(now)` gives the `Notice` and starts the windows;
  `drop_waiting` is `d` and wakes turned off; `summary` is the row's words; `len` and
  `holds(worker)` are the workers strip's `wake waits (N ended)` and `in the wake` (ADR 0307).
- **The `all` barrier** is told, at each end and when the workers with that rule change
  (`all_changed`), whether one of them other than the one that ended still works. A wake that
  goes for another reason meanwhile leaves the ends the barrier holds waiting, so that one wake
  lists them all, as section 3 has it; `quiet` ends go with any wake.
- **Joining:** one entry a worker, its latest end, with the count of its ends since oso's last
  note (`3 ends since oso's last note`); a quiet end and a later waking one of the same worker
  wake. At most `MAX_WORKERS` (64) workers are listed; the ends of more are counted, `and N
  more workers`, and still wake.
- **The note:** `Notice::text` is section 2's, a line a worker; `Notice::line` the same parts
  joined with `, ` inside a worker and `; ` between workers, after a header of its own, at most
  512 bytes, then `; and N more`. A cost under a cent reads `under $0.01`, one that is no finite
  number at or above zero `cost unknown`; a reset time is cut to `23:59`. A name is shown only
  when `identity::cleaned` leaves it as it is; else the id's first 8 characters. A test checks
  that `sessions::send::for_claude` leaves both forms unchanged.
- **Constants:** `MINUTE` (60 s), `HOUR` (3600 s) and `IN_AN_HOUR` (20), `TYPING_QUIET` (20 s).

## Step 2a, as built (2026-12-13)

Step 2 is split in two, as the orchestrator chose for the author: 2a, native orchestrators and
native workers, with no change to the sessions record nor to `oso-core`; 2b, `session-wake` and
`session-wakes-toggle` with their `oso-core` request variants and the public API snapshot, and
the record's `wake` and wakes-off fields, which the author approved for it.

- **Settings:** `[sessions] wakes` (true or false, on unless set) and `[sessions] wake` (one of the
  five, `end` unless set), read as `mode` is: a wrong value is said, and the default holds. Each
  look applies them. Every worker has the configured rule until 2b.
- **A turn's end** (`sessions::native::ending`): one `TurnWatch` a native session takes each event
  before its rows do. At its `result`, the end: `turn ended`, or `failed: API error` for one
  `is_error`; its time, `duration_ms`; its own cost, the difference from the result before's
  cumulative `total_cost_usd`, none with no result before it, as after an `oso-restart`; and the
  addressees of the turn's own `SendMessage` calls, not a subagent's, whose result is no error, at
  most 32. An `aborted` result, a local command's, and one while the person's interrupt is in
  flight are no end. The tool decoder keeps a `SendMessage`'s `to` in `ToolInput::kind`, a
  subagent's type for `Agent`, so that no call grows.
- **A process's end:** one that failed, not by the person's stop, a switch or a resume, is
  `failed: process ended (exit N)`, with no word of a `SendMessage`. Any end of a worker's process
  frees what the `all` barrier held, with no other native worker of its space in a turn.
- **Whose:** a worker is a hosted session that is no orchestrator, whose `parent` is a space's
  current or earlier orchestrator. Its end is kept in one `Wakes` for the space, so a successor
  takes over what waits and the two windows. "It sent you a SendMessage" when it sent one to the
  messaging name of the space's current orchestrator or of the one that started it. The `all`
  barrier counts native workers only.
- **When it goes** (`app::sessions::hosting::native::wakes`): after the person's queues, each due
  wake goes to its space's running native orchestrator. Its holds: a turn runs, it is not running
  or a restart is under way; the person's messages wait; a request waits on the person; the queue
  is paused; the person's last key was under 20 s ago and the composer holds text. A wait on the
  clock (typing, the minute, the hour) sets the event loop's deadline. It is written as the
  person's message is, noted as `Rows::sent_wake`; a write that fails loses its ends, said in the
  echo area.
- **The row:** `Kind::Wake`: folded `▸ Woken by oso · proj ended`, open its lines three columns
  in, all in the dim face. Being sent, `…  Woken by oso · proj ended`, never its text as the
  person's. Known by the text oso sent, and, from a transcript or a sent text a restart carried,
  by its header. The waiting wake stands under the queue's rows, `▸ Woken by oso · proj ended ·
  after the turn · d drops it`; `d` on it drops it, said in the echo area.
- **The modeline:** `wake waits Nm` past the rates. `wakes off` comes with 2b's switch for one
  orchestrator.
- **Off:** with `wakes = false` no end is kept, and a waiting wake is dropped at the next event,
  said once.
- **Not yet:** a TUI orchestrator's wake waits, and a TUI worker's end is not seen (step 4); a
  waiting wake is lost at an `oso-restart` (step 4); the usage limit, as oso reads no
  `rate_limit_event`'s status; `Stopped` and `did not start`; the workers strip's `in the wake`
  (ADR 0307). Each unused item keeps an `expect(dead_code)` that names why.
- **e2e:** `crates/oso/tests/e2e/sessions/native/wakes.rs`, with one fake `claude`: a worker's end
  while the orchestrator's turn runs waits, the person's queued message goes first, then exactly
  one wake, its row oso's; and with `wakes = false`, none.

## Step 2b, as built (2026-12-13)

- **The record:** `Remembered` gains `wake` (`sessions::wake::Own`): a session's own rule, written
  as `"wake":"<rule>"` only when set, and an orchestrator's wakes turned off, written as
  `"wakes":false` only while off. An absent field is the default: the rule `[sessions] wake`,
  wakes on. A rule that is none of the five, or a `wakes` that is no boolean, refuses the line, as
  a bad `model` does. An older build drops both keys, which falls back to the default rule and
  wakes on: more turns, never more reach. A session an `oso-restart` carried takes them from the
  record as oso starts again.
- **`oso-core`:** two `RowAction` variants, `Wake(&'static str)` and `WakesToggle`, on the path
  `session-pin` takes: `SessionRequest::Row` in `*Spaces*`, `SessionRequest::OnBuffer` in a
  session's buffer. The public API snapshot gains those two lines.
- **`session-wake`** (`Person`): completes over the five, each with what it does, and refuses any
  other name; the host parses the name again. Only a worker of a space's orchestrator, current or
  earlier, takes one; its rule then stands in for `[sessions] wake` at each end.
- **`session-wakes-toggle`** (`Person`): only on a space's current orchestrator. Off, its workers'
  ends are not kept, a wake that waits is dropped, said in the echo area, and its modeline says
  `wakes off`; a successor orchestrator starts with wakes on.
- **Not yet:** the orchestrator's `session_wake` tool and the start tools' `wake` argument (step
  3); no key binds either command.
- **Tests:** unit tests of both commands' requests and refusals, the rules' list, and the record's
  lines, round trip and refused values; no e2e flow changed.

## Step 3, as built (2026-12-13)

Approved by the author on 2026-12-13, through the orchestrator, as proposed: the schemas, the
trust model, a start's `wake` from a caller that is no orchestrator refusing the whole start, and
the one protected change, the tool count in the e2e flow `agent.rs`.

- **`session_wake {session, wake}`:** `Change`, asks nothing, counted toward the rate, as
  `session_rename`. `wake` is one of the five; any other is refused as the call is parsed.
  - **Who:** only a hosted session that is its space's current orchestrator, else "session_wake
    is for a space's current orchestrator". Only on a worker of its own space, one whose parent is
    that space's current or an earlier orchestrator, the test the wakes use; an orchestrator,
    itself among them, is refused with "an orchestrator has no wake rule: the person turns its
    wakes off", any other session with "that session is no worker of your space".
  - **Order:** looked up, its reach checked, then admitted, so a call refused for reach is not
    counted.
  - **Reply:** `id`, `name`, `wake`, and `was`, the rule it had, its own or the person's default;
    a `note` when the person turned wakes off, in the configuration or for the caller, or when
    either of the two runs in a terminal. The echo area says `Agent: ORCH set WORKER's wake rule
    to RULE`.
- **A start's `wake`:** `start_worktree_session` and `session_start` take one of the five. From
  a caller that is no space's current orchestrator, the start is refused before the person is
  asked. The rule is set on the new session as its start is answered, before any end of its turn
  can be seen, and kept in the sessions record.
- **`session_state` and `session_list`:** a worker's row gives `wake`, its rule, its own or the
  person's default; a space's current orchestrator's gives `"wakes": false` only while its wakes
  are off, by the person's switch or the configuration. `space_status`'s short rows are as before.
- **The brief:** the report-back line's retry sentence is section 7's when the starter is its
  space's current orchestrator, runs natively with wakes on for it, the new session runs natively,
  and its rule is not `none`; else today's. The last condition narrows the approved text, as the
  orchestrator accepted: with `none`, nothing would tell the starter that the turn ended.
- **The MCP instructions:** one sentence, that oso wakes a space's orchestrator when a worker's
  turn ends with a note of its own, never the worker's words, and that `session_wake` chooses
  which ends do.
- **Layers:** the channel's parser keeps the rules' names (`WAKES`), as it cannot see the
  sessions module; a test there checks them against `Rule::EVERY`.
- **Tests:** unit tests of the parse and its refusals, the tools table, the reach rules, the
  reply's note, the tool list's hints and the brief's line; no e2e flow changed but the tool
  count.

## Step 4, as built (2026-12-13)

Approved by the author on 2026-12-13, through the orchestrator, as planned, with their answers
to two questions (section 2): a clean exit wakes no one, and neither does a failed start, so
`stopped` and `failed: did not start` left the list of states. The one protected change is a new
e2e flow, `space_wake_tui.rs`, and its line in the flows' `main.rs`.

- **TUI workers:** a hosted TUI worker's turn end is the tracker's `turn_ended` into idle, done or
  ready for review, kept as `turn ended` with no time, cost or `SendMessage` word. oso notes an
  Esc or C-c the person sends into its terminal while its turn runs; the end that follows is
  theirs, kept for no one. A process that fails, not by oso's stop or a switch, is
  `failed: process ended (exit N)`; a TUI worker that ends, or whose terminal is killed, no
  longer holds the `all` barrier, which now counts a TUI worker whose turn runs or waits in a
  dialog.
- **TUI orchestrators:** a due wake is taken once its turn ended, its input box is empty, no
  dialog asks the person, no line of oso's waits in it and no review's Enter does, then queued
  as one line with the `/add-dir`s, which go one at a time by the same path: typed once the
  person paused for 1 s, its Enter only while the box holds the line alone
  (`sessions::send::holds_line`, which `holds_command` became); else it stays in the box, not
  sent, and the echo area says so. A line whose orchestrator stopped, changed or had its wakes
  turned off before it was typed is dropped, said, with its ends. The line is
  `sessions::wake::notice::Line`, made only by `Notice::line`; `Outgoing::Wake` carries it, and
  a native session's composer refuses it.
- **What the person sees:** a TUI orchestrator's modeline says `wakes off` or `wake waits Nm`,
  as a native one's does; a space whose orchestrator does not run while ends wait for it says
  `(wake waits)` on its row in `*Spaces*`.
- **The restart:** a new key, `wakes`, carries each space's waiting ends (worker id, name, state
  from the fixed list, exit status or reset time, duration, cost, whether it reported, how many
  joined, whether it wakes and whether `all` holds it), the ends past the most a space keeps, and
  how long ago each of the last hour's wakes went. `carry::wakes` holds values only; an entry
  that does not read is left out, and all of it where it would not fit, never refusing the
  restart. `STATE_VERSION` stays 6, as approved; `carry/tests/keys.txt` pins the keys, and no
  fixture changed. Only the parent instance takes it. A waiting wake is in no native queue, so
  it holds no restart.
- **A native worker carried with its pipes** whose turn ends while oso restarts: its `result` is
  read from `rest`, as before, and wakes. Its cost is unknown then, as the cumulative cost before
  it went with the old instance, so its line gives none.
- **Tests:** unit tests of the interrupt keys, the carried state's round trip, bounds and
  refusals, each state's way through it, and the wakes' own carried form (the rates hold after
  it). The e2e flow `space_wake_tui.rs` types a native worker's end into an idle TUI
  orchestrator, holds it while the box has the person's text, and wakes a native orchestrator
  with a TUI worker's end.

## Verification without window runs

- Unit tests in `sessions::wake` and `sessions::native::queue` cover each rule, joining, the barrier,
  the windows, the holds (person's queue, a card, a pause, typing) and the notice's text.
- The e2e flows use the fake `claude` and run in CI or with `just e2e-remote`, never a full local
  `just e2e`.
- One probe of the real CLI (haiku, a scratch directory, a made-up worker), by whoever runs probes
  for oso-2: that a wake written to an idle `-p` orchestrator is replayed once and starts one turn,
  and how the model takes the `[oso]` line. A few US cents.

## Questions

For the author; the recommended answer first.

1. **The rules.** (a) `end`, `failure`, `all`, `quiet`, `none`, default `end`, as above. (b) Only
   `end` and `none`. (c) As (a), default `failure`, keeping the worker's `SendMessage` as the report.
2. **Whom a worker wakes once its orchestrator is replaced.** (a) The space's current orchestrator.
   (b) Only its own parent; a replaced one's workers wake no one.
3. **What the wake holds.** (a) oso's own words only: names, states, time, cost, whether it sent a
   `SendMessage`. (b) Also the last reply's first 300 bytes, fenced and labelled as the worker's,
   which puts a worker's words in a user message. (c) Only that something ended, no names.
4. **The worker's report.** (a) Stays its `SendMessage`; transcripts stay withheld from agents.
   (b) `session_state` gains `last_reply` (own space only, 4 KiB), so a worker may report by its
   last reply alone: amends ADR 0294's "a native session's transcript is always withheld", and a
   reply may quote what the person pasted into that worker.
5. **Who changes a rule later.** (a) The orchestrator with `session_wake`, and the person.
   (b) The person only; the orchestrator sets it at the start.
6. **The person's draft in a native orchestrator's composer.** (a) A wake waits while the composer
   holds text typed in the last 20 s; the draft is never touched. (b) It waits while the composer
   holds any text. (c) It does not wait.
7. **A TUI orchestrator.** (a) Typed as ADR 0185's `/add-dir`, under its conditions. (b) No wake: the
   person sees it in `*Spaces*` only; switch it native for wakes. (c) A bracketed paste left unsent.
8. **A worker that waits on the person** (a permission card or a question). (a) No wake: the person
   is already asked. (b) A wake when the person listed a tool in `orchestrator-answers` (ADR 0186),
   so the orchestrator may answer it.
9. **The rates.** (a) 1 a minute and 20 an hour per orchestrator, waiting past them. (b) Only 1 a
   minute. (c) A setting.
10. **A restart.** (a) Carry what waits, no version bump. (b) Recompute from a per-worker "last end
    delivered" mark in the sessions record, as romacs does, which also covers a crash.

## Consequences

- An orchestrator no longer depends on a worker remembering to report, and a failed or limited
  worker is noticed at once. The "send again in a minute" ritual goes.
- Each wake is an orchestrator turn the person did not start, paid from the same plan. The windows
  bound a loop to 20 extra turns an hour per orchestrator.
- The model reads the wake as a user message. Its form says whose it is and asks nothing; what it
  carries is oso's own facts. A worker can still steer the orchestrator through its `SendMessage`,
  as today, framed by the CLI as another session's.
- A TUI orchestrator gets wakes only while its box is empty and the person is not typing; a person
  who keeps a draft there holds them.

## Alternatives considered

- **A Stop hook in each worker** that calls oso: a hook per worker in its settings, which oso writes
  into no Claude Code file (ADR 0121); oso already sees every turn end.
- **The worker's last reply in the wake** (romacs's way): the worker's words would reach the
  orchestrator as a user message, unframed, which is the injection route this ADR keeps closed.
- **The CLI's inbox socket** to deliver a framed peer message: oso would read the registry's
  messaging tokens, which ADR 0121 forbids.
- **`run_wait`** (ADR 0128): a tool call that blocks while the orchestrator's turn stays open, which
  holds a restart and the prompt cache's clock.

## The default rule is `failure`, as amended

Amended on 2026-12-15, by the author's choice, through the orchestrator: "Just always wake only
when it failed. Not as a setting." As first decided (Q1 (a)), a worker given no rule, with no
`[sessions] wake`, had `end`, so each of its turn ends woke the orchestrator. Most such turns end
with the worker's own `SendMessage`, and the wake that followed was an orchestrator turn with
nothing new in it.

What holds now:

- **The built-in default is `failure`** (`Rule::DEFAULT`): a failed end wakes the orchestrator,
  and an end that went well is kept as `quiet`, listed in the next wake that goes and shown to the
  person (not kept since 2026-12-20, below). The five rules, `[sessions] wake`, `session_wake`, a
  start's `wake` and `session-wake` stay as they were, so the person or an orchestrator can still choose `end`.
- **The brief's report-back line** (section 7) counts on a wake only from a worker whose rule
  wakes on an end that went well, `end` or `all`; with `failure` or `quiet`, as with `none`, it
  keeps the retry sentence ("If SendMessage finds no NAME, oso may be restarting it: send again
  in a minute."), as such an end would wait for another wake. So a worker started with no rule
  gets that sentence again.
- **No migration:** a rule kept in the sessions record, or set in `config.toml`, holds. A worker
  that has none follows the new default from its next end; a carried waiting end keeps whether it
  wakes.

`Rule::DEFAULT` and `Rule::wakes_on_a_good_end` carry it out, checked by the unit tests of the
rules and the configuration. The e2e flows `sessions/native/wakes.rs` and
`space_wake_tui.rs` start their worker with `"wake": "end"`, as they check a wake on an end that
went well.

## An end that went well under `failure`, as amended

The author, 2026-12-20: under `failure` most ends go well, so a note of them stood under the
orchestrator's queue nearly all the time, as `▸ Woken by oso · docs-pass ended · with the next wake`.
It asked for nothing, and said "woken" of a wake that had not gone.

- **Under `failure` an end that went well is not kept:** it is not shown in the queue and is in no
  later wake. A failed end wakes as before. An end that went well does not take the place of the same
  worker's failed one that waits, so the wake still tells the failure.
- **The other rules do not change.** `quiet` still keeps each end and lists it in the next wake, for
  whoever chooses it. An orchestrator that wants each end gives a worker `end`, `all` or `quiet`; it
  can always read a worker's state with `session_state`.
- **The count in a line** is of the ends the note tells, as those that went well are not counted under
  `failure`: `the last of 3 ends this note tells`, in place of `3 ends since oso's last note`.
- **A waiting note that wakes no one yet** reads `▸ To tell with the next wake · docs-pass ended`. One
  that wakes keeps `▸ Woken by oso`.
- **No migration:** an end that an older oso kept and carried over `oso-restart` is told once with the
  next wake, or `d` drops it. What is carried does not say by which rule an end was kept.

## A worker with a queued message, as amended

The author, 2026-12-28: while a message still waits in a worker's own queue, the end of its turn
does not wake the orchestrator; one wake comes, after the last turn. A failure wakes at once, as
before. Until then each of those ends woke it under `end`, and told it that a worker was done that
went on at the same moment.

- **Held, not dropped.** The end is kept and wakes no one yet. The next one joins it, so the wake
  says `the last of 2 ends this note tells`, and gives the time and the cost of the last turn.
- **When the last turn ends well, or the worker goes on no more in any other way,** the wake goes:
  the message was taken back, refused or not written; the person paused the queue or edits its first
  message; the person interrupted the turn that the message started; or the session stopped, ended
  or was archived. oso looks at the worker after each event, rather than at each of these ways.
- **`all`** counts such a worker as one that still works, so its end releases no one's barrier.
- **Under `failure`** an end that went well wakes only for a new report ([ADR
  0352](0352-a-workers-report-checked-by-oso.md), section 6). That one is held in the same way.
  `quiet` and `none` do not change.
- **A message sent into the running turn that the agent had not read** counts as one that waits, as
  the next turn starts with it.
- **A message of another agent's that waits for the worker** ([ADR
  0370](0370-an-orchestrator-writes-to-a-worker-on-opencode.md)) counts as one of the queue (the author,
  2026-12-28), but not while the person's own queue is paused or edited.
- **Claude Code and opencode alike,** as the queue is oso's.
- **A worker in the TUI is not covered.** What Claude Code queues in its own interface, oso does not
  know: each end of such a worker's turn wakes as before, also while a message waits there.
- **Over `oso-restart`** a held end is carried as held, in one more field of the restart's state,
  `goes_on`, with no version bump. An older oso tells it with the worker's next end.
- **Seen by the person:** the orchestrator's queue says `▸ To tell with the next wake · proj ended`
  meanwhile, as for the ends that `all` holds, and `d` drops it.
