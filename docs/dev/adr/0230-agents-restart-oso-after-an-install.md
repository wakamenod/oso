# 0230. Agents restart oso after an install

- Status: Accepted, amended by 0312 (2026-12-19: what a restart would end) and 0331
- Date: 2026-12-06

## Context

`oso-restart` moves every terminal, session and unsaved text to the oso installed in this
one's place ([ADR 0133](0133-keeping-terminals-over-an-update.md)). Only the person runs it:
it is reach `Person`, and ADR 0133's Q2 (a) chose "Only the person, through `oso-restart`"
for its threat T-agent: a restart moves every terminal and session, and an agent that could
start one could make the person's next keys go elsewhere.

An orchestrator that merges, builds and installs oso then has to ask the person to type
`M-x oso-restart`, many times a day. The author chose (2026-12-05) to let an agent restart oso
through the agent channel, as the person's question allows, or with no question as the
person's `config.toml` allows, the same shape as
[ADR 0135](0135-agents-start-sessions-without-asking.md)'s starts. The author rejected any
way to restart oso from outside it, such as a shell command or a `just` recipe that pokes the
running oso: any agent's shell could use it.

What the restart guards today, and still guards with an agent asking:

- **The host's refusals:** a buffer that may hold secrets shown, a password asked, a
  terminal starting, more than 64 terminals, unsent text in a native session's queue, and
  another restart under way (`check_handover`, ADR 0133 "The command").
- **The binary's checks:** the running binary's own path, owned by the person or root and
  writable by no one else up to the root, executable, not setuid or setgid (ADR 0133, Q3).
- **The wait:** a native session's turn, git's runs and a file operation hold the restart
  until nothing has for 2 s ([ADR 0165](0165-native-claude-sessions-the-route.md), part 4b);
  `C-g` cancels the wait. Git's runs and native background work, which the restart ends, are
  asked about first.
- **T-agent:** the agent channel stops before the handoff, and each bridge follows its session
  to the new instance.

What a prompt injection could do with a restart: interrupt the person, end the background work
of native sessions, and apply whatever `config.toml` says now. An agent with `Bash` can write
`config.toml`, whose launch-only settings (`[agent-channel] start`, `[sessions]
agents_start_without_asking`, `agents_start_limit`, and this ADR's own) apply from the next
start only (ADR 0110, ADR 0135), so that a session that writes the file gains nothing in the
oso that runs it. A restart no one is asked about would end that guard.

## Decision

### The tool

- **`restart`,** a session tool (`sessions::tools::TOOLS`) with no arguments: reach `Change`,
  `Asks::UnlessRestartsAllowed`, not destructive, for hosted sessions only (`outside: false`),
  starting no session. Its channel method has the same name, and its reply is held as long as
  the person takes to answer (`Hold::Person`). It runs `oso-restart`'s path: the same
  refusals, the same binary checks, the same wait, and the same carry of terminals, sessions
  and unsaved text. `oso-restart` itself stays `Person`.
- **No arguments:** the question says only what oso knows, so the agent's text never reaches
  it.
- **Who:** any session oso hosts, through its bridge. No outside connection: one would be the
  way from outside the author rejected.

### The order

1. **What `oso-restart` would refuse** is refused at once, in its own words, and so is a call
   while another restart waits or another agent's restart is being looked at. The call is
   admitted then, as one that asks: it counts toward [ADR
   0178](0178-a-rate-limit-on-the-session-tools.md)'s 30 a minute, and `n` refuses the same
   call for a minute.
2. **A look on `oso-restart-look`,** answered within 5 s, runs the binary's checks as the
   restart's thread will, compares the file's identity with the one this instance started
   from, and reads `config.toml` again, with ADR 0108's checks, for what a start would apply
   of the launch-only settings above. A refused binary refuses the call, saying why.
3. **Every rule is looked at again** on the UI thread: the same caller on the same
   connection, and `oso-restart`'s refusals. Then the call is refused, asked or goes without
   asking (`sessions::tools::restart::decide`, below).
4. **Once agreed to,** the reply comes at once, before the restart begins: `restarting`,
   `asked`, `new_binary`, `waits_for` (what holds it now, named) and a `note`. The restart
   then waits as `oso-restart`'s does, a native caller's own turn included, and also while the
   person is busy (`App::agent_waits`: typing just now, a prompt, a menu, keys in progress).
   Then it begins as the person's does: the agent channel stops first (T-agent).
5. **A failure later,** a refusal when the wait ends or a new instance that does not take over,
   is said in the echo area only; the agent's next call reaches the oso that stayed.

### Asking (`[sessions] agents_restart_without_asking`)

- **By default each call asks:** `let session "NAME" restart oso into the build installed in
  its place?`, or `… with no new build installed?`; then `It ends git's runs in X, and
  background work in Y.` when it would, and `It applies config.toml's KEY = VALUE, ….` for each
  launch-only setting a start would apply otherwise than this instance did. `y` agrees to end
  the background work it named; work that starts in another native session meanwhile stops
  the restart, as for `oso-restart`.
- **`[sessions] agents_restart_without_asking = true`** (default `false`) lets a call go
  without asking, read as `agents_start_without_asking` is: from `config.toml` only, at oso's
  start only (a later change says "applies from the next start"), and never from a file other
  users in a group can change. At start with it on, `*Messages*` says so.
- *Amended 2026-12-19 (built 2026-12-20):* the background work a restart would end includes that
  of a session whose host an earlier restart's new oso could not attach ([ADR
  0312](0312-a-host-per-native-session-that-outlives-oso.md), "The hosts looked at before a
  restart, as amended"). A call that asks names it, and one that would go without asking is
  refused, naming it. A restart that first finds it after its reply stays here, and says so in the
  echo area only.
