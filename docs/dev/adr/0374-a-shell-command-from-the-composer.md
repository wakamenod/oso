# 0374. A shell command from a session's composer

- Status: Proposed. The choices marked so are the author's, 2026-12-29
- Date: 2026-12-29

## Context

- **A person who talks with an agent often wants to run one command and talk about what it said.** `M-!` runs it, but its output is in
  another buffer, and takes a copy and a paste to reach the message.
- **A command run by the person needs no permission of the agent's.** So what counts as "run by the person" has to be exact: text gets into
  a composer in many ways, and not all of them are the person's keys.
- **What goes to the model must be seen before it goes** ([ADR 0373](0373-references-in-a-composers-message.md)).

## Decision

**A message that begins with `!` in a native session's composer is a shell command. oso runs it, shows it in the conversation, and
sends its output with the person's next message** (the author). It is the same for each agent a native session runs.

### 1. What may run

- **A mark runs a command, never the text alone.** A `!` that the person's own key put in as the message's first character is marked as
  typed. The mark is lost with the character.
- **Typed, one press runs it. One pasted, dictated or brought back from the history stops the first press** (the author). The echo area says
  what would run and where, and the next press runs it.
- By the same rule, so does a `!` that undo or a restart brought back, or that a keyboard macro played. No mark outlives a restart.
- **So does a command that the composer does not show whole,** and one that holds a control, bidirectional or invisible character.
- A held key and a macro's play give no second press.
- **oso puts none of its own text into a command,** such as a quoted region or a file's reference, and none that would make a draft one. It says so,
  and the draft stays as it was. A paste is the person's: one after a typed `!` is part of a command that they see.
- **Only the composer's own send looks for a `!`.** A brief, a wake, another session's message, a review's question and a queued message are
  written by other paths, and are text whatever they begin with. The agent channel cannot change a composer.
- **Where the composer takes an answer to the agent's question** ([ADR 0182](0182-a-native-sessions-requests-in-its-conversation.md)), a `!` is a
  command there too, by the same marks (the author). It is never the answer, and the question goes on waiting.
- **A space before the `!` sends it as text.** The full-width `！` is always text, as a Japanese message may begin with it.
- The history is not trusted: any process of the person's can write to its file.

### 2. How it runs

- As an `M-&` ([ADR 0261](0261-shell-command-and-async-shell-command.md)): the person's shell with `-c`, the same variables, no terminal and no input, in a session of
  its own. A program that asks something fails or ends.
- **In the directory the session started in.** A `cd` lasts for that command.
- **At once, also while the agent works** (the author). Both may then touch the same files.
- **Not on Windows,** where it is refused with the words of `M-!`, and the draft stays.
- With no time limit, and at most 8 at once, counted with `M-&`.
- `d` on its row stops it, and a second `d` at once.
- **The agent's permissions and sandbox are not asked,** as for `M-!`. That a project is no longer trusted does not stop it either.
- **Each writes to a buffer of its own,** named after the session: `*! NAME*`, then `*! NAME*<2>`. The person finds it in the list of
  buffers, as an `M-&`'s. An agent is given no such buffer.
- **Leaving oso and `oso-restart` ask first, and tell the person each command by name,** with its buffer. Both end them. A restart
  refuses for a command that its question did not name, and what an agent is told of that names the buffer alone.
- A buffer goes with its session. Of the commands that ended, the newest 8 buffers stay, and at most 32 MiB of them. One
  that a window shows, or whose command runs, is never dropped for a newer one. A buffer killed stops its command. The row keeps its lines
  either way.

### 3. How it looks

- **The composer shows it as `!` is typed** (the author): the edge and the sign take a colour of their own, a clear pink, each theme its own shade
  (the author, 2026-12-29), and the last row says where it runs: `C-c C-c runs in ~/src/oso`.
- **`shell`, in that pink, stands in place of the permission mode and the model,** as neither is a command's. The mark beside the text goes, as the
  `!` says it.
- The edge has the pink in place of the accent of [ADR 0326](0326-colours-by-role-and-the-selected-windows-edge.md), so it too says that the keys go
  there. While they go elsewhere it is as any composer's, and the sign and the word stay pink.
- **The look is what the send does, not what the text says.** A queued message that is edited, or a composer that holds a secret, has none of it.
- A place too long for the row is cut in its middle, and is left out before the key is.
- **In the conversation it has a row of its own, with its last lines of output** (the author). The row says how it ended and how long it took,
  and holds at most 12 lines (the author). `RET` shows its buffer, while that is kept.
- **While the agent works, it stands after the conversation's rows,** and gets its place among them once the turn has ended.
- `M-p` after a `!` goes through commands only. A command that looks like it holds a secret is not written to the history's file.

### 4. What goes to the model

- **The output goes with the next message, once** (the author). The composer's row says so before the press, as for a reference. `d` on the
  command's row takes it out, and `+` puts it in ([ADR 0308](0308-the-composer-floats-over-the-transcript.md), "Called and put away, as amended", 2026-12-29; it was `a`). An empty composer's send sends the output alone, unless a paused queue goes on with it.
