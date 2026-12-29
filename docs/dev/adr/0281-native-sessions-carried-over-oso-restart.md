# 0281. Native sessions carried over `oso-restart`: their pipes handed over, their turns going on

- Status: Accepted, amended by 0296, 0302, 0312 and 0341; built in steps P0 to 6 (2026-12-13); section 6's "the process ends in the gap" amended to what was built (2026-12-13)
- Date: 2026-12-12

## Context

- A native session is `claude -p` with stream-json on its standard input and output, a pipe
  child started through `oso-platform::process` ([ADR 0165](0165-native-claude-sessions-the-route.md)).
  Its permission, question and plan asks come on its own stream as `can_use_tool`
  ([ADR 0195](0195-a-native-sessions-requests-over-its-own-stream.md)).
- `oso-restart` ([ADR 0133](0133-keeping-terminals-over-an-update.md)) already keeps terminals:
  the instance going stops reading each PTY, and hands a second descriptor of each master to the
  new instance over the private socket pair with `SCM_RIGHTS` (`carry/fds.rs`, `carry/going.rs`
  step 3). The new instance reads only once the instance going has gone. A TUI session in a
  terminal so keeps its turn, and its `oso mcp` bridge finds the new instance through the
  follows record (`channel/mcp/follows.rs`).
- A native session does not. ADR 0165 part 4b makes the restart wait until every native session
  is idle and no card is open (`app/sessions/hosting/native/holds.rs`, `app/restart/wait.rs`).
  Part 4c then ends each process (input closed, `SIGTERM` to its group, `SIGKILL` after 5 s;
  `app/sessions/hosting/native/restarting.rs`), and the new instance runs `--resume`, carrying
  the id, mode, model and effort (`carry/natives.rs`). Part 4b's amendment asks first about
  background work, which the end kills. Q8 (a) said passing the pipes "comes later if wanted".
- The cost, seen daily: a restart after an install waits for every agent's turn, which an
  orchestrator's sessions may keep busy for a long time; a card left open holds it; and the
  background shells and monitors a turn started are killed.
- The romacs survey (oso-2's `romacs-survey-report.md`, section 1; romacs is GPL-3.0, read only,
  nothing copied) compared two designs. (A) hands the pipes over at the restart, with no new
  process. (B) keeps a host process per session that outlives the editor, which survives a crash
  too but reopens ADR 0133's rejected option B (a process holding the person's full authority
  while no oso runs, its own socket trust, its own update problem). The author chose (A) first
  (2026-12-12, through oso-2's orchestrator). (B) may come later and is not decided here.
- The survey also ran romacs's MCP relay: a call caught by an editor's restart is answered
  "outcome unknown" if it was sent, and held, then "not executed", if it was made in the gap
  (`crates/romacs-mcp/src/reconnect.rs:1-60` in romacs). oso's bridge today fails both with a
  broken connection, and its agent cannot tell a call that ran from one that did not.

### What was checked against `main` (1cd4815bd)

- The survey's oso facts hold. Places that moved or were not named: the reader is
  `sessions/stream.rs` (`oso-native-read` reads standard output with a blocking `BufReader`;
  `oso-native-write` owns standard input; `oso-native-err` keeps stderr's end); the exit's kill
  is `App::kill_native_sessions` (`hosting/native/end.rs`); the state is at version 6, and a field
  that guards a security property bumps it (ADR 0133, "Versions"; `carry/tests/keys.txt`).
- `system/init` comes with each turn, so a process carried mid-turn sends none until its next one.
- `--include-partial-messages` is on: a block streams by deltas, and the whole message finds its
  row again by its message id (`native/rows.rs`).
- A request carries at most `ControlStream::MAX_FDS` (64) descriptors. A native session needs
  three.
- The PTY reader waits with `poll` and a wakeup pipe (`oso-platform` `process/pty/unix.rs`), so
  an export can stop it between reads. The native reader has no such wait: it blocks in `read`.
- A carried terminal's process is no child of the new instance: it is known by its id and its
  start time (`oso-term` `thread/handoff.rs`, `process::start_time`), as a bridge's slot is (ADR
  0121, "A bridge slot is kept for its first process, as amended").

## Decision

`oso-restart` hands each running native session's three pipes to the new instance, as it hands
PTY masters. The `claude` process is the same one before and after; its turn, its open card and
its background work go on. `--resume` stays only as the fallback.

### 1. What the person sees

- `M-x oso-restart` with a turn under way, or a card open, no longer waits for it. The new window
  shows each carried session in its window (ADR 0165 part 4c-2), its earlier rows read again from
  Claude Code's transcript (part 5a), then one note, "Carried over oso-restart.", and the turn
  goes on: the spinner, the status line, the next rows.
- A reply that was streaming at the moment of the restart shows whole once its message ends, not
  delta by delta (question 7).
- A card that was open shows again, with the same choices; answering it lets the turn go on.
  Nothing answers it while no oso reads.
- Part 4b's question about background work is not asked for a carried session: its background
  work keeps running.
- What still holds the restart, briefly, is in section 3. A draft or a queued message still
  refuses it (ADR 0165 Q4-4).
- When something fails, the echo area says which fallback was taken (section 6).
- An agent in a carried session sees its oso tool calls caught in the gap answered as section 7
  says.

### 2. The instance going

- **Which sessions.** Every native session whose `claude -p` runs, idle or not, that is not held
  (section 3) and was given a message. One given no message is ended as today.
- **Stopping the reader at a line boundary.** The reader waits for its pipe with a wakeup, as the
  PTY reader does (`oso-platform`, section 8). The export asks each stream to pause. The reader
  stops after a whole line, never part way through one, and hands on, through the same delivery
  as its events, a `Paused` report with the bytes it read past that line (`rest`). The UI thread
  has then applied every event before it. A pause not reached within the export's time, or a
  `rest` over 1 MiB, stops the restart (question 3).
- **The writer** writes what waits in its queue, then gives back standard input. A queue not
  drained within the export's time stops the restart (question 3).
- **The error reader** pauses the same way. What it kept of stderr's end stays here.
- **The state** gains an optional field, `native_carried[]`, written by `carry` (one entry a
  session, at most 64), with what the new instance cannot read again from the transcript:
  - the session id, the process's id and start time, and its bridge's id and start time (the
    ADR 0121 slot, as `terminals[].session.bridge`);
  - the turn: under way or not, since when, and whether it compacts;
  - the permission mode the process has now, as its stream last said (not the next start's,
    `ModeState::carried`), the model and effort in use, and ADR 0181's remote state as it is;
  - the last `system/init`'s fields that `wire::Init` keeps, and what the control layer kept of
    `initialize` (its commands and models; nothing of the account);
  - the next control request id, so that the new instance never reuses one;
  - each open `can_use_tool`: its request id and the request's line as the CLI wrote it, sent as
    a piece (`carry::pieces`), never what the card drew. The new instance makes the card again
    from it, with ADR 0195's reader and rules;
  - the texts oso sent that the CLI has not replayed yet (at most `MAX_WAITING`), so that their
    replay is still the person's message (`Rows::sent`);
  - the to-do strip's items and the background task count;
  - `rest`, as a piece.
- **The descriptors** go after the masters, in a new step of the order, `take-pipes`: standard
  input, output and error of each entry, in the entry's order, at most 21 sessions (63
  descriptors) a request. `oso dev`'s supervisor relays them the same way (`dev/restart.rs`): the
  two orders stay one.