- **Without asking only when every rule holds,** else the call asks:
  - the caller is a session the person started, by a key or a `y` (ADR 0135, Q3);
  - **(i)** a file other than the one this instance came from is in its binary's place, so
    that an injection cannot restart oso for nothing;
  - **(ii)** no launch-only setting would apply otherwise at the start, so that an agent that
    wrote `config.toml` cannot apply it through a restart no one saw;
  - no `agent-restarts-ask` since.
  One that would go without asking but would end git's runs or background work is refused,
  naming them, rather than asked: no one agreed to end them.
- **`agent-restarts-ask` (`Person`)** makes every agent's restart ask; `agent-restarts-allow`
  takes that back. Unlike `agent-starts-ask`, it holds across restarts: the state a restart
  carries keeps it (`agent_restarts.ask`), so that the person's `y` to one restart does not
  turn unasked restarts back on.

### What the person sees

- The echo area and `*Messages*`: `Agent: session "NAME" restarts oso once nothing holds it
  [, without asking (agent-restarts-ask stops that)]; C-g cancels`, then `oso-restart`'s own
  lines. The new instance says `Agent: restarted at session "NAME"'s request`, the name carried
  in the state (`agent_restarts.by`).
- `*Agent*` logs `restart: from NAME`, then `refused`, `going without asking`, `allowed` or
  `refused` (the person's `n`), and `waits to begin`.

### Code

- `sessions::tools::restart`: `TOOL`, `Standing`, `goes`, the `Host` trait the app answers
  and a test fakes, `decide`, `question`, `said`, `restarted_said`, `ending_refused`, `NOTE`,
  `DETAILS`; `sessions::tools::QUESTION_WAITS` moves there from the app.
- `config`: `[sessions] agents_restart_without_asking`, `LaunchOnly` (what a launch's look
  applies of the launch-only settings, and which of them differ) and `next_launch`, which reads
  the file again for them; `Changes::agent_restarts`.
- `carry`: the state's `agent_restarts` (`ask`, `by`), read without refusing a state; no
  version change, as an older reader ignores it.
- The app: `app/sessions/tools/restart.rs` (the call, the look's answer, the question's plan)
  and `app/restart/agent.rs` (the refusals, the look's thread, the wait, the carried flag).
- One public item in a library crate: `oso_core::editor::SessionRequest::AgentRestarts(bool)`,
  beside `AgentStarts`.

## Changes to accepted ADRs

- [ADR 0133](0133-keeping-terminals-over-an-update.md), Q2 (a), "Only the person, through
  `oso-restart` (`Person`)", and "Only the person restarts" in "The author's choices": the
  person, or an agent's `restart` that the person's `y` or configuration allows, under this
  ADR's rules. oso still never restarts by itself.
- ADR 0133, Security, T-agent, "the command is `Person`": `oso-restart` is; an agent's restart
  is this ADR's tool, which asks unless the person's configuration allows it, and the agent
  channel still stops before the handoff.
- [ADR 0085](0085-agent-channel-and-oso-mcp.md), "anything that spawns a process" is
  `Person`: the session tool `restart` starts the installed oso, as ADR 0121 lets a session
  tool ask instead and ADR 0135 lets a configuration allow it.
- [ADR 0121](0121-agent-sessions-and-spaces.md), the session tools' table: a new row,
  `restart` | Change, asks (ADR 0230) | `oso-restart`'s path; without asking only as ADR 0230
  allows.
- [ADR 0178](0178-a-rate-limit-on-the-session-tools.md), Decision, "Which calls count": the
  list gains `restart`.

## Consequences

- An orchestrator installs a build and restarts oso into it; the person answers one `y`, or
  nothing when they set the key.
- Any hosted session can ask, 30 times a minute, each refused for a minute after `n`. With the
  key on, a session the person started can restart oso without asking once a new build is in
  place; a prompt injection there can interrupt the person after an install and end nothing
  but what the restart carries. Its native sessions stop and resume in the new oso, as for
  `oso-restart`.
- The reply comes before the restart, so the caller does not learn how it ended unless it
  calls again: a failure leaves the same oso, which answers.
- The look reads `config.toml` again, so guard (ii) holds even for a file written a moment
  before the call; the configuration's own once-a-second look is not waited for.
- `oso-restart` itself is unchanged.

## Alternatives considered

- **A shell command or `just` recipe that pokes the running oso:** any agent's shell could
  use it (the author's rejection).
- **Outside connections too:** the same, through `oso mcp` from any shell.
- **Only a space's orchestrator:** the main session and workers that install could not
  restart.
- **Hold the reply until the restart begins:** a native caller's own turn holds the restart,
  so the reply would never come.
- **An argument saying why:** the agent's text in the question is a spoofing surface, and
  what oso knows says enough.
- **`agent-restarts-ask` until oso restarts, as `agent-starts-ask`:** the person's `y` to one
  restart would silently undo it.
- **Compare with the configuration's last look:** a file written within its one-second look
  would slip past guard (ii).