- **A send goes only with what the person was told,** as for a reference ([ADR 0373](0373-references-in-a-composers-message.md)). If the
  row has not shown what goes, or it changed since, the first press sends nothing and says it.
- **An output comes back with a message that did not go:** one taken out of the queue, dropped, or never read by the agent. It goes with the next.
  A queued message that is edited keeps its own outputs, and takes no other.
- **Over 64 KiB with the outputs, nothing is sent,** and the row says so. None is left out in silence: `d` takes one out.
- **What a command that still runs wrote so far does not go, in this build.** The message leaves without it and the row says so. It goes with a later
  message, once the command has ended or was stopped.
- A slash command, `/btw` and another shell command take no output.
- **Output that may hold a secret is held whole until `+` allows it** (the author). It is held when a line of it or the command looks like one, or
  the command names a file that may hold them. A file's name in the output is no secret. Some secrets have no such look, and pass.
- What is judged is what would go, and 4 KiB beside each cut, so that a cut parts no secret from its name.
- **Of a long output the first and last parts go, and the message says what was left out** (the author). At most 24 KiB go for a command, 4 of
  its start and 20 of its end (the author). oso writes no output to a file.
- It goes in a fence of its own under a line that says it is a command's output and not the person's words, escaped as all text oso composes.
  How the command ended and what was left out stand outside every fence, so that no program can write them.
- **The message sent shows it as one line that opens** (the author), as the output stands above it already.
- **Over `oso-restart` an output that goes with the next message is carried,** with its command's row, so that `d` still takes it out. It goes
  in the restart's state through memory, as a draft does ([ADR 0165](0165-native-claude-sessions-the-route.md), "Drafts across `oso-restart`, as amended"), and in no
  file. The new oso has told the person nothing, so a send stops until its row says what goes. All the command wrote, its buffer, is not carried.
  - **One held, as it may hold a secret, is not carried,** nor its row. The restart's question says how many and in which session, never the
    command. So does the question oso asks for an agent's restart, in the same words; one that goes without asking still asks nothing
    (the author, 2026-12-29). As not every restart asks, the new oso says how many too.
  - An oso that does not know these outputs is not sent them: the restart is refused, and says that `d` or a send gets it on.
  - A queued message refuses a restart, so its outputs are not lost.
  - An output whose session does not come back is lost, and the new oso says so.

- **A run of a project's build or tests goes the same way** once the person hands it to the session ([ADR 0361](0361-running-builds-and-tests.md),
  step 12; the author, 2027-01-01): it has a row here, and the rules above hold for it. Its row has `run` for the `!`, and shows the first lines of what goes.

### 5. What an agent can learn beside the message

- **Nothing through the agent channel.** The conversation, the composer and a command's buffer are withheld from every agent, that
  session's own included ([ADR 0165](0165-native-claude-sessions-the-route.md)).
- **Nothing from a picture of the window** ([ADR 0259](0259-a-picture-of-osos-window-for-agents.md)). It shows only what the channel's text would give. These
  windows, every float and the echo area are painted over.
- `*Messages*` and the log hold neither the command nor its output.
- **What any program of the person's can see, an agent's shell can too:** the command among the running processes while it runs, the history's
  file, and what the command changed.

## Changes to accepted ADRs

- **[ADR 0165](0165-native-claude-sessions-the-route.md),** step 2: a composer's text that begins with `!` no longer goes to the session.
- **[ADR 0261](0261-shell-command-and-async-shell-command.md):** a command's output could reach no agent. That of a composer's command goes with the person's message.
- **[ADR 0373](0373-references-in-a-composers-message.md),** section 3, "The conversation shows what was sent, whole": a command's output is
  the one exception, and is folded. `@cursor`, `@region` and `@diagnostics` stay whole.

## Consequences

- What a command prints reaches the model in the person's message. A program's output can hold words meant to steer the model, and the fence
  and its line only lower that risk.
- A command and an agent can work on the same files at once: a test may read half an edit.
- Nothing ends these commands if oso crashes, as for `M-&`.
- Output not sent is gone once the person quits oso or it crashes. To keep it, oso would have to write what programs wrote to a file. No
  question names it as oso quits; the guide says it.
- In a terminal session `!` stays the agent's own.

## Alternatives considered

- **Leave it to the agent.** Rejected: over the protocols oso speaks with them, the agents tried or read send the text to the model and
  run nothing.
- **Run whatever begins with `!`.** Rejected: a pasted or planted text would run with one press.
- **Two presses for every command.** Rejected by the author: a habit of pressing twice reads nothing.
- **Send the output as the command ends.** Rejected by the author: each small command would cost a turn, with no chance to hold it back.
- **Send only the output that is chosen.** Rejected by the author: "why does this fail?" would arrive with nothing behind it.
- **Leave out only the lines that look secret.** Rejected by the author: the rest of the file would go.
- **Wait for the agent's turn to end.** Rejected by the author: a long turn would hold back a `git status`.
- **Write a long output to a file for the agent to read.** Rejected by the author: it would stay on the disk, secrets with it.
