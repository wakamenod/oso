# 0195. A native session's requests over its own stream

- Status: Accepted (the author, 2026-11-29, through the orchestrator session), amended by 0281;
  amends 0121, 0165, 0181, 0182, 0186 and 0189
- Date: 2026-11-29

## Context

A native session asks the person about a call, with questions or for a plan's approval, through
the `oso mcp` bridge: its line names `--permission-prompt-tool=mcp__oso__permission`, the CLI
calls that tool, and the bridge asks oso on the sessions' socket
([ADR 0165](0165-native-claude-sessions-the-route.md), Q2 and step 2). The stdio route, where
the CLI writes `can_use_tool` on its standard output and the host answers on its standard input,
was the fallback, "measured in step 1 and decided there".

With Remote Control on ([ADR 0181](0181-remote-control-of-native-sessions.md),
[ADR 0189](0189-remote-control-at-start-as-claude-codes-setting-says.md)), the TUI and the
author's Emacs package ECC put each request to the host and to claude.ai at once: whoever answers
first wins, and the CLI withdraws the other with a `control_cancel_request`. ADR 0181 chose the
opposite ("Questions stay oso's", RC-4 not wanted): through the bridge's tool, oso alone is asked.
On 2026-11-29 the author asked for ECC's behaviour.

**Measured before** (CLI 2.1.330, ADR 0165 step 1 and ADR 0181's probes): with
`--permission-prompt-tool stdio`, a write produced `can_use_tool` with `tool_name`,
`display_name`, `input`, `description` and `permission_suggestions`, and a `control_response`
deny was honoured. With Remote Control on, the CLI asked on its standard output, then cancelled
its question, answered elsewhere. ECC measured (CLI 2.1.290) that an interrupt while a
`can_use_tool` waits brings its `control_cancel_request`, the interrupt's answer and an
`error_during_execution` result within 10 ms.

**Read in CLI 2.1.332, not measured:**

- `can_use_tool` also carries `tool_use_id`, `title`, `blocked_path`, `decision_reason` and its
  type and code, `mcp_server` and `requires_user_interaction`. The last is set for
  `AskUserQuestion`, for `ExitPlanMode` (but in one mode), and for a call the auto mode's
  classifier held and handed to a person (`decision_reason_type` `classifier`). Its meaning, in
  the CLI's words: one-tap approve and deny must not be offered.
- The request's id is the CLI's own (a UUID in the recorded fixture). The answer is
  `{"type":"control_response","response":{"subtype":"success","request_id":ID,"response":{…}}}`,
  whose last object is what the bridge's tool returns today: `allow` with `updatedInput` (and an
  `ExitPlanMode`'s `updatedPermissions` with `setMode`), or `deny` with `message`.
- **An answer no request waits for is not dropped.** The CLI's reader passes it to its
  "orphaned permission" path, which runs an unresolved call again when the answer's `toolUseID`
  names it. An answer to a call already resolved is ignored.

## Decision

The author chose (a) on Q1 to Q6 and (b) on Q7, on 2026-11-29, through the orchestrator session.

### The route (Q1 (a))

- **Every native session uses the stdio route:** its line names
  `--permission-prompt-tool=stdio`. There is no fallback to the bridge's tool. As
  `remote_control` (ADR 0181), it has no tier 1: every host of Anthropic's SDK uses this route, and
  a CLI that changes it makes oso deny what it cannot read.
- The bridge's `permission` tool, `oso mcp --permission`'s listing of it, the channel protocol's
  `permission` method and the sessions' socket's handling of it go (S3). ADR 0085's narrow
  amendment, the permission method accepted while the agent channel is off, goes with them.

### What oso reads

`sessions::native::wire::permission` reads a `control_request` and a `control_cancel_request`,
and nothing else of them:

- **`can_use_tool`:** `request_id`, a string of printable ASCII of at most 128 bytes;
  `tool_name`, `tool_use_id` and `input` as the bridge's `permission` takes them
  (`channel::protocol::permission`); `requires_user_interaction`, which anything but `false` or
  absent sets; and whether `decision_reason_type` is `classifier`. The input is kept whole for
  the answer, and shown only if it is at most 64 KiB as JSON, as now. `display_name`,
  `description`, `title`, the reasons and `permission_suggestions` are not read.
- **A request oso cannot read** but whose id it can is denied at once, saying why, so that the
  CLI never waits for an answer that will not come. One whose id it cannot read is a row that
  says so; the person can interrupt.
- **Any other `control_request`** (a hook's, an SDK server's, a dialog's) is answered at once
  with an error, "oso does not answer SUBTYPE": oso registers none of them.
- **`control_cancel_request`:** its `request_id`, by the same rule. One for no request oso holds
  is ignored and logged.

### What oso writes

- An answer names the id the CLI gave, once. It is never written for an id the CLI did not give,
  a second time, or after the CLI cancelled it.
- **No answer of oso's carries `toolUseID`,** so that none can reach the CLI's orphaned
  permission path. The line is built by one function, which leaves that key out whatever it is
  given.
- Its body is what the bridge's tool returns today, built by the same code, moved to
  `channel::protocol::permission`: the call's own input back as `updatedInput` on an `allow`, an
  `AskUserQuestion`'s with the person's answers only, an `ExitPlanMode`'s with the person's edit
  and a `setMode` of one of `AFTER_PLAN`'s modes, never other `updatedPermissions`.
- It goes through the session's writer thread, which keeps a place for it, and which makes the
  line off the UI thread, as an input may be large.

### A cancel (Q3 (a))

- The CLI's `control_cancel_request` for a request oso holds closes it at once: its block, line,
  card or question goes, a draft comes back as when a request goes, and an answer being written
  is refused.
- While the session is marked connected (ADR 0181, "The mark"), the call's row says
  `answered on claude.ai`; otherwise, as now, `denied: Claude Code stopped waiting before you
  answered`. The row then says how the call went, as any call's does.
- An interrupt oso sent closes it as today, with the interrupt's words.

### Who answers

- **At oso,** the person, under ADR 0182's gates, as now.
- **At oso, for a worker's call,** the space's orchestrator, as ADR 0186 has it; the answer goes
  on the stdio route.
- **On claude.ai,** whoever holds the person's account, while the session is connected. The CLI,
  signed in to claude.ai, takes that answer; oso sees only the cancel. The first answer the CLI
  takes wins.

ADR 0181's "Questions stay oso's" now reads: **a request is answered at oso or, while the person's
account has the session connected, on claude.ai, whichever comes first. No line of the stream
answers one. Only the CLI's cancel of its id, the call's result, the turn's end or the process's
end closes one before its answer, and a close never lets a call run.**

### What the stream may say, of requests

ADR 0181's rule holds: the stream is not authenticated, and what a model, a tool or a project
prints comes inside another line's JSON string, never as a line.

- **A line cannot answer a request.** Answers go on the session's standard input, which only oso
  writes.
- **A line can close one,** by a cancel of its id: the call does not run, and the session waits
  until it is interrupted. The author accepted this (Q3 (a)).
- **A `can_use_tool` that no call in the stream backs** is asked about only as today: its call
  found by its id and tool within 2 s, its input reading to the same target. An answer to it
  goes to an id the CLI did not give, which the CLI takes for no call, as it carries no
  `toolUseID`.
- **A `request_id` given twice** in one process closes oso's request and denies that id once.
- The bridge's claim (ADR 0121) no longer proves a request's session: the request comes on the
  standard output of the process oso started. Neither route is a boundary against another
  process of the same user.

### The sessions' socket (Q2 (a))

- **It stays, for the bridge's early claim alone.** The session's bridge connects there as MCP's
  `initialize` comes, as now, and so binds the session's slot to its process; the channel's slot
  stays tied to that one (ADR 0121, "A bridge slot is kept for its first process, as amended").
  The socket takes `version` and the claim, and nothing else.
- The bridge's flag that lists the tool today keeps only that early claim; its name is the PR's.
- The `oso` server's `timeout` stays: session tools wait for the person too.

### Questions, plans and `requires_user_interaction` (Q5 (a))

- **Questions and plans** keep their forms (ADR 0182's R2, the plan card until R3). What they
  read and answer is the same; only the route changes. A plan approved on claude.ai is a cancel
  here; the mode the CLI then says is ADR 0181's "mode no key here gave": shown, never carried. A
  plan edited here whose request went stays, stale, as ADR 0182 has it.
- **`requires_user_interaction`:** such a request is the person's alone; ADR 0186's orchestrator
  never answers it, whatever its tool. One for a tool oso has no place to ask in (all but
  `AskUserQuestion` and `ExitPlanMode`) is denied unasked, "oso cannot show this tool's question",
  unless the classifier handed it over: then it is asked as any call.

### No permission suggestions (Q4 (a))

`permission_suggestions` are not read: a call is allowed once, as ADR 0130's Q3 has it. An
`ExitPlanMode`'s `setMode` is no suggestion and stays. An "always allow" chosen on claude.ai is
Claude Code's; oso does not see it.

### Remote Control's words

RC-2's question and ADR 0189's first row say that whoever holds the account can also answer the
session's requests there: its calls, questions and plans.

### R2 and the parts (Q6 (a), Q7 (b))

ADR 0182's R2 goes on as planned. Its blocks are made by the same function on either route.

- **S0:** this ADR.
- **S1, the wire, as pure functions,** beside R2a and R2b: reading the two lines, the answer's
  line, the error's line, the body moved to `channel::protocol::permission` and used by the
  bridge, tests and the fuzz target. Nothing reads them yet.
- **S2, the switch,** after R2b: the line, the reader thread's requests (as the sessions' socket
  gives them today), the writer's place, the cancel, the twice-given id, the unreadable request,
  `requires_user_interaction`, the orchestrator's answers on the route, the rows' and Remote
  Control's words, the bridge's tool unlisted, the sessions' socket to the claim alone, and the
  e2e fake writing `can_use_tool`. Tests fail first: a cancel, a twice-given id, no answer after a
  cancel, no `toolUseID` in any answer, the orchestrator and `requires_user_interaction`, the
  bounds. `just e2e`; the docs.
- **S3:** the bridge's permission code removed, once S2 has run a while.
- **Probes, run before S2 merges (Q7 (b)):**
  - **P1,** run on 2026-11-29 ("P1, as measured", below), with Haiku, flags only, Claude Code's variables cleared, `--strict-mcp-config` and
    `disableRemoteControl`: the fields of `can_use_tool` for `Bash`, `Edit`, `AskUserQuestion`
    and `ExitPlanMode` and their order after the call's line; each answer; an answer to an id
    not given, given twice and after a cancel, each running nothing; an interrupt while one
    waits; the file descriptors a `Bash` call holds; a request left waiting as the process ends,
    and what `--resume` does with it.
  - **P2,** run on 2026-11-29 ("P2, as measured", below), with Remote Control and the author's
    phone, at the author's word: the cancel and
    what follows when the phone allows or denies; the phone's view once oso answered first;
    questions and plans on the phone; whether it offers "always allow".

## P1, as measured

On 2026-11-29, CLI 2.1.332, Haiku, flags only, Claude Code's variables cleared,
`--strict-mcp-config`, `disableRemoteControl`, `--setting-sources=project`,
`--permission-prompt-tool=stdio`, in empty scratch directories; three processes, each ended by its
own exit, about $0.07 in all.

1. **The fields.** `Bash` and `Edit`: `tool_name`, `display_name`, `input`, `description`,
   `permission_suggestions` and `tool_use_id`; `Bash` also `blocked_path`. `AskUserQuestion` and
   `ExitPlanMode`: `tool_name`, `display_name`, `input`, `tool_use_id` and
   `requires_user_interaction: true`, with no description and no suggestions. No `title` or
   `decision_reason` in the default mode. The assistant's line with the call comes first, the
   `can_use_tool` 20 to 40 ms after it. A `Bash` call the CLI reads as read-only, such as `echo`,
   does not ask.
2. **The answers.** An `allow` runs its `updatedInput`, a changed one too; a `deny` gives the call
   an error result with its message. A question's `answers` come back as the CLI's words
   ("Your questions have been answered: …"). An `ExitPlanMode`'s edited plan comes back as
   "Approved Plan (edited by user)", and its `setMode` puts the session in that mode, as a
   `system/status` says. **The CLI writes back each answer it took, on its standard output, as a
   `control_response` with the request's own id:** no answer to a request of oso's.
3. **An answer to an id not given** ran nothing, and the CLI wrote nothing of it.
4. **An answer given twice** to one id ran nothing the second time, and the CLI wrote nothing of it.
5. **An answer after a cancel** ran nothing. Neither did an answer to an id not given that named a
   denied call's `toolUseID`.
6. **An interrupt while a request waits:** its `control_cancel_request` 15 ms later, then the
   interrupt's answer, the call's rejection, "[Request interrupted by user for tool use]" and an
   `error_during_execution` result. The session went on.
7. **A `Bash` call's shell** holds none of the CLI's standard input and output (macOS).
8. **A request left waiting as standard input closes:** the CLI fails the call itself ("Tool
   permission stream closed before response received"), takes one more model turn, and exits 0
   about 2 s later. `--resume` asks nothing again: the call stays failed.
9. **A request left 31 minutes** got no cancel and no timeout; its `allow` then ran the call, and
   the turn ended as usual. The route has no idle limit.

So S2 drops the CLI's echo of an answer (2), needs no `timeout` for the route (9), and interrupts
a turn under way before it closes a session's input (8).

## P2, as measured

On 2026-11-29, CLI 2.1.332, Haiku, flags only as P1, but Remote Control on, turned on as RC-2
measured (`remote_control` after `initialize`), in throwaway sessions named `oso-p2-probe` and
`oso-p2-probe-5`, answered on the author's phone in the Claude app; oso answered nothing but in
step 3. Both processes turned Remote Control off and ended by their own exit.

1. **A call allowed on the phone:** the CLI cancelled its request here 48 s after asking, and the
   call ran. The phone offered "always allow" beside allow and deny; its scope was not noted.
2. **A call denied on the phone:** cancelled here as well; the call did not run.
3. **A call answered here first:** the turn went on at once. What the phone showed then was not
   observed.
4. **A question answered on the phone:** cancelled here; the call's result held the answer chosen
   there, as an answer from here does.
5. **A plan:** the phone says it cannot approve a plan yet ("respond on the computer") and offers
   only Deny. Denied there, the request was cancelled here and the call's result was "Denied by
   user"; no mode changed. In a first try, the plan showed only once the session was opened
   again, then went, and nothing reached the CLI: the request waited until oso denied it.
6. **Notifications:** the phone was not always notified of a request: one came for the second or
   third of five, and none for the first or the question. A request is found by having the
   session open.
7. **In plan mode** the CLI ran the turn on another model than the session's (Sonnet for a Haiku
   session), and wrote the plan's file under the person's Claude Code directory unasked, as the
   TUI does.

So a plan stays oso's to approve: on claude.ai it can only be denied. And the phone offers
"always allow" for a call: chosen there, it adds a rule, for the session or kept in Claude Code's
settings (its scope was not noted), that oso neither sees nor can stop, and that may allow later
calls unasked here (Consequences). Q4's "no permission
suggestions" holds for oso's own answers alone. Nothing of S2 changes.

## S2, as built

- The line names `--permission-prompt-tool=stdio`; its bridge, `oso mcp --claim`, connects to the
  sessions' socket as `initialize` comes and lists no `permission` tool. `--permission` stays in
  the bridge until S3.
- `oso-native-read` reads a `control_request` into an event and makes a call's block or blocks as
  it reads it, as the sessions' socket's thread did; `oso-native-batch` hands the request on at
  once, after the events before it. A `control_cancel_request` is an event in its batch.
- A `control_response` whose id is not one of oso's is no answer: the CLI's echo (P1, 2) and any
  other is dropped.
- `oso-native-write` keeps 16 places for answers beside the 16 for messages and oso's requests,
  so that no message that waits refuses an answer; it makes an answer's line, which leaves out
  `toolUseID` whatever it is given.
- `sessions::native::asks` keeps each request's CLI id, its process, its input whole and whether
  the CLI marks it as the person's. At most 16 of a session's wait: a turn's calls are asked
  together on one stream, as they were on several connections. The ids given are kept within
  1,024: an id given twice while it waits closes oso's request and is denied once; given after
  it was answered, nothing is written. A cancel takes its request out unanswered.
- An answer goes only to the process that asked, while its stream holds it unreaped. A request
  whose call got its result, or that the CLI cancelled, is written nothing; one oso could not
  ask, or whose session went, is denied if the process still runs.
- A cancel's row says `answered on claude.ai` while the session is marked connected, as a note,
  not a denial, as the phone may have allowed the call; `denied: Claude Code stopped waiting
  before you answered` otherwise; and nothing while oso interrupts the session, whose stream says
  how the call went.
- `requires_user_interaction`: `stand_in::Held::Marked`, whose reason is
  `PersonOnly::Marked`, "Claude Code marks this request as needing the person"; the
  orchestrator is listed the request, input and all, and neither allows nor denies it. A marked
  request for any other tool than `AskUserQuestion` and `ExitPlanMode` is denied unasked,
  "oso cannot show this tool's question", unless the classifier handed it over.
- A request oso cannot read but by its id is denied at once and said in the echo area; another
  subtype is refused, "oso does not answer SUBTYPE", and logged; one with no id is a row of the
  session's.
- A session stopped while a turn is under way is sent an interrupt first (P1, 8).
- The sessions' socket refuses anything but the claim: "the sessions' socket takes only a
  bridge's claim".
- RC-2's report and ADR 0189's first row say that whoever holds the account answers the
  session's calls, questions and plans there too.
- The end-to-end fakes write `can_use_tool` on their standard output and read oso's answers on
  their standard input; one that gives up on a request writes its cancel.

## Public API

None in a library crate. `oso_platform::control::Socket::Session` stays; its documentation
changes in S2.

## Changes to accepted ADRs

Each holds from S2.

- **ADR 0165, Q2 ("Permission questions"):** through the stdio route, not the bridge; "The
  bridge's permission method works while the agent channel is off" goes, and the stdio route is
  no fallback but the route.
- **ADR 0165, Q1, tier 2:** "Nothing else of the protocol is written": also the answer to
  `can_use_tool` and an error to any other request of the CLI's.
- **ADR 0165, step 2, part 2e-1:** the bridge's `permission` tool and its `--permission`; the
  sessions' socket "only `version` and `permission`", now the claim alone; what goes back is
  built as above; "The bridge going … closes it and denies" is the process ending; the CLI's idle
  limit no longer bears on requests.
- **ADR 0165, part 2e-2,** "the bridge puts in the call's `updatedInput`": oso does.
- **ADR 0181, the author's answer 1,** "The stdio route (RC-4) is not wanted": it is the route.
  **"Questions stay oso's"** reads as above. **"Part RC-1, as built"**, "A question the CLI
  cancels … stay unread": it is read. **Alternatives,** RC-4: chosen.
- **ADR 0181, RC-2's question,** and **ADR 0189's first row:** as "Remote Control's words".
- **ADR 0182, "The TUI, oso-restart and Remote Control":** "No line from the phone or the stream
  answers one, closes one or counts as reading": a cancel of its id closes one. **"The route":**
  as above.
- **ADR 0186, "The answer":** it goes on the stdio route; a request answered first on claude.ai
  is gone. A request with `requires_user_interaction` stays the person's.
- **ADR 0121, "A bridge slot is kept for its first process, as amended":** the permission slot
  is the bridge's claim on the sessions' socket.
- **ADR 0085,** as ADR 0165 amended it: the permission method goes.

## Consequences

- With Remote Control on, the person answers a request at oso or on the phone, as in the TUI.
- Whoever holds the account answers the requests of a connected session, an agent's or an
  orchestrator's among them (ADR 0189), plans with a mode after them included, and possibly with
  a rule that allows more later, which oso does not see.
- oso writes one more control message, on a protocol that is not documented; the SDK's hosts use
  the same one.
- A process of the session that can write a line to the stream can close a request; the call
  then waits until the person interrupts it.
- The sessions' socket carries no request, and the bridge's claim proves only who holds the
  session's slots.
- R2's blocks, the plan card and ADR 0186's rules are unchanged; their requests come from the
  stream.

## Alternatives considered

- **The stdio route only while connected,** the bridge otherwise: two routes kept for good; the
  stdio route is needed whenever a session may be connected, which since ADR 0189 is any start.
- **A setting to choose the route:** two routes again, and an agent can write `config.toml`.
- **The sessions' socket removed,** the bind made on the channel's early connection: with the
  channel off at a session's start, nothing would bind, and a process the session runs could take
  the slot once the channel is on.
- **A cancel closes a request only once its call's result or the turn's end shows:** a forged
  cancel could not hide a request, but a phone's answer would show late, unlike ECC and the TUI.
- **Permission suggestions shown, as ECC does:** ADR 0130's "no always allow".
- **Every `requires_user_interaction` request asked as a call:** an `allow` would answer a
  question oso never showed.
- **R2b paused until S2:** R2's forms do not depend on the route.
