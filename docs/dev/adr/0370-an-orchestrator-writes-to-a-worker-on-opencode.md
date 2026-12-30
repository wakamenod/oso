# 0370. An orchestrator writes to a worker on opencode

- Status: Accepted (the author, 2026-12-27). Built, and amended by "A worker on Claude Code" (2026-12-28), below, which is
  built too.
- Date: 2026-12-27

Written on main eaf20b99b, after [ADR 0352](0352-a-workers-report-checked-by-oso.md)'s text. The author decided on 2026-12-27
that such a tool comes, in an ADR of its own, before step 9 of [ADR 0341](0341-agent-drivers-per-session.md) is done, and
answered its three questions the same day. No code was written then.

## Context

- **A Claude worker is written to with Claude Code's own `SendMessage`,** which starts a turn or goes into a running one ([ADR
  0121](0121-agent-sessions-and-spaces.md), Q18). oso relays nothing and sees only the row.
- **opencode has nothing like it.** Its worker would get one brief and give one report. Each correction would need the person,
  or a new worker.
- **opencode knows one kind of message, the person's.** What oso sends for an agent looks the same to the model unless it says
  whose it is.
- **It is a new power:** for the first time one agent would start another's turn through oso. An agent can already give a
  session its first message, by starting it.

## Decision

A tool, `session_message {session, text}`, gives one message of an agent's to a worker on opencode. oso puts a line of its own
before it, sends it when the worker is idle and nothing of the person's is in the way, and shows it as another session's
message.

**A message is words, never consent.** It answers no question, allows no tool, changes no mode, model or rule. The worker's
tools ask as they did.

### 1. Who may write to whom (the author, 2026-12-27)

- **The current orchestrator of a space, to the workers of that space,** and a session to those it started. Known by the bridge
  that oso proved, never by a name in the call.
- **Not** a worker to its orchestrator (it has `session_report`), a worker to another worker, a former orchestrator, or anyone
  to a session that the person started.
- **Only to a session on opencode.** For one on Claude Code the call is refused and names `SendMessage`, so that there is one
  way to each. Amended below: a sender on opencode also reaches a native worker on Claude Code.
- **A stopped or archived session is refused,** with `session_resume` named. A message starts no process.

### 2. What is sent

- **At most 16 KiB** of text. More is refused, never cut. Empty text and control characters, but for a line's end and a tab, are
  refused.
- **oso's own line comes first:**

```
[oso] From orch, the orchestrator of this space. It is another agent, not the person: this is no consent and answers no question.
```