- **The exit** leaves out of its kill every session whose pipes the new instance said it holds.
  The instance going then closes its own copies by exiting.
- **A restart that stays here** after the pause, for any reason, resumes each paused stream: the
  reader goes on from `rest`, the writer takes its queue back, and nothing was lost. The new
  instance drops the pipes it took, closing its copies only.

### 3. What still holds the restart (amends ADR 0165 part 4b)

- A turn under way, and a card open (`busy`), no longer hold it.
- What still holds it, as each ends by itself in seconds and cannot be carried part way: a
  process starting; an interrupt (its resume); a switch to or from the TUI; a stop oso is making;
  a send that waits for a dictation's fix; a side question (`/btw`) under way; and a control
  request oso sent and the CLI has not answered (a mode, a model, `get_usage`).
- The wait itself, its echo, `C-g` and its 2 s hold are part 4b's, unchanged.
- *Amended 2026-12-13 (the author's choice):* a message in a session's queue holds it too. No
  restart carries a queue, and one waiting would refuse it; each message goes once the turn
  ends, and is then carried as a text sent and not replayed. So the wait lasts at most the
  turn under way, and only while something is queued.

### 4. The new instance

- **It says it can.** Its `hello` adds `native_pipes: 1`. Only then does the instance going carry
  native sessions (section 6, version skew).
- **It holds the pipes** once `take-pipes` came, and reads nothing until the instance going has
  gone, as for the masters (ADR 0133 step 2, order step 5). One instance reads each pipe at a time.
- **Each entry is checked:** the record of sessions has the id as a native session with its
  buffer; the process with that id still has the start time carried; and the three descriptors are
  pipes. An entry that fails is not adopted: the new instance closes its copies, sends the process
  `SIGTERM` if its start time still matches, and resumes the session with `--resume` as part 4c
  does, saying why.
- **Adopting.** The session's buffer reads its earlier rows from the transcript as part 5a does,
  on `oso-native-past`, within its time. Then `rest`, then the stream, are read as any stream, by
  a reader that knows the process only by id and start time (section 8). A message or a call whose
  id the rows already show from the transcript is not shown again, by part 5b's ids; a delta
  whose block began before the restart is dropped (question 7). The carried state sets the turn,
  mode, model, effort, init, remote state, strip and the next request id.
- **Cards.** Each carried `can_use_tool` is read again as if it had just come, and its card shown.
  Its answer goes to the same process by the same request id.
- **Trust.** Nothing new runs: the process runs already. Its trust was judged at its start; the
  restart does not judge it again. A carried session whose project is no longer trusted is still
  carried, as a carried terminal is.
- **Its end.** The reader sees standard output end, then looks every 20 ms until the process
  with that id and start time has gone, and says the end with no status (the new instance cannot
  reap it: it is no child of it). It signals nothing of what is left of the group once the leader
  has gone (question 6).
- **A stop or an interrupt** signals the process, or its group while its leader is the process
  carried, checking the start time just before.

### 5. The agent channel and the bridge (amends ADR 0085, notes ADR 0121)

- The agent channel is off during the restart and comes back as ADR 0133 says. Reach is unchanged:
  `oso-restart` is `Person`, and an agent-asked restart stays as ADR 0230 gates it.
- **A call oso had not started** when its channel stops is answered "not executed: oso is
  restarting; call again" rather than having its connection cut.
- **The bridge (`oso mcp`)**:
  - A call written to oso that gets no response because the connection broke is answered, as an
    error, "outcome unknown: oso restarted while this call ran. Look at the state before calling
    it again." It is never sent again by the bridge.
  - A call made while the bridge cannot connect is held, and connecting is tried again every
    250 ms, for up to 20 s while a restart is likely (the instance it knew still runs, or a
    follows record names one that does), else 2 s. If it connects, the call goes; if not, it is
    answered "not executed: oso is restarting; call again shortly."
  - `initialize`, `ping` and `tools/list` are answered by the bridge itself as today, and the tool
    list does not change in the gap.
  - No file is written to mark a restart: the follows record and the process ids say enough.
- A carried native session's bridge keeps its slot (ADR 0121): the state carries its id and start
  time, as for a terminal's session.

### 6. Failures and version skew

- **The new oso does not say `native_pipes`** (an older build): the instance going stops it, as a
  refused version is stopped, and goes back to waiting as part 4b does, saying "the new oso cannot
  take a running session over: oso-restart waits for claude: NAME to be idle". Once idle, it
  restarts the way of today (part 4c): ends, carries `native_resumes`, and the new one resumes.
  With no native session running, it restarts at once.
  - *Amended 2026-12-19 (the author's choice; built 2026-12-20):* a new oso that says
    `host_looks` looks at each host before the export, and may find that it cannot attach some.
    The fallback is then each such session's, not every session's: it alone is waited for, ended
    and resumed, and the others go over as they run ([ADR
    0312](0312-a-host-per-native-session-that-outlives-oso.md), "The hosts looked at before a
    restart, as amended"). A new oso that does not say `native_pipes` or `session_hosts` still has
    all of them ended, as above.
  - *Amended 2026-12-12 (`oso dev`'s order; the author's choice):* `oso dev`'s supervisor asks
    the new instance's `version` before the export, and a new instance that does not say
    `native_pipes` gets the sessions as today, without the wait for idle: the export carries
    none running, the exit ends them, and the state resumes them (part 4c under `oso dev`).
    A turn under way then ends with the old instance, as it does today. Only `oso-restart`'s
    pair waits for idle.
- **An older instance going** never carries pipes: the new instance reads `native_resumes` as
  today.
- **Something fails before the new instance holds the pipes** (it does not start, refuses the
  state, a pause or a writer not done in time): the restart stays here and says why, and every
  stream reads again (question 3). No turn is ended.
- **The process ends in the gap:** the new instance finds its output ended at once, and resumes
  it with `--resume` as part 4c does, saying "claude ended during oso-restart: resumed".
  - *Amended 2026-12-13 (step 6; the author's choice), to what step 5a-1 built:* a process
    found ended when the new instance takes it over (its id with that start time no longer
    runs) is resumed so. One whose output ends after it was taken over is not resumed: that
    end cannot be told from one later, or from one on purpose, and resuming it could start a
    second process for a session that had ended. It stops, saying "claude ended: it came over
    oso-restart, so how is not known."
- **The new instance crashes after the old one has gone:** the pipes' oso ends close with it, and
  each `claude` ends as it would if oso crashed today, as a carried terminal does. Option (B) is
  what would survive it.
- **The bridge is the old binary** for the life of a carried process, as it is for a carried
  terminal's `claude`. An older bridge fails calls in the gap as today.
- **No `STATE_VERSION` bump (question 8).** The new field carries security properties (the mode, the
  remote state, an open ask), but only a reader that said `native_pipes` is sent it, so no older
  build can drop them. `keys.txt` records the field at version 6.

### 7. Security (REVIEW.md)

- **The pipes are the person's full authority** over the session. They go only over the private
  pair to the parent's own child, or through `oso dev`'s supervisor, exactly as PTY masters do
  (ADR 0133's T-socket does not arise). Nothing listens.
- **T-keep still does not arise:** while no oso runs, only the `claude` process itself holds its
  pipes, as a terminal's program holds its PTY. No host process is added (option (B) stays
  rejected, ADR 0133).
- **No pid is signalled on its id alone:** every signal checks the start time just before. The
  group is signalled only while its leader is the process carried (question 6).
- **A carried ask is made again from the CLI's own line,** with the same reader and limits as a
  live one, so the state cannot make a card show other than what the CLI asked. The state comes
  only from the parent.
- **The mode carried is the process's own.** The host shows what the CLI has, never a mode that
  asks less.
- **No new process path, no network, no new file written.** The transcript is read as part 5a reads
  it.

### 8. Code

- `oso-platform::process`: a process known by id and start time (`Carried`: `signal`,
  `signal_group` while it is the leader, `ended`); and the PTY's wait with a wakeup, made to serve
  any readable descriptor. Both reuse the existing `poll` and `kill` call sites: no new `unsafe`
  block is expected, but two are moved. No kqueue: polling every 20 ms after the end of output
  costs nothing while the process runs (question 6).
- `sessions/stream.rs`: `Stream` over either a child or a carried process; pause, resume and
  adopt.
- `carry`: `native_carried` (field, pieces, `take-pipes`, the batching), `hello`'s capability, both
  orders.
- `app/sessions/hosting/native`: holds narrowed, pause before export, the exit's kill, adopt,
  fallbacks.
- `channel/mcp` and `channel/server`: the gap's outcomes.
- No new crate, no new crate edge, no new public trait. New public items in `oso-platform` (above).

### Steps

Each is one PR; sizes are rough, with tests.

- **P0 (this ADR, and probes).** Two probes with the real CLI against a stub of the Messages API
  on 127.0.0.1, with no login (see "P0, as measured"): (P1) a turn whose standard output is not
  read for 30 s, then read by another process, loses and repeats no line; (P2) a `can_use_tool`
  left unanswered for 5 min, then answered by another process, is still taken. The order of a
  line's transcript write and its stdout line needs no probe: section 4 removes duplicates by id
  in either order, and step 6's flows cover oso's side. Docs only. **S.**
- **1. `oso-platform`: a carried process and a wait with wakeup.** **S** (~250 lines).
- **2. The bridge's gap outcomes**, and "not executed" from a channel that stops. Independent of
  the rest; it helps a terminal's TUI session today. **S–M** (~350).
- **3. `Stream`: pause, resume, adopt, end without a child.** **M** (~500).
- **4. `carry`: the field, `take-pipes`, the capability, both orders.** **M** (~600).
- **5a. The new instance adopts** (says `native_pipes` only from here). **M–L** (~700).
- **5b. The instance going carries**: holds narrowed, the pause, the exit's kill, the skew
  fallback. **M** (~500).
- **6. End-to-end flows** with the stand-in `claude`: a turn across `oso-restart`; a card answered
  in the new instance; a process that ends in the gap; an older new instance (a dev hook that drops
  `native_pipes`) waiting for idle; a bridge call in the gap. Docs: `architecture.md`, ADR 0165's
  status line. **M** (~500).

## P0, as measured

Measured on 2026-12-12 with CLI 2.1.346 on macOS, against a throwaway stub of the Messages API on
127.0.0.1. No login was used: a dummy `ANTHROPIC_API_KEY`, `ANTHROPIC_BASE_URL` pointing at the
stub, a scratch `CLAUDE_CONFIG_DIR` and directory (mode 0700), and
`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`, `DISABLE_TELEMETRY`, `DISABLE_ERROR_REPORTING` and
`DISABLE_AUTOUPDATER` set. The CLI looked for keychain items named after the scratch directory;
a `security` stand-in first on `PATH` refused each lookup, so the keychain was never read. The CLI
ran with ADR 0165's arguments and `--permission-prompt-tool stdio`. The stub and its files were
deleted afterwards.

- **P1: output left unread, then read by another process.** The stub streamed a reply of 600
  numbered text deltas, one every 50 ms. The probe read up to the first delta, kept the 488
  bytes its buffer held past that line (the `rest`), and read nothing for 30 s. It then passed
  duplicates of standard input and output to a second process and closed its own copies. The
  second process read on, and once the turn's `result` came, sent a second message on the input
  it was given, which got its own `result`. Across the first reader, the `rest` and the second
  reader, all 621 lines (560 KB, far beyond a pipe's buffer) parsed, and each of the 600 deltas
  came exactly once. The whole message held all 600, and the CLI exited 0 when the input closed.
  The stub finished sending 34 s after it started, during the pause: the CLI kept reading the
  API while its output was blocked, holding what it had not written yet. It neither failed nor
  timed out.
- **P2: an ask left open, then answered by another process.** The stub's reply asked to `Write`
  a file in the scratch directory. A `can_use_tool` came (`tool_name`, `input`, `tool_use_id`,
  `description`, `display_name`, `permission_suggestions`). The probe answered nothing for 300 s,
  and the process stayed alive and quiet. Then a second process, given duplicates of the pipes,
  answered `allow` with the same request id. The CLI wrote the file, sent the tool's result to
  the stub, ended the turn with `result` and exited 0. The CLI writes the answer back to its
  output as a `control_response` line before the tool's result, which the new instance's reader
  has to take as the stream's own.
- **Not measured:** an ask left open for longer than 5 min; a real model's API stream; an output
  left unread for longer than 30 s.

## Step 2, as built: the bridge's outcomes for a call caught in the gap

Built on 2026-12-12. The author approved the agent channel's changes through oso-2's orchestrator:
"not executed" for a request not handed on, the two outcomes and the hold, and one sentence of
the bridge's instructions.

- **When a call is held (the author's (a), 2026-12-12), amending section 5.** Section 5 held a
  call while the instance `--pid` named still runs or a follows record names one. A hosted
  session's bridge always has `--pid`, so a call would also have been held 20 s each time the
  person turned the channel off. Now a call is held only if its line's connection broke under a
  call within the last 60 s, and a restart is likely as section 5 says. A bridge that never
  connected, or whose connection broke longer ago, fails at once as before. A hold that runs out
  forgets the break, so the next call fails at once: a person who turns the channel off costs
  an agent at most one hold. `channel/mcp/gap.rs`. (Amended 2026-12-29: the bridge also hears its
  connection end between calls, which counts as a break under a call; ADR 0121, "A bridge
  connects again by itself".)
- **What is held.** A call that never reached oso, because connecting or writing failed, or that
  oso answered with its restart refusal. It is sent again every 250 ms for up to 20 s, and the
  agent's cancel or end stops the hold. A connection whose `version` call broke before its answer
  counts as not reached, as no tool ran.
- **The words.** A call sent with no response: "outcome unknown: the connection to oso broke
  while this call ran (oso may have restarted), so it may or may not have run. Look at the state
  before calling it again." It is never sent again. A hold that runs out: "not executed: oso is
  restarting; call again shortly." The bridge's instructions add: "A call answered 'outcome
  unknown' may have run: look at the state before calling it again; one answered 'not executed'
  did not run."
- **oso's side.** `oso-restart` stops the agent channel through
  `App::stop_agent_channel_for_restart`, which marks it (`Channel::restarting`) before it drops
  it. The serve loop then answers a request it read but had not handed to the UI with "not
  executed: oso is restarting; call again" (`channel::wire::RESTARTING`,
  `channel/server/restarting.rs`), and closes the connection. Any other stop closes it with no
  word, as before. A request handed to the UI whose wait the stop cuts gets no answer: it may
  have run.
- **Known limit.** A request still on its way when the channel's reader saw the stop gets no
  answer, so the bridge reports it as outcome unknown although it did not run. The window is one
  read of the reader's.
- **Tests.** `channel::mcp::gap` (what did not run, what broke, the minute), `channel::mcp::
  tests::gap` (unknown and never sent again; held until the new instance takes it; the
  restart refusal held; a hold that runs out, and the next call not held; no hold when never
  connected or no restart is likely; a cancel during a hold), and `channel::server::tests` (the
  restart's answer to a request read but not handed on, and none for another stop). Under test
  the hold is 300 ms and the retry 20 ms.
- **New public items:** none. `oso` is a binary; nothing in `guardrails/public-api` changed.

## Step 3, as built: the stream pauses, resumes and is adopted

Built on 2026-12-12. The author approved (a) and (b) below through oso-2's orchestrator, on
2026-12-12. Nothing in the app pauses or adopts yet: steps 5a and 5b do.

- **(a) Copies, not the pipes themselves, amending section 2.** Section 2 has the writer "give
  back standard input". Instead, each thread that stops for a pause copies its pipe
  (`File::try_clone`) for the export, and keeps its own. The instance going closes its copies by
  exiting; one that stays goes on with them. No copy is held while the stream runs, so that
  closing standard input still ends the CLI's input. `Stream::take_pipes` gives the copies once,
  after `Out::Paused`; a resume drops those not taken.
- **(b) The order of the pause, amending section 2.** The writer goes first: it writes what
  waited before the pause was asked, then stops. Only then do the readers stop: the error reader
  at once, the reader after a whole line, once the error reader has. If the readers stopped
  first, a CLI whose standard output is full might stop reading its input, and the writer would
  not finish within the export's time. A pause is a marker at the end of the writer's queue, in a
  place of its own beside the lines' and the answers'.
- **`rest`.** It is every byte read past the last whole line, so it includes a line read in
  part, and may be up to `MAX_LINE` (16 MiB); the 1 MiB check that stops the restart is step
  5b's. A line too long to read, which the reader skips, delays the pause to its end, as its
  bytes are gone.
- **Waiting.** The reader and the error reader wait for their pipe with step 1's
  `wait_readable` and a wakeup each (two pairs of descriptors a session), and read only once it
  can be read. Off Unix a read waits for the pipe, as before, and a pause waits for the next
  output: no wake pair is made there, as none could be woken (fixed in step 4, after #1109 had
  the stream make them everywhere and so fail to start on Windows).
- **The error reader** keeps its pipe once it has ended, so that a pause still takes it, until
  the stream ends.
- **Adopting** (`Stream::adopt`, Unix only) refuses a descriptor that is not a pipe, reads `rest`
  before the pipe, and writes nothing first: the CLI has had its `initialize`. The process is a
  `Carried` (`sessions/stream/process.rs`): its interrupt, stop and kill check its start time just
  before each signal, and signal its group only while it leads it. Once its output ends, it is
  looked at every 20 ms until it has gone, its end said with no status, and nothing of its group
  signalled. If its threads cannot start, its group is killed, as a child's is.
- **A stop or kill during a pause** lets every thread go on to the end, and no pause is taken
  again.
- **The app**, until step 5b, resumes a stream that says it paused
  (`App::native_paused`).
- **Code.** `sessions/stream.rs` was split by job: `process.rs` (a child or a carried process),
  `pause.rs`, `read.rs` (the line reader, the readers), `write.rs` (the queue, the writer) and
  `batch.rs`. `pause`, `take_pipes`, `adopt` and `Out::Paused`'s `rest` carry
  `expect(dead_code)` outside tests until step 5 uses them.
- **Tests.** `sessions::stream::tests::pause`, over real pipes with `cat` standing in for the
  CLI: a pause after every event before it, and a resume that loses and repeats nothing; a pause
  part way through a line; the writer before the readers; the copies, once and only while
  paused; a stream adopted from a paused one, reading its `rest` and writing to the same process,
  with no status at its end; a stop during a pause; only pipes adopted. Today's stream tests carry
  over, the line reader's among them.

## Step 4, as built: the field, `take-pipes`, the capability and both orders

Built on 2026-12-12. The author chose (a) and (a) below through oso-2's orchestrator, on
2026-12-12, and confirmed question 8's "no bump". Nothing says `native_pipes` and no export
writes `native_carried` yet: steps 5a and 5b do. Until then every restart runs as before.

- **(a) The CLI's own lines.** `init`, `control` and `todo` are items holding the lines the CLI
  wrote (`system/init`, the `initialize` response, the last TodoWrite), as an open ask's is, read
  again by the same readers in step 5a. A state can then make nothing a live line could not.
- **(a) `ImportPipes`, then `ImportTerminals`.** Once the instance going has gone, the new one's
  UI thread is asked `ImportPipes { first, count }` for each batch, then `ImportTerminals`, which
  still says that it has gone. Both orders use the same ops, and the dev socket's 64 descriptors
  a request hold.
- **What crosses the pair.** The hello may say `native_pipes: 1`; only the number 1 counts. The
  export is told so (`ExportState { native_pipes }`). After the masters, `take-pipes {first,
  count}` brings the pipes of entries `first..first + count`, three each (stdin, stdout,
  stderr), at most 21 sessions (63 descriptors) a line (`pair::SESSIONS_A_LINE`). The new
  instance refuses, closing what came, a line before the state, one not starting at the next
  entry, one past the entries, or one not bringing 3·count descriptors. A refusal, or a hand-over
  that gives fewer, keeps the instance going (`Stayed`). An export that carries sessions to a new
  instance that did not say `native_pipes` stops it before the state goes: step 5b must not export
  them then.
- **Held until gone.** The new instance holds the pipes beside the masters and gives them to its
  UI thread only once the instance going has gone, and only if every entry's came; otherwise they
  close, as on a `stay`.
- **`oso dev`.** The supervisor reads `native_pipes: 1` from the new instance's `version`, asks
  the old one's export with `native_pipes: true`, takes the pipes with `hand-over-pipes
  {generation, first, count}` after the masters, and gives them with `import-pipes {first,
  count}` once it has stopped, before `import-terminals`. Both methods are dev-only and parent
  only, as the masters' are. The descriptors' steps moved to `dev/restart/handed.rs`.
- **The field.** `native_carried[]`, at most 64 entries, each the `native_resumes` entry's keys
  with `process` and `bridge` as `terminals[].session.bridge` writes them (`{pid, started}` in
  microseconds), `turn {running, ran_ms, compacting}`, `next_request`, `background`, and the items
  `init`, `control`, `todo`, `asks[] {request_id, item}`, `sent[]` and `rest`. A state refuses
  as a whole: more than 64 entries, an item named twice, missing or too long (a line 16 MiB,
  a text sent 64 KiB, `rest` 1 MiB), more than 16 asks or texts, or a session carried twice or
  both carried and named to resume. An entry whose values do not read is left out, and step 5a
  resumes its session. `keys.txt` records the field at version 6.
- **The app** refuses `HandOverPipes` and `ImportPipes` until steps 5a and 5b; what came with
  them closes.
- **Code.** `carry/native_carried.rs` (the field, `batch`), `carry/format/facts.rs` (moved out
  of `format.rs`, which had no room), `pair.rs`, `going.rs`, `going/start.rs`, `coming.rs`,
  `op.rs`; `dev/protocol.rs`, `dev/restart.rs` and `dev/restart/handed.rs`.

## Step 5a-1, as built: the new instance takes a carried session over

Built on 2026-12-12. The author chose (a) for questions 1 and 4 of step 5a's plan, and oso-2's
orchestrator (a) for questions 2 and 3, on 2026-12-12; step 5a is split in two. In 5a-1 the
app takes over what a state sent by its parent carries running, but no instance said
`native_pipes` until 5a-2, and none exports `native_carried` until 5b: nothing is taken over in
use.

- **(Q1 a) The to-do strip.** The `todo` item holds the CLI's own lines of the last to-do
  call and its result, one a line, read again through the strip's `apply`. Task lists, which
  build up over several calls, are not carried: the strip shows nothing until the next update.
- **(Q2 a) Repeats.** The transcript is read after the pause, so the stream may say again what
  it drew. For a session taken over only, a message whose id the rows hold is dropped, until the
  first one they do not; from there nothing is. Live sessions are as before.
- **(Q3 a) The transcript's own deadline**, as at a start: a read not done in time takes the
  session over with no earlier rows, and says so as a start does.
- **The order.** `import-state` keeps the entries, with their items' text; `import-pipes` (the
  parent only) holds each entry's three pipes, refused for an entry not carried, one that has
  them, or the wrong count. Once the instance before has gone and the record is read, each is
  taken over before the sessions named to resume are resumed. A stay drops both.
- **The checks.** The record has the id as a stopped native session with its buffer, its pipes
  came, and the process with its id still started when the state says (`Carried::runs`);
  `Stream::adopt` checks that each is a pipe. One that fails is sent `SIGTERM` if it is still
  the process carried, and resumes as part 4c's do; the echo area says why. A session the record
  does not have is sent `SIGTERM` too: no buffer could show it.
- **Taking over.** On `oso-native-adopt`, the transcript after the rows (`may_have_gone_on`),
  then "Carried over oso-restart.", then the stream after `rest`. Before that thread starts, on
  the UI thread: the CLI's `system/init` and `initialize` answer are read again through the
  events a live stream gives, then the mode the entry carries (`ModeState::adopted`: the
  process's, taken as the person's choice), the model and effort, the next request id
  (`Control::asked_before`), Remote Control on with the place it was connected in
  (`Remote::carried_on`), the turn (the tracker's `since` is the turn's start:
  `Job::StartStream` carries how long it ran), compacting, background work, the to-do strip and
  the texts sent. Each open card is made again from the CLI's line by the reader a live one goes
  through (`stream::asked`), once the stream is here, for the same process.
- **The record.** `carried`, `started` and the process's id as for a carried terminal, and the
  bridge's slot from `bridge` (`restored_bound`): the bridge's admission is the rule a carried
  terminal's passes. The slot on the sessions' socket is not carried, so its bridge is admitted
  there by the process and start time alone.
- **Its end.** A carried process ends with no status: the session says "claude ended: it came
  over oso-restart, so how is not known." and stops, not failed.

## Step 5a-2, as built: the new instance says it takes sessions over

Built on 2026-12-12. The new instance's hello on `oso-restart`'s pair, and `version` on the dev
socket that `oso dev` reads, say `native_pipes: 1` (`carry::native_carried::native_pipes`), on
Unix only: elsewhere a carried process's pipes cannot be read, and the field is null. The
instance going reads only the number 1 as yes, so that a later meaning is never misread. Saying
it changes nothing in use yet: the export reads no flag and writes no `native_carried` until
5b, so each session still ends and resumes as part 4c's do.

- **End to end** (`sessions::native::taken_over`; the name `adopt` was taken by part 4e's
  flow). The flow drives the two instances as `oso dev`'s supervisor does. The instance going
  does not hand over its own process until 5b, so the flow starts the session's process
  itself, a fake, and carries it in the state in place of the session's resume, with one open
  ask. The new instance says `native_pipes`. Then the ask comes back as a request whose answer
  goes to the same process, the stream goes on, the next message goes there too, nothing
  resumes, and the end with no status says so and is no failure. With no pipes passed, the
  process gets `SIGTERM` and the session resumes with `--resume` in its mode.
- **What it found.** Reading a session's earlier turns ended the last one, as no process ran
  it: its calls unfinished and the turn folded. A taken-over session's process does run it, so
  an open ask never found its call and was never shown. A session taken over with a turn under
  way now has its last earlier turn left open (`Rows::turn_goes_on`): its calls wait, and the
  stream's result ends and folds it as a live turn's. A read given up, a turn's end, or the
  process's end forgets it.
- **And a stopped session's read.** The new instance shows the session again before the
  instance going has gone, and a stopped session shown reads its earlier turns (part 5c), as
  no process runs them, so that read ended the turn too, and the takeover's read only followed
  it. A session the state carries running reads none as stopped: its takeover reads them all
  (`Adopting::holds`), or its resume, if it is not taken over.
- **No `initialize` again.** The new instance sends none: the answer the state carries
  (`control`) is read again, and with none, the CLI's own answer, if it comes on the stream, is
  still taken by its fixed id, after the wait too. With none in 10 s, tier 2 is off, as in the
  instance before.

## Step 5b-1, as built: the instance going carries its sessions

Built on 2026-12-12. Step 5b is two PRs: 5b-1 carries the sessions, with the restart's holds
unchanged, so that each one carried is idle; 5b-2 narrows the holds (section 3) and has the
skew fallback wait for idle.

- **The reader keeps the CLI's lines** (`sessions/stream/kept.rs`): the last `system/init`
  line, the answer to `initialize`, and the main thread's last `TodoWrite` call with its result
  (question 1 (a)). It hands them on with the pause, as `rest` goes.
- **The pause is part of the terminals' export** (`export_with_terminals`), which both orders
  ask for whenever the new instance has a terminal library, as every build that says
  `native_pipes` does. Each session that would resume (section 2) pauses, and the export
  replies once every terminal has written its state and every stream has paused, within the
  same 8 s. It refuses, and the restart stays, if one is starting, if its mode is changing,
  if a request of its waits for an answer, or past 64 sessions.
- **The entry** (`app/sessions/hosting/native/going.rs`): the mode the process said, never the
  next start's (`ModeState::in_force_mode`); the process's id and start time, and the bridge's
  slot; the turn, under way as the buffer is busy; the kept lines, the texts sent and not
  replayed, and `rest`, as items after the terminals'; the next request id; background as 0 or
  1, the count the editor keeps being a flag. No ask, as none waits, and no `ran_ms`. The items
  are read as the terminals' are: by the parent only.
- **`hand-over-pipes`** gives close-on-exec copies of the paused pipes, of the latest export
  and its generation, to the parent or the pair only. An `exit` with a generation is refused,
  and every stream goes on, if a session the export carried was not handed over. The exit's kill
  leaves out each one handed over, and does not tell it it is off (ADR 0181): its process runs on
  in the new instance, and this one's copies close as it exits.
- **A restart that stays here**, at any point after the pause, has each paused stream go on
  where it stopped, as the terminals read again (`resume_terminals`).
- **`oso-restart` no longer ends the sessions before its thread starts** on Unix. If the new
  instance does not say `native_pipes`, the export refuses with a fixed reason, and the
  restart starts again at once, ending the sessions first and resuming them in the new
  instance (part 4c): in 5b-1 they are idle, as the holds are part 4b's. Where this build
  says no `native_pipes` (not Unix, or a dev build with `OSO_DEV_NO_NATIVE_PIPES`), it ends
  them first from the start, as its new instance will not say it either. A dev build's hook
  makes the hello and `version` say nothing, so the end-to-end flows of part 4c test that way
  unchanged, with no new instance started and stopped first.
- **What it found.** `oso-restart` writes the records the new instance reads before it starts
  it, and that write killed every native session's process, as the exit's does: harmless while
  they had ended first, but a carried one was gone before the export. While a restart that
  carries them starts, that write kills none; the exit's still kills each one not handed over.
  The mark that keeps them is set for that write alone and cleared before the new instance is
  started, so a spawn that fails or a restart that stays leaves them running here, and a later
  exit kills them as before.
- **End to end** (`sessions::native::carried_idle`): an idle session over a real
  `oso-restart` keeps its process (the same id, still running, no second start), the next
  message goes to it and its answer is drawn, and its transcript is drawn again before the note
  that it was carried. Step 6 has the others.

## Step 5b-2, as built: the holds narrowed, and the skew waits

Built on 2026-12-13.

- **The holds** (`app/sessions/hosting/native/holds.rs`) are section 3's while the next restart
  carries the sessions (`restart_carries_next`: this build says `native_pipes`, and no new oso
  refused them): a turn and a card no longer hold it; a control request of oso's that waits
  (`Control::waits`), a side question under way, and a message queued do. Where the sessions
  end, the holds are part 4b's, whole.
- **A turn under way is carried:** under way if the stream says so or a card waits, with how
  long it ran from when the stream said it started (`Composing::turn_since`), and whether it
  compacts. Each request that waits for an answer goes as the CLI's own `can_use_tool` line:
  the reader keeps the last 16 by their request ids (`Kept`), as many as a session may have
  waiting, and the export takes those still open. One whose line was not kept refuses the
  export.
- **Background work** is asked about, by `oso-restart` and an agent's restart, only where this
  build ends the sessions; the restart's look for work started while it waited is made only
  then too.
- **The skew (section 6):** the export's refusal no longer starts the restart again at once.
  The restart stays, marked: the channel comes back, and it begins again, waiting as part 4b's
  does for the sessions to be idle, saying "the new oso cannot take a running session over:
  oso-restart waits for NAME to be idle". Once idle, it ends them first. Background work then
  running, which no question named, refuses it, saying so: nothing is ended unasked. The mark
  holds until the person or an agent asks for another restart.
- **No stopped note:** the new instance brings each session back from the record as stopped,
  saying "Stopped. Its conversation is kept by Claude Code.", before it takes one over. Taken
  over, that note is hidden (`Rows::hide_note`): its process runs on.
- **End to end** (`sessions::native::carried_mid_turn`): a session whose call waits for the
  person, over a real `oso-restart`: neither the turn nor the card holds it; the new instance
  asks again from the CLI's line, `y` answers it, and the same process streams on and ends the
  turn, with no second start, and the transcript does not say it stopped.

## Step 6, as built: the end-to-end flows

Built on 2026-12-13. The author approved the five flows, the two dev hooks and section 6's
amendment through oso-2's orchestrator.

- **Two dev hooks** (the `dev` feature only, like `OSO_DEV_NO_NATIVE_PIPES`):
  `OSO_DEV_NEXT_NO_NATIVE_PIPES` has only the instances a restart starts (`--take-over`) say no
  `native_pipes`, so the instance going meets an older new one; `OSO_DEV_CARRIED_ENDED` has the
  new instance send each carried process `SIGTERM` (by its id and start time) as the state
  comes, so that it has ended by the time it would be taken over. Neither waits on the UI
  thread.
- **The flows** (`tests/e2e/sessions/native/`), with a stand-in `claude -p` whose turn says its
  first half at once and the rest once the flow writes `go`, a thread of the script waiting so
  that it answers oso's requests meanwhile:
  - `carried_streaming`: a reply under way, with no card, over a real `oso-restart`: the first
    half drawn once, the rest from the same process, the turn ended there, no stopped note.
  - `carried_stays`: the exit refused once the new instance holds the pipes
    (`OSO_DEV_RESTART_FAIL=exit`): the turn goes on in the instance going, drawn once, the same
    process.
  - `carried_ended_in_gap`: the process ended in the gap: resumed with `--resume`, and said so.
  - `carried_skew`: an older new oso: the restart stays and waits for the turn, saying why;
    once it ends, the session ends here and the new instance resumes it.
  - `carried_bridge`: the session's `oso mcp`, the fake's child: a call before the restart is
    answered, one made once the channel stopped is held and answered by the new instance, and
    the next reaches it too.
  - The card answered in the new instance is step 5b-2's `carried_mid_turn`.
- **Found by the new flows, and fixed:** a native session taken over started the sessions'
  socket but not the agent channel, as a carried terminal session and a resumed native one do
  (`turn_agent_channel_on_for_a_session`). Its `oso mcp` had no channel in the new instance:
  a call held through the restart ran out as "not executed", against section 5.
  `carried_bridge` found it; `take_over` now turns the channel on for the session too (the
  author's decision, 2026-12-13).
- **Found by `carried_bridge` too, and fixed (the author's decision, 2026-12-13):**
  - A native session's channel slot is tied to the process its permission slot is bound to
    (`Tie`), and a session taken over had that slot unbound, so its bridge's claim failed: the
    new instance asked the person, and a call held through the restart waited on the
    question. `take_over` now binds the permission slot as the channel's carried binding, the
    same bridge process; nothing more is carried. The other process is still refused.
  - A request the channel's server had handed to the UI as the restart stopped the channel
    was answered "the agent channel stopped", which `oso mcp` does not hold. It did not run:
    while a restart is going, it is answered as one the restart stopped short
    (`wire::RESTARTING`), and held for the new instance (section 5).
- **Left out:** the new instance crashing after the old one has gone (as a crash today);
  `oso dev`'s order with an older new instance (no wait, the author's choice); not Unix (part
  4c's flows, with `OSO_DEV_NO_NATIVE_PIPES`); and the refusals unit tests cover (a queue, more
  than 64 sessions, `rest` over 1 MiB).

## After step 6: the channel over a restart that stays

Decided by the author on 2026-12-13, from what `carried_skew` showed; built in the PR after
step 6.

- **The skew's wait is said again.** At a skew, the channel comes back before the restart
  waits, and its start, answered from its thread, said "Agent channel on…" after the wait's
  echo, so the echo no longer said why `oso-restart` waited. Whenever the channel comes on
  while a restart waits, the restart says what it waits for again (`say_restart_waits`).
- **The channel comes back as it was.** A restart that stays turned the channel on as the
  person's own, even where only a session's start had turned it on for hosted sessions' oso
  tools. It now comes back the way it was on (`app/restart/channel.rs`): the person's, or
  the sessions', which says so and goes off with them. Every other agent asks the person
  either way.

## Changes to accepted ADRs

- **ADR 0165, "Across an oso restart or update (Q8)" and Q8 (a):** "passing the pipes to the new
  oso … is not done; it may come later" is done now. A running native session is carried, not
  ended; "a turn in progress or a waiting card delays the restart" no longer holds.
- **ADR 0165, part 4b:** a turn under way and a card open no longer hold the restart (section 3).
  Its amendment "`oso-restart` asks about background work" holds only for a session not carried.
- **ADR 0165, part 4c:** ending and resuming is the fallback only (section 6), and what an older
  new instance gets.
- **ADR 0133:** the pair carries native pipes after the masters, in `take-pipes`, under the same
  rules (one reader at a time, the exit waits, a stay gives them back). T-keep and the rejection
  of option B stand.
- **ADR 0195:** an open request travels in the state and is shown again in the new instance.
- **ADR 0085:** the bridge's outcomes for a call caught by a restart (section 5).

## Consequences

- A restart after an install no longer waits for agents, and loses no turn or background work.
- Two instances share more state: a field of the native host that matters across the gap has to
  be named in `native_carried` and pinned in `keys.txt`, or it is lost at the restart.
- The new instance runs a process it cannot reap and gets no exit status for. Its end shows no
  status.
- A crash still ends every session's reader. Only option (B) would change that.

## Alternatives considered

- **(B) A host process per session that outlives oso** (romacs's design). It also survives a
  crash and a quit, but holds the person's full authority while no oso runs, needs socket trust
  of its own and has its own update problem: ADR 0133's rejected option B. Not now; its own ADR if
  crash survival becomes the priority. Section 8's carried process and section 5's gap outcomes
  would serve it as they are.
- **Carry the rows instead of reading the transcript again.** Faster and exact, but a new
  serialized form of every row type to keep in step, and ADR 0165 Q4-3 chose not to carry rows.
- **Keep waiting for idle, and only resume faster.** No change for the case that costs.
- **Bump `STATE_VERSION`** (question 8 (b)). It would make every restart to an older build refuse,
  where the capability makes it fall back to today's way.

## Questions

The author chose the recommended answer, (a), on each, and accepted this ADR with its gates (the
bridge's gap outcomes, the kill changes, `oso-platform`'s new public items and step 6's flows),
on 2026-12-12, through oso-2's orchestrator. The options are kept as they were put.

1. **Which sessions are carried.** (a) Every running one, idle too: no new process, background
   work kept, one path. (b) Only those a turn or a card would hold; idle ones resumed as today.
2. **What still holds the restart.** (a) Section 3's list; a draft or a queued message still
   refuses it (Q4-4), the queue carried later if wanted. (b) Carry the queue now too.
3. **A session that cannot be handed over** (pause or writer not done in time, `rest` over 1 MiB).
   (a) The whole restart stays here and says why; nothing is lost. (b) That session is ended and
   resumed, losing its turn.
4. **An older new oso.** (a) Stop it, wait for idle as today, then restart today's way. (b) End
   the sessions mid-turn and resume them.
5. **The bridge's hold.** (a) 20 s while a restart is likely, 2 s otherwise, no marker file.
   (b) romacs's 30 s, stretched by a marker file oso writes (a new file written).
6. **What is left of a carried process's group once it ended by itself.** (a) Not signalled: once
   the leader has gone, its group id cannot be told from a new one; leftovers live on, as after a
   crash. (b) A kqueue exit watch (a new `unsafe` site) to signal it sooner, which narrows but does
   not close the race, as launchd reaps the leader at once.
7. **A reply streaming at the restart.** (a) It shows whole when its message ends. (b) Carry the
   partial row so it keeps streaming.
8. **The state version.** (a) No bump: the capability in `hello` keeps the field from older
   readers. (b) Bump to 7.