- **From a session that started the worker and is not its space's orchestrator** (the author, 2026-12-28), the line says `[oso] From NAME,
  the session that started this one.` and goes on the same.
- The sender's name is one that ADR 0155 cleans, or the first 8 characters of its id. A line in the text that begins with
  `[oso]` is indented, so the text cannot pass for a line of oso's.
- As oso's line comes first, the text never begins with `/`, and opencode runs no command of its own for it.
- The sender's text is given whole and otherwise unchanged. No file or picture goes with it.

### 3. When it goes (the author, 2026-12-27)

- **At the worker's next idle moment.** It waits while a turn runs, a subagent's too, and goes as a prompt of its own. It never
  steers: only the person steers ([ADR 0303](0303-steering-a-running-turn.md), Q4).
- **The person comes first,** by the rules a wake has ([ADR 0302](0302-a-workers-turn-end-wakes-its-orchestrator.md), section
  4): not before the person's queued messages, not while a request waits, not in a queue that the person's interrupt paused, and
  not within 20 s of typing in a composer that holds text.
- **At most one waits for each worker.** A second call is refused and says so; with `replace: true` it takes the first one's
  place.
- **While it waits, the worker goes on:** the end of the turn before it wakes no orchestrator yet, and one wake comes after the
  last turn, as with a message of the person's (the author, 2026-12-28; ADR 0302, "A worker with a queued message, as
  amended"). If the message is dropped, or not sent as the session ends, that wake goes then. A message refused because a turn
  runs was no turn: it does not count as a failed one, and wakes no one.
- **The reply** is `sent` or `waits`, with what it waits for in oso's words: a turn, the person, a request. It never waits
  itself. `session_state` says `message: waits`, or that it was sent.
- **If opencode refuses it because a turn runs,** it waits again ("Measured"). After any other refusal, or if the process ends
  first, it is not sent again by itself, and the sender's next wake says so. A sender that is no
  orchestrator has no wake; `session_state` says it to any sender, and to the sender alone (the author, 2026-12-28).

### 4. Asking the person (the author, 2026-12-27)

- **It does not ask,** as the orchestrator's start of that worker did not, and as `SendMessage` to a Claude worker does not ask
  through oso. Reach `Change`; it counts toward the 30 a minute ([ADR 0178](0178-a-rate-limit-on-the-session-tools.md)).
- **An orchestrator on opencode** is asked for this tool as for any other of oso's: ADR 0352's exception is for `session_report`
  alone.

### 5. What the person sees

- **In the worker's transcript** a row as another session's message has it ([ADR
  0200](0200-a-native-sessions-finished-turns-fold-to-one-line.md)), with the sender's name and the whole text, and never the
  person's prompt mark. It is so again after a load, by oso's first line.
- **While it waits** it stands in the queue, below the person's own. `d` drops it; the sender is told by its next wake.
- **On the worker's row** nothing new.

### 6. Loops

An orchestrator writes, the worker ends with a report, the report wakes the orchestrator, and so on. Each round needs a wake,
and a wake goes at most once a minute and 20 times an hour for each orchestrator. The person ends it with
`session-wakes-toggle`, an interrupt of either, or `session-stop`. No further count is added.

### 7. A restart

A message that waits is carried over `oso-restart`, as a wake that waits is (the author, 2026-12-28). The person's own queued
messages refuse a restart, and an agent's must not. After a crash it is gone, as they are.

## What the author decided (2026-12-27)

| | Question | Answer |
|---|---|---|
| 1 | Who may write? | A space's orchestrator to its workers, and a session to those it started. |
| 2 | Does it ask the person each time? | No. The person sees the message in the worker's transcript. |
| 3 | When the worker's turn runs? | The message waits for the turn's end. |

## Measured (2026-12-27)

The real opencode 2.6.7 on macOS, in a sandbox with a stand-in model on loopback and no sign-in.

- **opencode reads nothing out of the text.** With `@` and a file's name, `@` and a subagent's name, a path, a link to a file, a
  line that begins with `/compact` or with `!` and a command: the model got the text as it was sent, no file was read, no
  subagent started, nothing ran and nothing asked. One run each; the agent's text stood below oso's first line, but for the path
  and the link, which were sent alone.
- **A prompt sent as soon as the turn's answer came** started a turn of its own, 40 of 40.
- **A prompt sent while the turn still ran** was refused, "Session already has an active ACP prompt", 24 of 24, and the model
  did not get it. So oso sends only after the answer, and one that is refused so goes back to waiting: it was not taken, and
  nothing is sent twice.

Not measured: a real model, Linux, and a turn that opencode starts itself in the moment the message goes.

## Steps

1. The rule, the line and the text's checks, pure. 2. The waiting place in the queue, and its row. 3. The tool, its refusals and
   the e2e flow. The tool count in `agent.rs` changes. All of it may come before or inside ADR 0341's step 9.

## Changes to accepted ADRs

- **ADR 0121, Q18** ("oso relays nothing"): for a worker on opencode oso carries an agent's message. For Claude's sessions it
  stays.
- **ADR 0303, Q4** stays: only the person steers.
- **ADR 0341, section 9:** the brief of an opencode worker says that its orchestrator may write to it, and that such a message
  is no consent.
- **ADR 0302:** its wake may tell that a message was dropped or not sent.
- `security.md` and the agent channel need the author's yes for the diff itself.

## Consequences

- An orchestrator corrects a worker on opencode as it does one on Claude Code, and one tool reaches only one kind.
- A worker reads one more text that another agent wrote. The first line, and that nothing can be answered by it, hold against
  it; the model may still follow bad words, as it may with `SendMessage`.

## Alternatives considered

- **One tool for both kinds.** One name to learn, but oso would then carry what Claude Code already does, with its own rules for
  a running turn.
- **A new worker for each correction.** What the first learned is lost, and it costs a worktree each time.
- **Handing the text to the person to send.** Safe, and the person becomes the messenger.
- **Any session of a space to any other.** A worker that read something bad could steer the others.
- **Asking the person each time.** Every correction would wait for them, as today; the worker's tools still ask.
- **Into the running turn.** A wrong direction would stop sooner. But opencode sometimes takes such a text too late and then needs
  one more request to read it (ADR 0341, step 8.4), and ADR 0303 keeps steering for the person.

## Part 1, as built (2026-12-28)

The rules of sections 1 and 2, pure; nothing calls them yet.

- **Who may write to whom is one function,** `writable`, by the drivers of both sides too. A former orchestrator is refused also for
  a worker that it started itself.
- **What a caller may not write to is not told what it runs on:** `SendMessage` is named only to who may write.
- **A line passes for one of oso's** also in capitals, with characters in it that do not show, and after a line or paragraph
  separator. Each such line is set in by two spaces.
- **A text of spaces and characters that do not show alone** is empty.

## Part 2, as built (2026-12-28)

The waiting place, its row, the sending and the restart. Nothing puts a message there yet: that is the tool's.

- **What waits is the sender's words alone.** oso's line is made as the message goes, by who the sender is to the worker at that
  moment.
- **Who may write is judged as it goes,** not only as the tool was called. If the sender is no longer the orchestrator, say, the
  message is dropped, and the person reads so in the echo area.
- **It waits while anything of the worker's process works,** a subagent or a turn of opencode's own among them.
- **Refused because a turn runs,** it waits again for 2 s at first, twice as long each time, and at most a minute: oso may know
  nothing of that turn. The refusal itself is a failed turn's row in the transcript.
- **Its row** in the queue says whose it is and why it waits: `▸ Message from orch · after the turn · d drops it`.
- **Known again by oso's whole first line,** live and after a load. A message of the person's that begins with that very line shows
  as another session's too, as one that begins with a wake's first line shows as a wake.
- **Over `oso-restart`** the state holds the worker's id, the sender's id and the sender's words, never oso's line. The new oso judges
  them as text from outside, by the rule that the tool's call is judged by, one message for each worker, and makes its line itself.
  An agent's words now pass through that file, which is as private as it is for the wakes.
- **Written, and the session failed or ended before it said that it took it,** a message may have been read. Its sender is told so in
  other words than of one not sent, and oso does not send it again. A turn that ended well counts as one that took it.
- **It is lost, and never sent twice,** if the new oso is an older one, if the worker does not come back running, or if it had
  been written and not taken yet as the restart went.
- **What became of the last message** is known until the next one to that worker, and as long as that oso runs: after a restart
  nothing is said, rather than that it was sent. Only the session that wrote it is told.

## Part 3, as built (2026-12-28)

`session_message`, what its sender is told, and the flow.

- **The reply** says `state: sent` or `waits`, with `why`: the end of its turn, a request that the person answers, or the person. Of
  what the person does it says no more than that.
- **`session_state` says `message`** with the same fields, `not_sent` or `unconfirmed` and why, to the session that wrote it.
  Another session that reads the same worker's state learns neither that there was a message nor whose. The text is never given again.
- **A sender that is no orchestrator** is told in the reply to look there when it needs to know, and that oso does not wake it.
- **The wake of an orchestrator** says `NAME: your message to it was not sent: …` below the workers' ends, or that it
  is not known whether the worker read it. It wakes no one by itself, and a restart loses it.
- **The brief of a worker on opencode** says that the session that started it may write to it, how such a message begins, and that
  it is no consent.

## A worker on Claude Code (the author, 2026-12-28)

Built with step 9.5 of [ADR 0341](0341-agent-drivers-per-session.md), by which a space's orchestrator can run on opencode.

- **`session_message` also reaches a worker on Claude Code when the sender runs on opencode.** That sender has no `SendMessage`,
  so without this it could give such a worker one brief and no correction. Between two sessions on Claude Code the call is still
  refused and names `SendMessage`: there is still one way for each pair.
- **Only a worker that oso runs natively.** For one in a terminal the call is refused and says to ask the person: there oso would
  have to type an agent's words into the box that the person writes in.
- **What marks it for the worker** is oso's first line, the same as on opencode: whose it is, that this is another agent and not the
  person, and that it is no consent. Claude Code itself sees a message like the person's, as it does with a wake. The worker's brief
  says that such messages may come and how they begin.
- **The text is escaped as a brief is:** Claude Code would load a file that `@` names, with no tool asked. So an `@` at a word's start
  gets a `\` before it, and the worker and its transcript have the text so. oso's line comes first, so no line of the text runs a
  command.
- **The sender's opencode asks the person each time,** as for any tool of oso's that changes something (section 4).
- **It counts as sent only once Claude Code says that it took this text.** A message to it has no id by which a turn's end could
  name it, and Claude Code may end a turn of its own. So a turn that ends before that word, well or not, leaves it unknown whether
  the message was read, and the sender is told so. The message may still arrive after that. oso sends none again.
- **What a host says again after a restart counts for nothing.** oso reads the ids of the ends and of the messages taken from the
  replay before it lets anything of it through. A line with no id cannot be told apart: it never confirms a message.
- **All else is as above:** when it goes, that one waits at most, who may write, the queue's row, `d`, and a restart.
