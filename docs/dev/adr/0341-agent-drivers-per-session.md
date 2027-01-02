# 0341. Agent drivers: a backend chosen per native session

- Status: Accepted (the author, 2026-12-22), with the answers to Q1 to Q12 below. Two probes were
  run the same day. Its steps are built, on macOS alone. Amended by 0353 (what a card
  leaves out for a driver), 0352 (`session_report`) and 0370 (`session_message`).
- Date: 2026-12-22

## Context

A native session ([ADR 0165](0165-native-claude-sessions-the-route.md)) is Claude Code's
`claude -p` with stream-json both ways. The author wants each session to run on a backend chosen as
it starts, with sessions of different backends side by side. The first other backend is opencode.
Later, a space's orchestrator may choose a worker's backend.

In this ADR a **driver** is the part of oso that knows one backend. There would be two: `claude`,
today's route, and `opencode`.

What is said of opencode was read from its source and documentation at v2.6.7 and v1.19.6. What was
also run is under "Step 0, as measured" and "Second probe, as measured".

### What is Claude's own in oso today

Paths are under `crates/oso/src`. Line counts leave out tests.

| Area | Where | What is Claude's |
| --- | --- | --- |
| The line | `sessions/command.rs`, `start.rs`, `start/connect.rs`, `settings.rs` | Every flag, `--settings` with its hook, `--mcp-config`, `--append-system-prompt`, `--add-dir` |
| Finding the program | `sessions/launch.rs` | The name `claude` and `[sessions] claude`; the login shell part is general |
| Decoding | `sessions/native/wire.rs` and `wire/` (about 3,900 lines) | The whole format |
| Writing | `sessions/stream.rs` | `user_message`, `control_request`, `initialize` sent first |
| Permissions | `native/asks.rs`, `native/request/`, `hosting/native/permissions/` | `can_use_tool` and its answer ([ADR 0195](0195-a-native-sessions-requests-over-its-own-stream.md)); `AskUserQuestion` and `ExitPlanMode` by name |
| Interrupt | `native/interrupt.rs` | A control request, then `SIGINT` and a resume |
| Session id | `sessions/identity.rs`, `record.rs` | oso makes a UUID and passes it with `--session-id` |
| History | `transcripts.rs`, `history.rs`, `native/past.rs`, `registry.rs`, `titles.rs`, `adopt.rs` | Claude Code's transcript files and registry |
| Usage | `usage_probe.rs`, `usage_view.rs`, `native/usage.rs` | `get_usage`, `rate_limit_event` |
| Side questions | `native/side.rs` ([ADR 0239](0239-side-questions-in-native-sessions.md)) | `side_question` |
| Model, effort, mode | `native/choice.rs`, `native/mode.rs`, `channel/protocol/mode.rs` | `/model`, `/effort`, `set_permission_mode`, the mode names |
| Extras | `native/remote.rs`, `suggest.rs`, `todo.rs`, `sent_files.rs`, `wire/peer.rs` | Remote Control, suggestions, to-do calls, `SendUserFile`, `SendMessage` |
| Restart | `stream/kept.rs`, `stream/host/replay.rs`, `carry/native_carried.rs` | Which lines are kept: `init`, `initialize`'s answer, `can_use_tool`, `TodoWrite` |
| The bridge's proof | `sessions/bridge.rs` | The bridge's parent must be the session's `claude` |
| Orchestration | `native/stand_in.rs`, `worktree/brief.rs`, `native/ending.rs` | Rules by Claude's tool names; "report back with SendMessage" |
| The TUI | `hosting/switch.rs`, `sessions/rules*`, `screen.rs` | Claude Code's screen |

What is already general, but for names: the session host (`crates/oso-session-host`, [ADR
0312](0312-a-host-per-native-session-that-outlives-oso.md)), which splits lines and never reads
them; the stream's threads and limits; the composer, queue and prompt history; folding, drawing and
docking; spaces, worktrees, the record, wakes and restart holds.

`wire::Event` is in practice the common event set: about 100 files outside `wire/` use its types,
and about 26 of them match on its variants. That is the bulk of the refactor.

### opencode, as far as it matters here

- **Two live lines.** V2 (2.6.7, 2026-12-22) is on GitHub; homebrew-core has 2.5.1. V1 (1.19.6,
  2026-11-17) is still npm's `opencode-ai` and the project's own Homebrew tap. They share the
  command's name and the configuration paths. Releases come every one to three days.
- **Its permissions allow nearly everything.** Unless configured, it asks for almost nothing: reads
  of `.env` files ask, and V1 also asks outside the project. Its own `SECURITY.md` says permissions
  are no sandbox.
- **A project can run code in it:** `.opencode/` plugins run in its process, and a project can name
  MCP servers, commands and skills. It also reads `CLAUDE.md` where there is no `AGENTS.md`.
- **Provider keys** are in its own store or in environment variables. Signing in is the person's, in
  a terminal.
- **Its sessions** are in one SQLite database, shared with its own TUI.

## The two routes

**(a) `opencode serve`:** HTTP on the loopback with a password, and events as server-sent events.
**(b) `opencode acp`:** the Agent Client Protocol, version 1: JSON-RPC, a message a line, on
standard input and output.

| | (a) `serve` | (b) `acp` |
| --- | --- | --- |
| Transport in oso | A long-lived HTTP client. oso has no network code (ADR 0010); [ADR 0191](0191-local-tools-and-services.md) allows only short `curl` runs | Lines on pipes, as today |
| Session host and restart | Nothing to carry: attach again by address and password. Something must keep the server alive | The host and the pipe carry work as they are |
| Stability | 214 operations; called experimental in its own description. 2.1.0 removed 28 operations and 2.4.0 six | A versioned protocol, in V1 and V2. What oso would use was only added to between 2.1.0 and 2.6.7 |
| Missed events | `/api/event` does not replay; a durable log exists, marked experimental | Pipes lose nothing; `session/load` replays the history |
| Start, prompt, resume, fork, close | Yes | Yes |
| Text, thinking, tool calls, diffs | Yes | Yes |
| Interrupt | Yes | `session/cancel`; the process stays |
| Permission request | Once, always, reject, and a message with a reject | Once, always, reject; **no message** |
| Questions | Forms | `elicitation/create`, V2 only |
| Message into a running turn | Yes | `_session/steering`, an extension, from 2.3.0 |
| Model, effort, agent | Yes | Session config options |
| End of a prompt's turn | Execution events | The answer to `session/prompt`, with its reason and tokens |
| Turns opencode starts itself, after a background subagent | Execution events | **Updates come, but no start and no end** |
| Side question (`/btw`) | `generate` | No |
| Plan limits | Only its own Console's | No |
| Secret oso holds | The server's password | None; V2's `acp` makes a private server and password for itself |

Neither has a counterpart of prompt suggestions, Remote Control, messages between sessions,
`SendUserFile`, a plan's approval, or a to-do list that is on by default.

**The author chose both:** (b) as the session's main line, and HTTP only where (b) falls short (Q1,
Q5). (b) fits the transport, the host and the restart that oso has, and is the smaller contract.
Step 0 found that HTTP cannot be added to an `opencode acp` session, so a plugin takes its place
(Q11).

## The author's answers (2026-12-22)

The author, 2026-12-22:

- **Q1, route:** both. ACP is the main line; HTTP only where ACP falls short.
- **Q2, versions:** V2 from 2.6 only.
- **Q3, permissions:** oso's asking rules by default, and a setting to use the person's own opencode
  configuration as it is.
- **Q4, choosing:** `[sessions] driver` is the default; a prefix argument chooses for one start.
- **Q5, turns opencode starts itself:** their start and end come from opencode's local HTTP events,
  with an exception to ADR 0010 for that local process alone.
- **Q6, agents choosing:** only among the drivers the person lists in the configuration.
- **Q7, reports:** a new tool, `session_report`, in an ADR of its own, as it changes ADRs 0121 and
  0302.
- **Q8, the bridge's proof:** each driver states its depth, at most the parent's parent.
- **Q9, the name:** `*opencode: NAME*`; Claude's stays.
- **Q10, the ACP driver:** opencode only at first.
- **Q11, the self-started turns:** ACP and a small plugin of oso's in opencode, which reports turns'
  starts and ends over a Unix socket and carries interrupts. No exception to ADR 0010. The plugin's
  text needs the author's approval. This replaces the HTTP of Q1 and Q5.
- **Q12, the asking rules:** laid over every agent by the plugin's hook and opencode's policies
  together, with the project's configuration on. oso reads no opencode configuration. The two gaps
  that this leaves are in section 5.

## Step 0, as measured (2026-12-22)

opencode 2.6.7 for macOS on Apple silicon, the official release, its archive's SHA-256 matching the
release's `SHA256SUMS` and its binary signed with a Developer ID and notarized. It ran in a scratch
home with no sign-in, under a sandbox that refused the person's home and every network but the
loopback, with a stand-in model.

**Confirmed**

- The handshake, `session/new`, a prompt, tool calls, a permission request, a question, cancel, load
  and resume work over ACP as section 2 says. A plain reject ends the turn with `cancelled`.
- V2's chain is `opencode acp`, its private `serve`, then the MCP server: the bridge's parent's
  parent is the process oso starts. The bridge's environment does not hold the server's password.
- A background subagent's end starts a turn by itself, and ACP sends its text with no start and no
  end.
- A subagent's permission requests come on the root session, marked with the child's id and title.
- With Code Mode, oso's tool is reached only through `execute`. Named in `OPENCODE_CONFIG_CONTENT`
  with `codemode: false`, it is a tool of its own, `oso_ping`.
- A deny rule for `subagent` takes that tool from the model.

**Overturned or new**

- **HTTP events cannot be had for an `acp` session.** Its private server has a random port and a
  random password that nothing gives out, and `acp` has no option to use another server. A second
  `opencode serve` on the same database, with a password of oso's, saw none of the session's events:
  `/api/event` and `/api/session/active` speak only for their own process, and the durable log gave
  only a sequence number, as events are not kept by default.
- **A plugin does see them.** One of oso's, named in `OPENCODE_CONFIG_CONTENT`, ran inside the
  private server and wrote each `session.execution.*` event to a Unix socket. The start and end of
  every turn came, the self-started ones and the subagent's too.
- **`session/cancel` does not stop a self-started turn.** It ran to its end. The plugin's
  `session.interrupt` stopped it at once.
- **`opencode serve` alone, over HTTP,** gave the same starts and ends in one process.
- **An agent a project defines loosens oso's rules.** Global rules of a project did not, but an
  agent's own `allow` did, and a command ran unasked. Setting the same agent's rules in
  `OPENCODE_CONFIG_CONTENT` closed it for that agent, and turning the project's configuration off
  closed it whole.
- A message sent during a self-started turn joins it and is answered at its end; `_session/steering`
  works there too.
- Two processes can hold one conversation at once; opencode refuses neither.
- A session given no message can still be resumed after its process ends.
- Killed with `SIGKILL`, `acp` leaves its server running for 3 to 4 seconds.
- `session/new` took about 9 s on the first run and 1 s after. The two processes took about 430 MB
  of resident memory together, with shared pages counted twice.

**Not measured:** a carried pipe, a real provider, Linux.

## Second probe, as measured (2026-12-22): can oso's asking rules be passed?

The same release, checks and sandbox. The stand-in model ran a shell command in each case; "passed"
means that it ran and nothing was asked. With no rules of oso's every case passed, so the test can
tell. Three ways were tried, each given in `OPENCODE_CONFIG_CONTENT`:

- **By name:** asking rules set on every agent that is there at the start.
- **Hook:** oso's plugin turns an `allow` into an `ask` as opencode judges each request.
- **Policy:** opencode's `experimental.tool.auto` denied, so that nothing is allowed unasked, and
  `experimental.permission.save` denied, so that no approval is saved or used.

| Case | By name | Hook | Policy |
| --- | --- | --- | --- |
| `build`, and agents of the project's `opencode.json` | asked | asked | asked |
| Agents in `.opencode/agent/*.md`: V2's and V1's format, one renamed inside its file, a mode | asked | asked | asked |
| The person's own agent | asked | asked | asked |
| A subagent of the project's, and `explore` | asked | asked | asked |
| A command that names an agent, or a subagent | asked | asked | asked |
| An agent or subagent **added while the session runs** | **passed** | asked | asked |
| After an earlier **"always"**, saved in opencode's database | **passed** | asked | asked |
| The project's policy allows it all | asked | asked | **passed** |
| A plugin of the project's allows it all | **passed** | asked | asked |
| The project denies plugins, from the start or live | asked | **passed** | asked |
| An agent that **denies** the shell | **became an ask** | denied | denied |
| A command file's `` !`shell` `` block | **passed** | **passed** | **passed** |

- **Hook and policy together** asked in every case of the first five rows, after "always", and when
  the project denied plugins live. They were passed only when the project both denied plugins and
  allowed `experimental.tool.auto`, and by the command file's block.
- When the plugin is unloaded, its socket closes at about the moment the first request passes. It
  warns; it does not prevent.
- A request inside a Code Mode script reaches the hook by itself.
- **`AGENTS.md`** is read with the project's configuration on, and **not** with it off. Named in
  `instructions`, it is read when off, and once only when on.

## Third and fourth probes, as measured (2026-12-23 and 2026-12-24)

The same release, on macOS, with a plugin that has the hook, the turns and the interrupt together. The
third made the plugin's text, and the fourth ran it unchanged. In the fourth:

- **The first word** came before `session/new` was answered in 118 of 118 starts, and nothing ran
  unasked.
- **A reload** left no gap in the asking: 14,840 commands over 47 reloads were all asked. The bridge
  is not started again.
- **A turn's end** that came while the socket was closed was lost: 8 of 272 turns, with a plugin
  slowed by 4 s, and none of 633 with the plugin as it is. The plugin's interrupt did nothing 2 times
  in 205, both around a reload.
- **After the end** of its input, or a SIGTERM with it, opencode, its server and the bridge were gone
  within 0.2 s; after SIGTERM alone, within 5.6 s. After SIGKILL the server lived on for up to 12.3 s,
  not the 3 to 4 above.
- **`session/new`** took 9 s in the middle and 86 s at most, with much else running, and was refused 6
  times with `CatalogNotReady`.
- **The path of a plugin** must be a directory. A path to a file is refused, and opencode goes on
  without it.

**Not measured:** Linux, and npm's launcher.

## Decision

### 1. The boundary

A driver is chosen once, as the session is ordered, and kept for the session's life. A conversation
never moves between drivers.

**The driver owns:**

- finding its program, its arguments and environment, and what it must be told not to load;
- the handshake, and when the first message may go;
- reading a line into common events, and what it writes for: a message, a steer, an interrupt, an
  answer to a request, a mode, a model, an effort, a side question;
- the conversation's id: made by oso (`claude`) or by the agent (`opencode`);
- where earlier turns come from;
- which lines a restart needs, and what in-flight state goes with them;
- how the channel's bridge is given, and how far below the process it stands;
- what it can do (section 3).

**What stays common:** rows, folding, drawing, the request UI, composer, queue, history of prompts,
wakes, spaces, worktrees, the record, the host, the stream's threads, and all rules of trust.

**Its form:** a module `sessions::driver` in the tip crate with `claude`, `acp` (the protocol's
lines alone) and `opencode` (what is opencode's on top). Dispatch is a `match` on `enum Driver`, not
a public trait: the set is closed, and the compiler then finds every place a new driver must be
thought of. No new crate and no new crate edge. A guard test in `crates/oso/tests/architecture`
lets only `sessions::driver::claude` name Claude's wire types.

ACP's reader is **stateful**: an answer carries only its request's id, and a tool's update only what
changed. So a driver's reader is a value the reading thread owns, `read(&mut self, line) -> events`.
Claude's keeps no state.

### 2. The common events

Named for what the rows and the state need, not for either wire:

| Event | Claude | opencode by ACP |
| --- | --- | --- |
| `Ready` (model, directory, version) | `system/init` | the answers to `initialize` and `session/new` |
| `TurnStarted`, `TurnEnded` (how, tokens, cost) | stream, `result` | oso's `session/prompt` and its answer |
| `Text`, `Thinking` (message, whole or a part) | partials, `assistant` | `agent_message_chunk`, `agent_thought_chunk` |
| `ToolStarted`, `ToolChanged`, `ToolEnded` | `tool_use`, `tool_result` | `tool_call`, `tool_call_update` |
| `PersonMessage` (from where) | the replayed `user` line | oso's own send, once its turn reacts or is answered without an error; `user_message_chunk` in a load |
| `Asked`, `AskWithdrawn` | `can_use_tool`, its cancel | `session/request_permission`, its cancel |
| `Question`, `PlanReady` | by tool name | `elicitation/create`; none |
| `Child` (subagent: running, ended) | `Task`, `Background` | `opencode/session/child_update` |
| `Compacting`, `Compacted` | the same | `compaction_update` |
| `Options` (models, efforts, modes, commands, title) | `initialize`'s answer | config options, `available_commands_update`, `session_info_update` |
| `Usage`, `Retry`, `Unreadable`, `Other` | the same | `usage_update`; `opencode/retry` |
| `Claude(…)` | suggestions, Remote Control, peer messages, limits, sent files | never |

- **A tool call has a kind and a shown name.** The kind is oso's: read, edit, run, search, fetch,
  agent, question, plan, todo, channel, other. Its path, command and diff are fields of their own.
  Rows, grouping, the secret check and the orchestrator's stand-in rules
  ([ADR 0186](0186-a-spaces-orchestrator-answers-its-workers-tool-calls.md)) read the kind, never a
  backend's name. An unknown name is `other`, which no rule allows. Where a kind is too coarse to
  keep what is shown or allowed today, the name is read beside it ("Tool calls, as amended").
- **A sent message's row.** Claude replays what it took; ACP does not. The opencode driver makes the
  event itself once the line is written, and marks it unsent if the prompt is answered with an
  error.

### 3. What a driver can do

A driver says which of these it has, and for ACP the handshake's answer narrows it: steer, side
question, usage limits, suggestions, Remote Control, plan approval, deny with words, fork, TUI
hand-off, peer messages. A command whose feature is missing refuses in the echo area ("opencode has
no side questions"), and nothing of it is drawn. There is no emulation at first, but for one:

- **A deny in the person's words.** By ACP a plain reject ends opencode's turn and carries no text.
  oso rejects, then sends the words as the next message, before any that are queued. The request's
  line says so: "Denied; your words were sent as the next message." (the author, 2026-12-24).
  opencode sends one request at a time. After a reject it may still send the next one, and withdraws
  it as the turn ends, so oso takes that card down.

### 4. opencode's process

- **One `opencode acp` a session,** through the person's login shell, as `claude`; and through the
  session host from step 7 on, not before (the author, 2026-12-24). A host is there to outlive oso,
  which needs step 7's resume. Not one for several: it keeps MCP servers by directory, so two
  sessions of one directory would share one bridge and one `OSO_SESSION`.
- **Found** as `opencode` on the shell's path, or by `[sessions] opencode`. Its version is read from
  its answer to `initialize`, before a session is opened. Below 2.6, or from 3.0 on, it goes no
  further, and says why (the author, 2026-12-24). oso never installs or updates it, and sets
  `OPENCODE_DISABLE_AUTOUPDATE`.
- **oso's settings for it** go in `OPENCODE_CONFIG_CONTENT`, for that process alone. That outranks
  the person's and the project's files; only managed settings outrank it. Policies are
  the exception: there the person's and the project's outrank oso's (section 5). Nothing is written
  to opencode's files.
  - **One more thing outranks it:** a login profile that exports `OPENCODE_CONFIG_CONTENT` itself, as
    the shell reads it after oso set the variable. oso's plugin is then missing, so no message is
    sent. The words that 6.6 shows then are to name this cause (the author,
    2026-12-24).
- **The handshake:** `initialize`, then `session/new`, or `session/resume` or `session/load` for one
  that ran before. oso offers forms, compaction and child updates; it offers **no** file system and
  no terminal, so opencode does its own work and oso serves it nothing.
- **A start may take 120 s,** for the answer to `session/new` and the plugin's word together. After
  10 s a row says that it is still starting. When `session/new` is refused with `CatalogNotReady`,
  oso sends it again within that time (the author, 2026-12-24). On a busy machine it took up to 86 s
  in the fourth probe.
- **A stop** sends `session/cancel` and waits for the prompt's answer, at most 1 s, then closes the
  input and sends SIGTERM, then SIGKILL as for `claude` (the author, 2026-12-24). No other pause is
  needed. Without the cancel, a running shell command can live on where opencode's shell daemon does
  not run.
- **A command that the agent detached** (`nohup … &`) outlives every way to end the session. oso only
  documents it (the author, 2026-12-24).
- **Shell commands run in a daemon of opencode's,** `opencode-pty`, whose socket is in
  `/tmp/opencode-pty-UID`. It ends with the session, and oso leaves it alone.

### 5. Permissions

- **What asks.** Every action, but for reading, searching, the agent's questions and starting a
  subagent, whose own requests are judged in turn. Reading `.env` files asks, and so does a search
  whose path or file filter names one (the author, 2026-12-24): opencode asks for a search by its
  words alone. **A search can still show a line of a `.env` file unasked:** one whose filter matches
  the file without naming it, such as `.en*`, even when git ignores the file; and one with no filter,
  when git does not ignore it. **A read is judged by where its path leads,** not by how it is written: "Where a
  read leads" below. `[sessions] opencode_permissions = "own"` leaves the person's
  configuration as it is; the session's footer then says so. As it widens what an
  agent may do, it applies from oso's next start only, never from a file that a group can change, and
  an agent's restart question names it (the author, 2026-12-24).
- **How it is laid over every agent** (Q12): by the plugin's hook and by the policies, together.
  Both judge each request as it comes, whatever agent it is from, so oso needs no list of agents and
  reads no configuration of opencode's. Neither turns a denial into an ask. The policy stands while
  the plugin does not, and the plugin where a project's policy undoes the policy.
- **No plugin, no turn.** Before the first message, and again after each reload, oso waits for the
  plugin's word that its hook stands. When its socket closes while the process runs, oso sends
  no message and waits 10 s for a new word. If none comes, it ends the process and says why. A turn
  under way goes on meanwhile.
  - This was "at once" before (as amended, the author, 2026-12-24). A reload closes the socket too:
    opencode loads the plugins again when the configuration names other ones, or when a plugin's file
    changes, but not for a changed command or agent. In the fourth probe the new word came
    769 ms later at the longest, mostly within 1.2 ms. opencode held each request made in a gap until
    the new word.
  - A project that undoes both rules, as below, has those 10 s as well.
  - opencode unloads a directory after an hour with no work, and the plugin with it, so oso would end
    an idle session. oso's configuration for the process turns that off
    (`experimental.location_idle_timeout`; the author, 2026-12-24). A project's file did not turn it
    on again in the sixth probe.
- **Two gaps remain,** which the author accepted with Q12:
  - **A project that undoes both, while a session runs.** If its configuration comes to deny plugins
    and to allow `experimental.tool.auto`, opencode asks for nothing more. oso sees the plugin's
    socket close and ends the process after the wait above, but commands may have run unasked until
    then. At a session's start the same project gets no turn, as the plugin's word is missing.
  - **Shell blocks in command files** (`` !`command` ``). When the person sends such a command,
    opencode runs its blocks with no request at all. Neither the hook nor the policies see them.
- **opencode's own tools for sessions, worktrees and automations do not ask,** but for a move to another
  project, and no policy shuts them (sixth probe): they start and move sessions, make worktrees and start
  prompts later. Making a worktree runs the repository's `post-checkout` hook with no request. A request
  of a session that they start reaches nobody.
  - **They are off in a session an agent started and in a space's orchestrator, and on in one the person
    started** (the author, 2026-12-24). oso turns off the four plugins of opencode's that bring them.
  - A session counts as an agent's also when the person said `y` to its start. The person's own is one
    whose recorded origin is the person, with no parent, and that no space has or had as its orchestrator.
  - It is read from the session's record each time its process starts, so a resume keeps the first answer,
    whoever resumes it. The person typing in it changes nothing.
  - **What this cannot do:** the record is a file that an agent can write. One that makes itself the
    person's there has the tools from the next start.
- With `"own"`, neither the hook nor the policies are set, and no tool is turned off; the plugin only
  reports turns and interrupts.
- **"Always" is never offered.** It would save a lasting rule for the whole project in opencode's
  database, out of the person's sight.
- A subagent's requests come on its root session and are shown with the subagent's name. The hook
  and the policies judge them as any others.
- **In opencode each tool asks by itself.** oso's plugin asks beside it about every tool that oso does not know as opencode's
  own, before it runs: "The tools that oso does not know" below.
- **This is not a boundary.** An agent that may run a shell can do what the shell can. The private
  server's password was in its first environment; `ps` did not show it.

### 6. Trust, and what oso reads and passes

- The gate is ADR 0165's Q5, unchanged: a native session only in a trusted project, as opencode runs
  a project's plugins.
- **In a project its configuration is on,** and with it, unasked, its plugins, its MCP servers and
  the shell blocks of its commands. A trusted project may already run code by its build; this is the
  same trust.
- In a space's own directory ([ADR 0176](0176-native-orchestrators.md)) the project's configuration
  is off (`OPENCODE_CONFIG_PROJECT_DISABLE` and `OPENCODE_DISABLE_PROJECT_CONFIG`, both, as the first
  counts alone once it is set, even to `0`) whatever section 5's setting says, as `claude` gets
  `--setting-sources=user`. `AGENTS.md` is then not read either, unless oso names it in
  `instructions`. oso passes its own by `instructions` (the author, 2026-12-24), as step 9.5 says; only
  one that orchestrates the space, or did, starts there.
- **In a project that is not trusted** it does not start, and the refusal names `trust-project`. It
  has no terminal to fall back to, and Claude is not started in its place (the author, 2026-12-24).
- oso reads none of opencode's files, database or keys, and passes no key. A key in the environment
  reaches opencode only if the person lists its name in `[sessions] env`.
- When opencode says it needs signing in, the session shows the command to run in a terminal. oso
  does not start a sign-in.

### 7. oso's channel

- The bridge is named in `OPENCODE_CONFIG_CONTENT`, with `codemode: false`, `--claim` and
  `OSO_SESSION`, and not in `session/new`'s `mcpServers`, which cannot turn Code Mode off.
- **Its proof changes.** V2's chain is `opencode acp`, its private server, then `oso mcp`: the
  bridge is a grandchild of the process oso started. `bridge::admit` takes the depth from the
  driver: the parent for `claude`, the parent's parent for `opencode`. Each process
  between must be named by the system with its start time, and all other checks stay: the claim, the
  same program, one slot, bound to its first process. "Any descendant" is refused: the agent's own
  shell is one.
- **npm's package is refused** (the author, 2026-12-24). Its `opencode` is a script that starts the
  real program, so every process is one deeper. Allowing one more level is not safe: with the
  program itself, a bridge started from the agent's shell stands at that same level. The session
  sends no message, and says which program to name in `[sessions] opencode`.

### 8. Resume, restart and the record

- **oso's session id stays its own UUID.** The record gets `driver` (absent: `claude`) and
  `conversation`, the agent's own id. It is untrusted text: `ses_` and at most 64 letters and
  digits.
- **An older oso** that reads such a line would take it for a Claude session. So the version that
  first writes `driver` must come after one that leaves out a line naming a driver it does not know,
  and keeps it in the file.
- **Resume:** `session/resume` when the rows are there; `session/load` when they are not, whose
  replay is folded as earlier turns. opencode's database is never opened. A session given no message
  resumes too.
- **No second process for one conversation.** opencode does not refuse one, and the person's own TUI
  shares the database. oso holds one process a conversation; it cannot see the TUI's, and says so in
  the documentation.
- **`oso-restart`:** the process can be carried as it is, by the host or by its pipes. The driver
  names what goes with it: the lines of the two handshake answers, the last options and commands and
  each open request, and the next request id and the id of the prompt in flight. The host's blob
  gets `driver` as a new key.
- **An oso that does not know the driver** leaves the host alone and says so.

### 9. Side by side, and delegation

- Nothing in the app is one per backend but `*usage*` and history search, which stay Claude's and
  say so.
- `start_worktree_session` and `session_start` get an optional `driver`, one of those in `[sessions]
  agent_drivers`; without the list, only the caller's own. `model` is checked by the driver:
  opencode's is `provider/model`. The mode `tui` with `opencode` is refused at first. "As built, step
  9.1" below has the rest.
- `session_list` and `session_state` say each session's driver.
- **Reporting back:** by `session_report` (Q7), decided in its own ADR. Step 9 waits for it.
- **Wakes** ([ADR 0302](0302-a-workers-turn-end-wakes-its-orchestrator.md)) come from `TurnEnded`,
  held while a child runs or a self-started turn does (section 10).
- The one-shot runs (a space's names, a dictation's fix, a capture's tidy) stay `claude`'s.

### 10. oso's plugin, and the turns opencode starts itself

Why a plugin, and not HTTP beside ACP:

- **One process or two?** `opencode acp` always starts a private `opencode serve` of its own. That
  server speaks HTTP, but only `acp` can reach it. No one opencode process serves both ACP to oso
  and HTTP to oso, and a second server does not see the first one's turns.
- **Address, port and password:** `127.0.0.1`, a port the system picks, Basic authentication as
  `opencode` with 32 random bytes. `acp` keeps all of it to itself. Finding the port among the
  system's sockets would still leave the password, which oso should not dig out of another process.
- **So HTTP beside ACP is not possible** in 2.6.7 without changing opencode.

So oso loads **a small plugin of its own** (Q11):

- One file of JavaScript, `index.js`, shipped in oso and written to a private directory of its own,
  which `OPENCODE_CONFIG_CONTENT` names: opencode refuses the path of a file, and goes on without
  the plugin. The directory is in oso's state directory, named by the text's own SHA-256, shortened
  (the author, 2026-12-24). It was one for each version of oso before, but two dev builds of one
  version may hold different texts, and a file that changes reloads the sessions that run it. No
  dependency, no package fetched.
- It connects to a Unix socket of oso's and writes a line for each `session.execution.*` event of
  any session: its type and the session's id, never text. It takes one command, to interrupt the
  session. It also holds section 5's hook. It opens no file; the hook asks the system where a path leads.
- It also says when a session moved, with the new directory, and that a request of a session waits, with
  the session's id alone (the author, 2026-12-24). ACP tells oso neither for a session that opencode
  started itself.
- **opencode loads it once for each directory it works in, and its first line names that directory** (the
  author, 2026-12-24). Every directory that came must stand: one that has no connection for 10 s ends the
  session.
  - A connection stands for its own directory only, so a new one never covers one that is lost.
  - When oso refuses a first line from the session's own process (it cannot read it, or it is of another
    version or without the hook), a directory is not heard, so the session ends. A project's own plugin
    can bring this about, on purpose or by a mistake: that is the safe side.
  - Two connections for one directory for more than 1 s end the session. A reload has two for a moment.
  - At most 32 directories; one more ends the session.
  - A directory is absolute, at most 4,096 bytes and without control characters, and oso shows it only
    escaped and cut.
  - **What this cannot do:** a project's own plugin runs in the same process and can pose as oso's. When
    oso's is gone it can send the lost directory's line itself, and oso cannot tell. No word from inside
    that process can prove otherwise; trust in the project is what guards against it.
- **It keeps the names that begin with `oso_` for oso's own server.** opencode makes a tool's name of its server's and its own, with `_`
  between, and with `_` for each character of the server's that is no ASCII letter, digit, `_` or `-`. So the plugin removes every
  server whose name goes on after `oso` with anything but an ASCII letter, a digit or `-`. It does so before its first line and again
  when opencode reads its servers anew, also with `"own"`. Such a server gives no tools in a session of oso's.
- **It uses the sessions' socket** that the bridges use, as oso can tell the two apart at a
  connection's first line (the author, 2026-12-24; step 6.4). So the places where the architecture test
  lets oso listen stay as they are (`crates/oso/tests/architecture/listening.rs`).
- oso proves the peer as it does the bridge: the process is `acp`'s child, at the depth the driver
  states. What it says is a state, never a permission: answers go over ACP alone.
- **Each time it connects it names the turns it saw begin** and not end, after a reload too, and then
  says when each is over, as the end of a turn that ends while the socket is closed is lost otherwise
  (the author, 2026-12-24). opencode gives a plugin no list of the sessions that run. So a turn that
  begins while no plugin listens is not named, and only its end comes.
- **Too many lines end the connection:** more than 2,000 in 10 s (the author, 2026-12-24). A turn gives
  two or three. The person is told, and the session ends as when the plugin's word is gone. *As amended
  2026-12-26:* so does a line that is none of the plugin's or is too long. In each case the word ends at once and not
  after 10 s, as the plugin connects again.
- When it does not connect, or its version does not fit, no message is sent and the session says
  why. A turn is never guessed.
- An interrupt goes as `session/cancel` for oso's own turns, and by the plugin for the others. When
  no end comes, oso sends the same one again after 1 s, and the plugin's also on a new connection
  (the author, 2026-12-24): one sent around a reload can be lost.
- **The plugin's interrupt never goes to a turn whose prompt has no answer yet** (the author,
  2026-12-24). When it comes before opencode has taken the prompt's message, opencode may never
  answer that prompt, and refuses each later one. Sent at a turn's start, the plugin's interrupt did
  this in 2 of 453 tries, and `session/cancel` in none of 260.
- **When the plugin says that a turn is over and its prompt has no answer 2 s later,** oso sends
  `session/cancel` (the author, 2026-12-24), which freed the session each time. If the answer is only
  late, the cancel does no harm to the next prompt, but a turn that ended well can be answered as
  cancelled: the end that the plugin said is the one shown.
- **A message that opencode had not taken when its turn was interrupted** is not lost, and did not
  run by itself in the 6 s it was watched: opencode gives it to the model with the next prompt, as it
  does an interrupted message that it had taken. So oso does not put it back into the composer (the
  author, 2026-12-24).
- **When its connection closes, the plugin connects again to the same path** (the author, 2026-12-26), until
  opencode ends or unloads it. It waits 0.25, 0.5, 1, 2 and 4 s, then 5 s each time; after a connection that stood for
  more than 5 s the waits begin anew. The hook goes on asking meanwhile, with nobody to answer.
  - **On each connection it says its present state** (the author, 2026-12-26): the first line with the turns that run,
    then where each session that moved is, then each session with a request that waits. What began and ended while it
    had no connection is not said.
  - A request that is answered in the moment of a reload, with no plugin listening, is said to wait until its turn
    ends. The person sees nothing of it: oso reads that line, and shows nothing by it yet.
  - Measured with opencode 2.6.7 (2026-12-26): it came back after gaps of 1 s, 3 s and 10 minutes, after a reload with
    no oso there, and with two directories. A request that waited over the 10 minutes ran nothing, and once when
    answered.
  - Since step 7.4 another oso takes the process over from its host, and the plugin connects to that one. *This said on
    2026-12-25 that the plugin does not connect again.*
- **Its text is gated:** it is shown to the author, with its SHA-256, before it is committed.

There is no exception to ADR 0010: a Unix socket is what the bridge uses today.

## Steps

Each is its own pull request, or several. Sizes are estimates from the counts above, tests left out.
No step before 6 changes what a person sees.

- **0. Probes.** Four done (above). **Still to confirm,** each before the step that needs it:
  - before 6.3 is merged: the first three points of the fourth probe, on the plugin's new text;
  - before 6 starts on Linux: the fourth probe there;
  - before 8: a real provider, which needs the person's own sign-in;
  - at each new minor version of opencode: the second probe's table, kept as a script, as
    `experimental.tool.auto` is experimental and undocumented.
- **1. Move.** `sessions/native/wire` becomes `sessions/driver/claude/wire`; the line and settings
  follow. Paths only: about 4,000 lines moved and about 100 files with changed imports. The diff has
  no logic, and every fixture, snapshot and e2e flow passes unedited.
- **2. Common events.** Claude's reader gives section 2's events; the files that match and those
  that use tool names change. About 2,000 to 4,000 lines, the riskiest step. Done one family at a
  time (text, tools, requests, turns, the rest), with recorded streams drawn before and after and
  compared byte for byte.
- **3. Writing and features.** The stream's writes go through the driver, and features are asked for
  by section 3's list. About 1,000 lines.
- **4. The record, blob and carry** learn `driver`, and to leave alone one they do not know. This
  ships in a release before step 6.
- **5. ACP's lines,** pure and fuzzed, with limits as Claude's, and a fake agent for e2e. About
  1,500 to 2,500 lines.
- **6. opencode sessions,** behind a setting: start, trust, turns, permissions, interrupt, the
  bridge, and section 10. About 3,400 lines, in the parts below.
- **7. Resume, load, restart.** About 1,000 lines, in this order (the author, 2026-12-25):
  - **7.1.** `session-resume`, in the session's own buffer;
  - **7.2.** the earlier turns, by `session/load`, where the buffer has none;
  - **7.3.** `oso-restart` waits for the turns, ends the process, and the new oso resumes it;
  - **7.4.** the session host. Pipes are not carried without one, unlike what section 8 allows.
- **8. Models, agents, questions, steering.**
- **9. The tools' `driver`,** briefs, reports and wakes.

Steps 1 to 3 are worth having alone: they put Claude's format, which also changes, behind one door.

## Step 6, in parts (the author, 2026-12-24)

Each part is a pull request. The numbers name them; the order is below.

- **6.1.** The door takes a driver with state: one line may give several events and lines to write.
- **6.2.** The bridge's place among the processes is the driver's to say.
- **6.3.** The plugin's text, and where oso writes it.
- **6.4.** The plugin's connection, and its proof.
- **6.5.** Finding opencode, its line, its environment and the settings.
- **6.6.** Start, first turn and end.
- **6.7.** Permission requests.
- **6.8.** Interrupts, and the turns opencode starts itself.
- **6.9.** What it lacks, its names on screen, the documentation, and the setting for everyone.

**The order:** 6.2, 6.5 and 6.1 first, then 6.3 and 6.4, then 6.6, then 6.7 and 6.8 in either order,
then 6.9.

What holds for the whole step:

- **Only dev builds start an opencode session until 6.9,** so no release has one that cannot ask.
- **Step 4 is in a release before 6.6 is merged,** as 6.6 is the first to write `driver` and
  `conversation` to the record.
- **`C-u` before the start command asks for the driver first,** when opencode is set up, then for
  the directory and the name.
- **`oso-restart` ends the opencode sessions,** and its question names them. *Until step 7.3, which
  resumes them and asks nothing for them (as built, below).*
- **An interrupt that opencode does not heed** is said, and oso offers to stop the session. There is
  no second way to interrupt before step 7 can resume.
- **Every request goes to the person.** The stand-in rules of ADR 0186 answer none of opencode's.
- **With `opencode_permissions = "own"`** the footer says "opencode's own permissions".
- **Of ACP's own events,** only a retry and a child's start and end become common. The rest wait for
  step 8.
- **On Linux it does not start** until the probe has run there.

## As built, step 2b (2026-12-23)

Text and thinking are common events, in `sessions/driver/event.rs`.

- **One line stays one event.** A Claude `assistant` line holds text, thinking and calls under one
  id, so it is one `Message` with a list of blocks. Section 2's `Text` and `Thinking` are blocks of
  it, or parts of a `Partial` while it streams. This was the author's choice (the author,
  2026-12-23). A later split into an event each, if wanted, is a change of its own.
- **`wire::Event` is still what Claude's reader gives,** with the common types in its `Message` and
  `Partial`. Steps 2c to 2e move the other families to `event.rs` in the same way.
- **Until 2c** a tool call is a block of the message, and `event.rs` imports `wire::tools::ToolInput`
  for its input: the one type it takes from a driver. 2c removes that import.
- **Until 2e** (`Usage`) the message holds its `model` and its token count.
- A block's index and a message's id are required. ACP gives no index, and may give no id, so its
  reader, which keeps state, is to number the blocks itself (a proposal for step 6, not tried).

## Tool calls, as amended (the author, 2026-12-23)

- **`todo` is a kind:** a call that reads or writes the agent's to-do list. A skill's call stays
  `other`, and its word comes from its name.
- **The orchestrator's rules stay on exact tool names** in step 2c. `[spaces] orchestrator-answers`
  means what it meant: a name of Claude's is that one tool. Kinds come later, as new words in the
  setting beside the names, and no name comes to mean a kind. Nothing in step 2c lets a call run
  unasked that asked before.

## As built, step 2c (2026-12-23)

A tool call, what its input works on and its result are common types, in
`sessions/driver/event/call.rs`, and the pictures messages bring in `event/images.rs`. `event.rs`
takes no type from a driver any more.

- **Still one event a line,** as in step 2b. Section 2's `ToolStarted` is a block that starts to
  stream, or a call's block in a whole `Message`; `ToolEnded` is a result in the person's line's
  event, or a `Refused` for a call that never ran. `ToolChanged` is the rest of a call's streamed
  input; its progress comes with `Child`, in step 2e.
- **A call's kind comes from its name alone,** given once by Claude's driver, so a call that still
  streams has it. Rows, badges, words and the to-do list read it, or a field of the input.
- **Fetch is the web,** searching it too: `WebSearch` looks as `WebFetch` does, and shares no row.
  Search is files alone.
- **The name is still read** for which calls share a row, as `Grep` and `Glob` do not share one, for
  the words of `Write`, `Grep`, `Glob` and `Skill`, and for a finished turn's counts.
- **A search's pattern is taken to name paths** unless the driver says that it matches text, so a
  search that may lead out of the session's directory keeps a row of its own.
- **`channel` is a name's claim,** as any server can be called `oso`. Nothing reads it yet, and
  nothing is allowed by it.
- **Requests go by names** until step 2d, and the orchestrator's rules as said above.

## As built, step 2d (2026-12-23)

What the agent asks the person is of common types, in `sessions/driver/event/ask.rs`.

- **One event, `Asked`** (the author, 2026-12-23). Section 2's `Question` and `PlanReady` are not
  events of their own: a request is about a call, questions or a plan (`About`), as Claude asks all
  three with one line and one answer path serves them.
- **The driver says once what a request is about,** as it reads the line: a call's kind and the parts
  its block shows, the questions or why they are not asked, or the plan. The request's block, its
  card, its session's state and oso's words read that.
- **Questions and plans are the person's by their kind,** which is one name of Claude's each, and may
  be asked though Claude Code marks them as needing the person.
- **The orchestrator's rules stay on exact names.** Kinds are no words of `[spaces]
  orchestrator-answers` yet; they come in a change of their own, or with opencode (the author,
  2026-12-23). The rules also judge by the name themselves that questions and plans are the person's,
  and that a name starting with `mcp__` is never allowed. Nothing is allowed by a kind.
- **The name is still read** where a request must be its call's, for the names a title says well
  enough, for what an `allow` carries, and in the agent log.
- **The input stays JSON,** as an `allow` gives it back whole. What is common hands it back, shows or
  lists it, and decides nothing by it, but in two checks: the orchestrator's rules, which look for
  secrets, paths and denied commands in it, and the comparison of a request with its call. They read
  Claude's fields. Moving them into the driver is a later step of its own.

## As built, step 2e (2026-12-23)

Claude's reader gives the common `Event` of `sessions/driver/event.rs`, and the rows and the state
read that. This ends step 2.

- **No `TurnStarted`** (the author, 2026-12-23). Claude's stream has no line for it, so the state is
  worked out from the person's message and what the agent says that it is at, as before. The event
  comes with opencode, in step 6.
- **`TurnEnded` says how,** once, as the driver reads the line: done, interrupted or failed, and why.
- **`PersonMessage` is `User`,** and never says that a message is the person's. Its `Incoming` says how
  the message came, which `native::remote` alone judges; the rows make it the person's only when oso
  sent its text (ADR 0181, ADR 0200). What the line claims of its origin stays outside `Incoming`.
- **`Usage` is no event:** a message holds the model and the tokens it took, as one line is one event.
  Claude gives none for a message no model wrote. A driver whose backend says it in a line of its own
  gives an event for it, from step 6 on.
- **`Child` is what a subagent does now.** That one ended is still its call's result. How many tasks
  run in the background is `Background`.
- **`Claude` holds what only Claude says:** rate limits, suggestions, Remote Control's connection, where
  a message is in the CLI's queue, the control protocol's answers and a side question's progress.
- **Some of Claude's stands beside what is common,** as a line is one event: what else `system/init`
  says, a message's origin, and the command whose turn ended. Requests are still of Claude's type,
  until step 3 writes their answers through the driver.
- **A guard test holds the door** (the author, 2026-12-23): `crates/oso/tests/architecture` lists the
  files outside the driver that may name `sessions::driver::claude`, 43 today, tests aside. The list
  only shrinks, down to `event.rs`, whose `Claude` names it. The guard sees names, not a type that
  comes on through a file that may name it.

## As built, step 3 (2026-12-24)

A session's stream reads and writes through its driver, and a command asks the driver whether it can.

- **The door is `sessions/driver.rs`:** `Driver`, an `enum` with a `match` in each function, and no
  trait. It reads a line, knows again a line oso wrote, and makes each line the stream writes. A side
  question's line is still made by `native::side`, and `usage_probe` writes its own.
- **Every line written was held byte for byte first,** by snapshots that the steps after did not edit.
- **An answer is a common decision,** `event::ask::Reply`: allow, with the call's input whole and what
  the person gave it; deny, with why; or refuse, for a request oso answers none of. The driver makes
  the line. An allow that would carry what oso does not send is a denial.
- **What oso asks of an agent** is `sessions/driver/request.rs`'s, the same for every driver.
- **The features are `sessions/driver/features.rs`'s:** section 3's list, and one function that says why
  a command is refused. Its words are the author's (2026-12-23), and a made-up driver that can do
  nothing tests them. Claude has them all, so nothing on screen changes.
- **Five commands ask it today:** a side question, Remote Control, taking a suggestion, copying a
  session and switching it to a terminal. `*usage*` asks only a session that can answer. Steering, plan
  approval and messages from other sessions have no command that could refuse.
- **A deny in the person's words** is a fact of its own in the list and refuses nothing. What the
  request's line says of it comes with step 6, which sends the words.
- **The guard has a rule for the door** (2026-12-23): `sessions/driver.rs` alone, outside the driver's
  own files and tests, may name `sessions::driver::claude` without being listed. The list went from 43
  files to 28 in this step, and still only shrinks.
- **Not in this step:** the JSON that `native::stand_in` and the check of a call against its request
  still read, and kinds of tools as words of `[spaces] orchestrator-answers`. Each was put off to a
  change of its own (the author, 2026-12-23).

## As built, step 4 (2026-12-24)

Built in parts. The choices are the author's (the author, 2026-12-23).

**The record.**

- **A line whose `driver` this oso does not know is no session here.** It is not listed, resumed,
  archived or migrated. Its text is kept, and each write of the record puts it back byte for byte,
  with every key it holds, `conversation` among them.
- **What counts as not known:** any `driver` but `claude`, whatever its type. None, or `null`, is
  Claude's. The line needs a session's id; nothing else of it is judged. So oso writes back text it
  has not checked, and shows none of it but the driver's name. One with no such id is dropped, as
  other bad lines are.
- **Claude's sessions are written with no `driver`,** so their lines are as they were.
- **It counts among the record's 256 sessions and 256 KiB,** by when it last changed. Past those, the
  lines that changed longest ago go, whoever's they are.
- **oso says so once as it starts:** "2 sessions left alone: this oso does not know their drivers
  (opencode)". Archived ones are not counted. A name is said only if it is a short word of
  lower-case letters, digits and dashes, and at most three are.
- **An oso from before this step** takes such a line for a stopped session of Claude's, and drops
  `driver` with its next write. Only the order of the releases guards against that, as section 8
  says.
- **A space whose orchestrator has a driver not known** shows none. Starting one there replaces it.
- **`conversation`** is written from step 6 on.

**The hosts.**

- **The blob's session may name a `driver`,** judged as the record's is. This oso writes none, so its
  blobs are as they were.
- **A host of a session the record leaves alone is not attached,** as one whose session the record
  lacks. Its row in `*Session Hosts*` says that its driver is not known here, `a` refuses for that
  reason, and `k` stops it, after its question. oso ends no such host by itself.
- **A host whose blob names a driver not known, though the record has its session as Claude's,** as
  after an oso from before this step rewrote the line, is let go once its hello is read. Nothing it
  replays is read or acked, its end neither. The stopped session's row says why.
- **Its orphan timeout** of 30 minutes then starts again, as at any attach. A look leaves it running,
  so a host of a session the record leaves alone keeps its first one.

**The restart.**

- **The new oso says which drivers it knows:** `native_drivers`, a list of names, in `oso-restart`'s
  hello and in `oso dev`'s `version`. Today it is `["claude"]`. A new oso that says none knows only
  Claude's. The oso going does not read it yet, as it has only Claude's sessions. What it does with
  a session the new one does not know is step 6's to settle.
- **An entry of `native_resumes` or `native_carried` may name a `driver`,** judged as the record's is.
  This oso writes none, so its states are as they were, at version 6.
- **A session to resume whose driver is not known** is not resumed. The record's line stays as it is.
- **A session carried running whose driver is not known refuses the state,** before anything changes.
  Over `oso-restart` the new oso closes, and the one going keeps every session and says why. Taking
  the state and leaving that session out would end its process, as nothing could read it. This is
  only for an oso going that did not read `native_drivers`.
- **A draft of such a session** comes back in `*draft: NAME*`, as one whose session did not come back.

**The worktree.**

- **A worktree that holds a session of a driver not known is not removed:** "this oso does not know the
  driver of a session in it (opencode)". It is a part of `worktree-remove`'s check 4 (ADR 0121), so
  it holds for the person's removal, an agent's `worktree_remove` and `space-finish`, and the lists
  say it. This oso cannot tell whether such a session runs, nor archive its line.
- **Which sessions:** those of the record that are not archived, by the line's `directory`, as it was
  at start, and those whose host's blob named such a driver. A line with no absolute `directory`
  holds no worktree.
- **To remove it all the same,** the person archives the session in an oso that knows its driver, or
  uses git.

## As built, step 5 (2026-12-24)

ACP's lines are read and written in `sessions/driver/acp`, opencode's extensions and the reader that
gives the common events in `sessions/driver/opencode`. Nothing in the app uses them yet: `Driver` has
only Claude, and step 6 joins the two.

- **The reader gives, in order, common events and what is opencode's own** (the author, 2026-12-24):
  `Told::Event` or `Told::Own`. Options, commands, a title, how full the context is, a retry and the
  handshake's answers are `Own`, as `event.rs` did not change. Step 6 picks what of it is shown.
- **A block is numbered by the reader,** and ends when something else comes, as ACP says no block's
  end. A call is given as it starts, then with its input once it runs, ends or asks, then with its
  result, each once.
- **A call's kind** (the author, 2026-12-24) comes from its name for `shell`, `subagent` and
  `oso_*`, and otherwise from ACP's own kind, a hint of the agent's. This bends section 2, by which
  the kind is oso's and an unknown name is `other`: a tool that oso does not know may say that it
  reads. It is for rows, their words and what a request's block says, and nothing is allowed by it.
  If kinds ever become words of `[spaces] orchestrator-answers`, that step must go by names again
  (the author, 2026-12-24).
- **A permission request is a common `Asked` only when it says itself, readably and whole, what
  would run.** One that leaves out the call's input, which ACP lets it, is an `Own::Ask`, for step 6
  to show with no allow (the author, 2026-12-24). It is not denied at once. The same holds for one
  whose input is too long or is no object, whose tool's name cannot be shown, or that does not say
  readably whose it is.
- **Until step 6 shows such a request, nothing can allow it.** The reader keeps the connection to
  itself, and its `allow` gives no line for one. It stays open, and opencode waits, until it is
  refused, opencode withdraws it, or a cancel of the turn answers it as cancelled. No session of
  oso's runs on opencode before step 6, so none can wait so yet.
- **Interrupted is only what oso cancelled** (the author, 2026-12-24). opencode also answers
  `cancelled` when a permission was refused. That turn is `Done`, with its denials counted, so its
  end wakes the orchestrator. **For step 6:** where oso sends the person's words after a deny
  (section 3), the wake should be held, as the session goes on.
- **A subagent's text and calls** have its session's id as their parent (the author, 2026-12-24).
  ACP does not say which call started it, and oso does not guess by titles. The subagents that run
  are counted in `Background`.
- **Questions** are an `Own::Form` (the author, 2026-12-24). Step 8 maps them, and until then step 6
  declines each form.
- **The pictures of a subagent's calls are not kept,** only named in the row: their calls' ids hold
  a `:`, which no file name of oso's does.
- **The fake agent** is a Rust program of the tests, which answers from a script.
- **Still open, for step 6:** the orchestrator's rules know tools by Claude's names, and a tool of
  opencode's could have one of them. A request of opencode's must not be judged by those names.

## As built, the two items left from step 2d (2026-12-23)

- **The driver reads, the common side judges** (the author, 2026-12-23). A request carries what its call
  acts on (`Acts`): the command it runs, every place it names, and what it works on, read as the
  stream's own calls are. The orchestrator's rules judge that, and the comparison of a request with
  its call compares it. Neither knows a field of Claude's any more. The rules look in the JSON only
  for a secret, in every string and key, and to list it.
- **Kinds are words of `[spaces] orchestrator-answers`** (the author, 2026-12-23): `kind:read`,
  `kind:search`, `kind:edit`, `kind:run` and `kind:fetch`, beside the names. A name is still that one
  tool, and so is a bare word such as `edit`. No name may hold a `:`, so no list that was taken before
  means anything new, and an oso from before refuses a list with a kind.
- **No other kind has a word.** Questions and plans are the person's, `channel` and `other` say nothing
  that can be trusted, and an `agent`'s or a `todo` call names nothing to judge. A name that starts with
  `mcp__` is refused whatever its kind.
- **A call allowed by its kind alone must say where it acts** (the author, 2026-12-23): a path to read,
  search or edit, or the command to run. A listed name is judged as before.
- **A test holds which of Claude's tools each word allows,** as a tool that joins a kind widens what the
  person allowed.
- **The words go by names,** as step 5 asks. Claude's kinds come from its tools' names. opencode's may be
  only the agent's hint, so its driver gives no `Acts`, and a request without them is the person's,
  whatever is listed. **For step 6:** it may give them only where it knows the tool by its name.

## As built, step 6.2 (2026-12-24)

A driver says where its bridge stands, and the claim is judged there. Only Claude's exists, so
nothing changes for any session yet.

- **`Driver::bridge` gives the place:** the parent, or exactly the parent's parent.
- **The rules are one set.** For a driver one process deeper, `bridge::seen_from` puts the parent's
  parent where `bridge::admit` looks for the parent. The slot's binding, the tie of a native session's
  two slots and a carried session's start then hold of the session's own process, as they do for
  Claude.
- **The process between** must be named with its start, and must still be the bridge's parent once its
  own parent was read. Else the claim is refused.
- **It is read with every claim,** Claude's too, off the UI thread: only the UI thread knows which
  driver the session has, and it does not wait for the system.
- **A command the agent runs can stand where the bridge does,** as when its shell replaces itself with
  `oso mcp`. That is so for Claude too. The bridge claims its slots first, as MCP's `initialize`
  comes, and they stay its own.

## As built, step 6.5 (2026-12-24)

oso can find opencode and make its line, its environment and its configuration. Nothing starts it
yet: 6.6 does.

- **The settings** are `[sessions] driver` (`"claude"` or `"opencode"`), `opencode` (an absolute path)
  and `opencode_permissions` (`"ask"` or `"own"`). A wrong value is said, and Claude, or `"ask"`,
  holds. **Only a dev build reads them until 6.9;** to a release they are unknown keys (the author,
  2026-12-24).
- **`opencode` is found as `claude` is,** by the same script: not in the session's directory or its
  project.
- **The line** is `opencode acp`. Its environment is a native session's, with
  `OPENCODE_CONFIG_CONTENT` and `OPENCODE_DISABLE_AUTOUPDATE`, and without `CLAUDE_CONFIG_DIR` unless
  `[sessions] env` names it. oso's two values hold even when `[sessions] env` names them.
- **npm's launcher is not refused here.** Version managers start programs by scripts too, so the file
  does not tell. 6.4 sees it by the plugin's depth (the author, 2026-12-24).
- **Reading `.env` is asked by the hook alone,** as the policies allow every read. A project that
  comes to deny plugins while a session runs has that too in section 5's first gap (the author,
  2026-12-24).

## As built, step 6.3 (2026-12-24)

oso holds the plugin's text and can write it. Nothing loads it yet: 6.6 does.

- **The file** is `opencode-plugin/NAME/index.js` in oso's state directory; NAME is the first 16 digits of
  the text's SHA-256. Each start looks at it first. Right already, it is not written, as opencode loads
  a plugin again when its file's time changes. Else it is written whole and renamed over. A place that
  another user can change refuses the start.
- **Old directories stay.** Each holds one small file, and a session that runs may use it.
- **The memory of the turns that began** is on `globalThis`, and a turn's end is learned by
  `session.wait`. When the end was not heard, the plugin says that the turn is over, but not how. The
  same turn may be ended twice.
- **Measured with opencode 2.6.7 and this text (2026-12-24):** in 240 starts the plugin's word came
  before `session/new`'s answer, and no command ran unasked; nor did one of 4,000 over 30 reloads,
  with the policies beside the hook. In 250 turns over 25 reloads no start and no end was lost. The
  memory outlives a reload, and `session.wait` answers once the turn is over. A search's path and
  filter reach the hook. A new time of the plugin's file loads it again, even with the same bytes.

## As built, step 6.4 (2026-12-24)

oso takes the plugin's connection and holds what it says. No session waits for a plugin yet: 6.6 has them.

- **Told apart by the first line.** A bridge's is a request and has a `method`. The plugin's has `oso` and
  none. On the agent channel it is a bad request, as before.
- **The proof** is that the peer's parent is the process oso started for the session, which oso has not
  reaped. The first process proved is bound by its id and its start. It may connect again, and another one
  is refused. Where the parent's parent is that process and no plugin came yet, oso may have
  started a launcher, and says so. A command of the agent's shell is as deep, and is refused too.
- **It proves the process, not who speaks in it.** A project's own plugin runs in the same one and can say
  the same lines, so none of them gives a permission.
- **The word stands while the connection of the newest first line is open.** In a reload the close and the
  new line come within 1 ms, on two threads, in either order. An older connection's close changes nothing.
- **Only the newest connection is listened to.** Each one reports every turn of the process, and a first
  line names all that run: a turn it does not name is over. An older one may still say how.
- opencode loads the plugin once for each directory it works in, and this step did not tell them apart.
  Section 10 has the rule since.
- **Bounds:** 1,024 turns at once, 8 connections of one plugin, and the socket's own limits on a first line.
  What oso says goes through a thread of its own, so a plugin that does not read holds nobody up.

## As built, step 6.1 (2026-12-25)

A stream reads and writes through a value that may remember something between lines, a `Talk`. Built
after 6.2 to 6.5, as 6.6 is the first to need it. No session has opencode's yet.

- **Claude's remembers nothing** and gives the lines it gave before, byte for byte. opencode's is one reader,
  shared by the thread that reads and those that send.
- **Its lock covers what is remembered, and nothing else.** A line is parsed before the lock is taken, and
  nothing is written or sent while it is held. So the UI thread never waits for a long line.
- **What the driver answers by itself** goes to the writer's queue, in a place of its own of 64, counted
  until it is written. When it is full, the agent does not read. A request with no answer would leave it
  waiting without a word, so oso ends the process as a stop does.
- **A panic while the reader is changed** may leave a request open that was answered. It is not used
  again: the stream ends at the next line or send.
- Both ends have a reason of their own, which 6.6 shows the person.
- **A message is made once it has a place in the queue,** as the reader remembers it as sent. opencode takes
  none before its conversation is known, nor while it still answers the last one.
- **An allow that opencode cannot be given as it was asked is a refusal,** never an allow of something else.
- What is kept for `oso-restart` and the session host stay Claude's until step 7.

## As built, step 6.6 (2026-12-25)

A session starts on opencode, takes its first message, ends a turn and is stopped. Only a dev build has
the setting, and no release starts one before 6.9.

- **No message goes unless the session is open and the plugin's word stands,** at any time and not only at
  the start. The reader itself holds the first one. What the person sends before is queued, as to a session
  that starts, and so is what they send while the word is away.
- **The sessions' socket listens before the process starts.** Without it there is no start, as nothing could
  ask. A plugin that connects before oso knows its session's process is kept for 2 s and judged then.
- **Once the word is gone, or the start is over its time,** oso ends the session and its transcript says why.
  `Stream::failed`'s two reasons are said there too.
- **A stop** is `Stream::stop_turn`: no message goes from then on; the cancel; the input stays open until the
  prompt's answer, at most 1 s; then the end as for `claude`. With no prompt open the end comes at once.
- **oso's own exit cancels a turn first** (the author, 2026-12-25), only on opencode and only where a prompt waits
  for its answer: a shell command it runs may live on for seconds otherwise. Each such session is sent
  `session/cancel`, then oso waits for the answers to their prompts, at most 1 s for all together, and then kills
  each process group as at every exit, answered or not. A session that ended meanwhile is not waited for.
  Claude's sessions end as before.
- **It starts on macOS alone.** On Linux and Windows the start is refused with that reason, by the app and
  once more just before the process, as nothing was measured there.
- **An interrupt is the cancel** (a part of 6.8, as Claude's way would end the process and resume it). It is
  sent once more after 1 s and given up 5 s later. No signal follows, as one would end the process.
- **The end of oso's own turn is the answer to its prompt.** The turns opencode starts are 6.8's.
- **`C-u` asks what to run on first,** where `[sessions]` names opencode as the driver or gives its program.
  The one in force is first in the list.
- **What the person starts by a key runs on the driver in force.** What a session, a space or a worktree
  starts stays on Claude Code.
- **It starts natively or not at all,** at the root of a trusted project and outside a space's directory: in a
  terminal oso would have no rules for it.
- **The record** has `driver` and `conversation`, written as soon as the session is open. Claude's lines are
  as before, with neither. A resume of a stopped session on opencode was refused in words until step 7.1.
- **`oso-restart` asks whenever a session given a message runs on opencode,** idle or not, as it ends.
  It waits for its turn, and stays when one that was not asked about runs by then. *Until step 7.3.*
- **oso does not hand opencode a command by itself.** opencode trims a message and then runs one that starts with
  `/` and a command's or a skill's name, so the space that is Claude Code's escape does nothing there. Text that
  oso composed and that would make the draft such a message is not put in, nor sent as a question, and oso says
  why. One function per driver answers this. The draft is judged as the text goes in: what the person then makes
  of it and sends is theirs, a command too.
- **A place outside the session's directory** goes to opencode as `file /PATH:LINES`, so that it is no command.
- **What only Claude's lines can do has a type of its own,** `Lines`, which no opencode is in. So no line of
  opencode's is kept for a host or taken over running, by the compiler and not by a check.
- **Until 6.7, every permission request is refused:** oso cannot yet match one to its call. One that does not
  say all of what would run stays open, and a row says that interrupting the turn refuses it. A form is
  declined, and a row says so.
- **Not shown:** the session's title, opencode's slash commands and its options.

## As built, step 6.7 (2026-12-25)

opencode's permission requests are asked, allowed and denied as Claude's are.

- **What may be allowed is what the request itself gives whole.** One that names its call but leaves its
  input out, or gives one over the limit or that is no object, is shown with that reason and can only be
  denied. The reader writes no allow for it, whatever the app says. One that cannot be shown at all stays
  open, as in 6.6.
- **The call's row is compared by the driver,** the inputs whole, as opencode's tools have no parts that oso
  knows. Where the row shows another input than the request gives, the request is denied unasked.
- **A subagent's request says its task,** by the title that opencode gives with it, cut and shown as text.
- **A denial's words** are queued first and the request rejected then, as its turn may end at once. They go
  whole, before what is queued, and the row says that they were sent only if the queue took them. With words
  that would begin as a command, "No: " goes before them.
- **Words for a request that went meanwhile,** or that the queue does not take, go to the kill ring, and oso
  says so. This holds for Claude's sessions too.
- **A request opencode withdraws,** as it does with a message's others after a denial, leaves its row saying
  that opencode stopped waiting.
- **With `opencode_permissions = "own"`** the footer's words are in the alarm colour, with no key after them, as
  no key changes it.
- **A form is still declined,** until step 8.

## As built, step 6.8 (2026-12-25)

The turns that opencode starts itself show as turns, and an interrupt reaches the one that runs. The rules are
`driver/opencode/turns.rs`, without a clock or a socket; section 10 says where they come from.

- **A turn is opencode's own** if it begins while no prompt of oso's waits for its answer, or still runs 1 s
  after that answer. It is over 100 ms after the later of the plugin's word and the stream's last line, as the
  two come on different ways.
- **An interrupt** is judged each time it is sent: the plugin's for a turn of opencode's own, else the cancel.
- **A prompt still with no answer 2 s after the plugin said that its turn is over** is freed with a cancel. How the
  turn ended is what the plugin said.
- **oso's exit stops the turns with no prompt of oso's too**: one that opencode started itself and a
  subagent's, which may outlive its parent's. A cancel or an interrupt of the parent does nothing to a subagent, as
  measured, so the plugin is told to interrupt each session that runs, but the one whose prompt is open. oso waits
  a fixed 100 ms, as it reads no word of their ends then; measured, a subagent's command is gone 30 to 40 ms after
  the interrupt, and up to 220 ms on a Mac held slow. This wait and the one for the answers run at once, so the
  exit takes at most 1 s for both. With no such turn nothing is told and nothing waits.
  The event loop has ended by then, so the plugin's lines are read on with nobody to take them: closing its
  connection at the first would lose that word.
- **`C-c C-k` interrupts the session's own turn alone**. While only a subagent works it says that no turn
  runs, though the session shows as working; `session-stop` ends all of it.
- **A session is done once nothing of its process works**. The end of its turn is held back from its
  state, as it is from an orchestrator's wake, while a subagent runs or may start the session's next turn, and is
  told once then, a failure as a failure.
- **Words sent after a denial go on with its turn:** the end is told once they were answered, too. Not where they
  wait for the person, as after an interrupt: the session is done until the person lets them go.

## As built, step 6.9 (2026-12-25)

- **A picture goes to opencode as its path in the message's words** (the author, 2026-12-25): `image /PATH`, with
  no `@`, as opencode expands none, and after a word, so that no message starts with `/`. oso says as it is put in
  that only the path is in the message. The file is oso's own copy, its place, rights and time unchanged (ADR 0142).
  - One over 20 MiB, measured on the kept file, is refused and its file removed (the author): opencode opens none, and
    says so only after the person allowed the read.
  - Measured with 2.6.7: its `read` tool gives the model the picture itself. It asks at each read, as the file is
    outside the project, and an allow is for that one read, never for the file or its directory. How a provider
    whose model takes no pictures answers is not known.
- **A worktree the person makes by a key runs on the driver in force** (the author, 2026-12-25). One made from a
  session does too since step 9.2, and one that an agent makes runs on what its call names. The driver is chosen as the brief is sent, and
  what would keep its session from starting is said then, before the worktree is made.
- **`C-c C-k` stops the subagents when only they work** (the author, 2026-12-25), each by the plugin's interrupt. With a
  turn of the session's own it is that turn's alone, as before, so the next one stops them. Measured, opencode
  then starts a turn of its own about each, which `C-c C-k` interrupts as any. The queue does not pause for it.

## As built, step 7.1 (2026-12-25)

`session-resume` goes on with a stopped session on opencode, in its own buffer and directory.

- **It is a start as any:** what gates a session is judged then, the permissions in force then hold, and no message goes
  before the session is open and the plugin's word stands. It has opencode's own tools only if it had them.
- **It opens its own conversation or none,** by `session/resume`. An answer that names another is refused.
- **oso sends nothing** (the author, 2026-12-25). opencode goes on with nothing by itself: in 18 cut turns nothing ran in the 18 s
  after the resume. The row says that the last turn was cut off, if it was.
- **A subagent that was cut off is lost,** and the agent goes on expecting its result. Where oso saw one at work the row says so
  to the person, and oso puts no words into their message (the author). A new oso does not know of either.
- **A conversation that moved to another directory is not resumed.** opencode refuses it in the first one and names the
  other, which the transcript then shows; oso does not follow, as trust was given for the first.
- **Only the person resumes one,** until step 9.3. An agent's `session_resume` refuses it, as what an agent starts stays on Claude Code.
- **Not in a space's own directory,** whose rules are for Claude Code's line, and on macOS alone, as every start.
- **Claude Code's registry of live sessions is not asked,** as it knows none of opencode's. opencode refuses no second
  process on one conversation, so one open in its own program is not seen.
- Until 7.2 a new oso shows none of the earlier turns, and the row says so.

## As built, step 7.2 (2026-12-25)

Where the buffer holds none of the conversation, as in a new oso, `session-resume` opens it by `session/load`, and opencode
sends its earlier turns again. Where it holds some, it stays `session/resume`, so none is shown twice.

- **They are drawn as Claude Code's are:** by the same rows, folded and in slices, after a note that says where they
  are from and before "Resumed.".
- **None of them is an event of the session's.** The reader keeps them until the load is answered and gives them at once,
  before the session is ready, so no state, notification, count of turns or wake comes of them.
- **Limits hold while they come:** 8 MiB of text, 4,000 messages and results, and 64 MiB of pictures. The newest are kept,
  from a message of the person's on, and the note counts the person's messages left out.
- **A load that fails** ends the start with opencode's words, and shows none of what came. So does an answer that names
  another conversation.
- **A request that comes before the answer is refused,** as nothing runs yet. None was seen.
- **Missing against the live rows:** the steps of subagents, times, and how long a turn took. A denied call shows as a failed one.
- **A stopped session only looked at shows none,** as reading them starts opencode.
- **An agent's `session_resume` of a session on opencode stays refused until step 9,** and is asked again then (the author,
  2026-12-25).

## As amended after step 7.2 (2026-12-25)

- **"Resumed." comes once a resume succeeded** (the author, 2026-12-25): on opencode when the session takes messages, after
  the earlier turns of a load. One that fails says only why. Claude Code's sessions had the same fault, and theirs comes once
  the process started (ADR 0165, part 2b).
- **The composer of a session on opencode says `Write to opencode`** (the author, 2026-12-25).

## As built, step 7.3 (2026-12-26)

`oso-restart` ends each session on opencode that was given a message, and the new oso resumes it.

- **It asks nothing for them** (the author, 2026-12-25), a restart that an agent asks for included: that goes by
  the rules for Claude Code's sessions ([ADR 0230](0230-agents-restart-oso-after-an-install.md)).
- **It waits until no turn of theirs runs,** a subagent's and one that opencode started itself included, also one
  that starts while it waits.
- **While they end, the echo area names them** (the author, 2026-12-25): "Restarting: \*claude: a\* ends and
  resumes in the new oso…". It names at most three, fewer where the line has no room, and counts the rest.
- **The new oso resumes them** once the one before has gone, as `session-resume` does (steps 7.1 and 7.2): under the
  trust and the permissions in force then, with their earlier turns above "Resumed after oso-restart.". Nothing is
  sent. A state that an older oso wrote names them too, and they resume as well (the author, 2026-12-25).
- **No second process for one conversation.** The restart goes on only once each process it ended has gone. If one
  has not within 10 s, the restart stays here: what ended resumes here, and the one still ending does not. Its
  row says that `session-resume` resumes it, which is refused while the process runs.
- **A restart that starts twice** (ADR 0312, "The hosts looked at before a restart, as amended") keeps what its first
  start ended, for the new oso, or for this one if the restart is cancelled between the two.
- **None is carried running.** One given its first message while the others end keeps the restart here.
- **A crash of oso still ends them,** until step 7.4. *Since then this section holds only for a session with no host.*

## As built, step 7.4, taking over (2026-12-26)

An oso takes over a session on opencode whose host runs on, as it takes over one of Claude Code's (ADR 0312), after a
crash and after `oso-restart`. "A session starts in its host" below says which have one.

- **The reader is made again from the host's log.** No line is sent to opencode for it.
- **The new oso listens at the name of the one before,** `PID-session.sock`, as the plugin knows only that path. It
  takes the name only when no process with that number runs. If one does (after `oso-restart` it is waited for up to
  2 s), the opencode is ended and the session resumes, as step 7.3 has it (the author, 2026-12-26). The name is kept
  as long as a session that knows it runs here, and the host says it to the next oso.
- **Nothing is sent until the plugin is back,** as in a start. What the person sends waits in the queue. If the plugin
  is not back within 120 s, oso ends the session and says why.
- **While it is being taken over, its process is the one that the look proved,** by its ID and its start, until its stream
  is here (the author, 2026-12-27). Before, the earlier turns were sometimes not read: "Earlier messages are not shown: oso
  cannot tell which opencode this session runs."
- **The plugin's process must be a child of that process,** which is known by its start too, as for the session's bridge
  (the author, 2026-12-27). Its connection waits until the session's stream is here.
- **The plugin's first line says what runs.** A turn that opencode started itself and that it does not name is over;
  a prompt whose turn is over and that has no answer is cancelled.
- **An end told before is not told again.** A prompt's end is known by the number of its request. The end of a turn that
  opencode started itself has no line in the log: it is told by the oso that is there when the plugin says it.
- **An opencode that was still starting is ended,** and the session resumes. If opencode never opened it, there is
  nothing to resume, and its row says so.
  "Stopped. opencode never opened its conversation." then stands where "opencode keeps its conversation" does, only if the
  host's log shows it: no answer to `session/new` came but "not ready yet", and the record names no conversation.
- **No second process for one conversation.** An opencode that is told to end is waited for, all of them together for
  at most 6 s. The other sessions are taken over first and do not wait. If one still runs then, its session stays
  stopped and a row says so. `session-resume` is refused as long as that process runs.
- **The first message is in the host's memory until it goes:** the brief a session is started with, not what is typed
  into the composer meanwhile. That waits in oso's own queue, as in a session on Claude Code: a crash loses it, and
  `oso-restart` is refused while the queue holds one. The first message is never in a file, a log or a report, and goes with the
  host. The next oso reads the log first: a message that is in it went, and is not offered. Otherwise it waits first in the
  queue, and only the person sends it. One with no room in the host's 64 KiB is not kept, and a row says so.
- **Turns from before the log** are read by a second opencode: "The earlier turns" below.

### A session starts in its host

- **Each session on opencode starts through a host** where Claude Code's do: on macOS, unless `[sessions] host = false`.
- **If the host fails,** a new session starts without one, as Claude Code's does. A resume does not start: what the host
  started may still run in that conversation. The row says so, and the person resumes it again.
- **`oso-restart` leaves a hosted one running,** its turn and its open requests too, and names it no more among those that
  end. It still waits while one starts, so the brief goes first. One with no host ends and resumes as in step 7.3.
- **Where oso ends an opencode that it cannot take over,** the resume's row says "Resumed in a new opencode: the one before
  could not be taken over.", after a crash and after a restart alike.
- **The conversation it resumes** is the record's, or, where the record names none, the one the host's log names: the record
  is written a moment after opencode opened it, and the oso before may have crashed first.

### The earlier turns

The host's log holds the turn under way or the last one. The turns before it are read by a second opencode that runs for
this alone (the author, 2026-12-26). The one at work is not asked: a `session/load` there cut off its subagents (measured
with 2.6.7). The points below are the implementation's.

- **One process works in the conversation, still.** The second one gets `initialize` and `session/load`, never a message, and
  ends with the reading. It has no plugin, MCP server or model, opencode's configuration in it is oso's alone, and
  whatever it asks is refused. Both names of the switch for the project's configuration are set (section 6). A login
  profile that exports one of these variables itself still outranks oso (section 4). It writes one row into opencode's
  database: when the project was last used.
- **It is the program that the one at work runs,** as the system names it, of the process proven by its ID and its start, and
  proven again once the name is read. So where `[sessions] opencode` names a wrapper, the wrapper is not run for the reading: the
  opencode that it started is (the author, 2026-12-29). Another version is not started, as it could change the database under
  the one at work: `--version` says it before, and the answer to `initialize` again.
- **It starts under a resume's trust,** judged anew for each reading and looked at before each of the two starts, and never in a
  space's directory. `acp` starts through the person's login shell, as each start does, and `--version` with no shell.
- **It ends** once it answered, or after 30 s: its input closes, its group gets `SIGTERM`, and 2 s later `SIGKILL`. One
  reading runs at a time, in all of oso, once the session's log was read again.
- **No turn shows twice.** What was loaded and the log meet at a message or a call that both have, by its id, and are cut at the
  person's message that began that turn. Where they do not meet, nothing loaded shows, and the row says so.
- **Nothing in view moves:** the turns come in above, at the buffer's start too.
- **If nothing was read,** the live rows stay, and a row above them says why. `g` (`native-session-read-earlier`) in the
  transcript reads again.
- **A buffer that already shows some of the conversation** is left as it is, and nothing is read.

Not measured: Linux, managed settings, and a login profile that changes where opencode keeps its data.

### A resume looks at the hosts first

Claude Code's registry refuses a resume of a conversation that runs elsewhere; opencode has no such registry. So a
resume on opencode asks the hosts, on its start thread:

- **A host that says it runs the session** holds the resume back, whichever oso has that host, while
  the process it names runs: it may say so for a moment after that process ended.
- **A host that takes the connection but does not say what it runs** may run it. If a live `claude` of the registry runs
  under it, it is passed over. Any other is asked again for 2 s, and then the resume is refused, with its process ID.
- **While oso itself looks for the hosts it left,** `session-resume` waits, and goes on once the look has ended. A
  resume that oso makes itself, after a restart or where it ended an opencode, does not wait for it: its start asks the
  hosts as above.

What remains:

- A socket that takes no connection is passed over, as another process may have a gone host's ID; the log names the
  process. A live host that takes no connection would be missed.
- One silent host that does not run Claude Code holds back every resume on opencode until it ends. oso does not stop a
  host that it could not prove, so the person may have to.

### A resume asks the host again

Built on 2027-01-02 (the author, 2027-01-02). Where oso crashed between writing that a session runs and writing which conversation it opened, only its
host's log names the conversation. The next oso reads that as it starts. If the host did not answer then, `session-resume` said for good that opencode never
opened the conversation, which was false, and never asked the host again.

- **`session-resume` asks the hosts first** where the record names no conversation, on a thread of its own. The echo area says `Asking NAME's host for its
  conversation…`, and nothing else waits for it.
- **If the session's host answers, it is attached,** as `a` in `*Session Hosts*` attaches it: the same opencode goes on, and no second one starts. If its
  opencode has ended, the session resumes in the conversation that the log names. One that was still starting is ended first, as above.
- **A host that does not say what it runs is asked again for 5 s,** and a look that began by then ends in its own time. One that answers later changes
  nothing until the next `session-resume`, which asks again.
- **Before anything starts, the hosts are asked as for every resume** ("A resume looks at the hosts first"). So while a host is silent, no second opencode starts.
- **`C-g` drops it.** The host is left as it was; one attached in that moment is let go, and its opencode runs on in it. Only an
  opencode that was still starting, and that the look ended by then, resumes all the same.
- **"opencode never opened it" is said only where the host's log shows it,** or of a session that this oso started itself. Else it says: `oso does not know its
  conversation: opencode may not have opened it, or its host does not answer`. Where the host is another oso's, it says that.
- **An agent's `session_resume`** asks no host again: it is refused with the same words.
- **A process that ended while no oso ran** leaves its conversation's name in the host's log too, and it is taken from there as oso starts.

Not taken: the host's process ID and start in the `sessions` file. It would settle both, for a new field that every write
of the file must keep right.

## As built, step 8.1 (2026-12-27)

The model, the effort and the slash commands of a session on opencode. Measured first with opencode 2.6.7 in a sandbox
and a stand-in for the model: a set is answered at once, also during a turn, and holds from the next request to the
model on, inside the running turn too. Not measured: a real provider's list, and Linux.

- **`/model X` and `/effort X` are oso's own there.** They are caught in the composer before the queue, as `/btw` is, sent
  as `session/set_config_option`, and never become a message. Only a value opencode listed is sent. A first message
  given with the start does not pass the composer: one that begins so goes to the model as words.
- **What is shown is what opencode said last.** The footer changes with its answer or its own update, never with the
  request. An effort of `default`, the model's own, is not named there. A model that lacks the level in force falls back
  to `default`, and oso says so.
- **One set at a time,** and none while the session starts or does not run: the text then stays in the composer, with the
  reason. opencode keeps the choice over a resume; oso keeps no copy.
- **Completion** lists oso's two commands and opencode's own, in the order every such list has, with no mark for what a
  project's command may run.
- **`/clear`, `/new` and `/reset`** go only where opencode lists them. It gives an unlisted command to the model as plain
  words, and who types one of these means a new conversation. Any other unlisted `/word` is sent as it is.
- **Over a crash or `oso-restart`** the host holds three more lines: the set that waits, the last answered one beside its
  answer, and the commands. That makes 59 at most, of the 64 a host can hold.

## As built, step 8.2 (2026-12-27)

The agents of a session on opencode, where a session on Claude Code has its permission modes. Measured with opencode 2.6.7
in a sandbox: a set is answered at once, also during a turn, holds from the next request to the model on, and is kept over
a resume. Not measured: an agent of a project's own, and whether opencode changes the agent by itself during a turn, as a
slash command whose file names one may do. The footer follows what opencode says either way.

- **`S-TAB` goes to the next agent** in opencode's order, and round, from the transcript and the composer. It is sent as 8.1's
  settings are, one at a time with them, and no process ends for it. There is no `/agent`: typed, it goes to the model as
  words, as any command that opencode does not list.
- **An agent is no permission mode.** The footer says `agent` and its name, in the quiet colour and with none of a mode's
  words, as a project may call one `auto`. oso's hook and policies judge every request, whatever the agent. With
  `opencode_permissions = "own"` the warning stays, and the agent stands after it.
- **Only the name is shown.** opencode describes its agent `plan` as read-only. Its edits are refused, but its shell runs what
  is allowed, so oso leaves the description out and never calls it read-only.

## As built, step 8.3 (2026-12-27)

The questions of opencode's `question` tool, in the float of Claude's (ADR 0310), with its keys and its limits: at most four
questions, nine options each. Measured with opencode 2.6.7 in a sandbox: the tool comes as a form (`elicitation/create`), and a
decline ends the turn, with the model told nothing. Claude goes on after one.

- **What is asked is read from the form,** as the answers go to its fields, and not from the call's input. Only the tool's own
  shape is taken, of a call that the session showed: for each question a field with its options and one for own words. A
  message other than the tool's own is shown beside the questions.
- **A form is shown whole or declined.** Too many questions or options, a question with no options, a label over 256 bytes, which
  oso would have cut, or another shape: a row under the turn says why, and that the turn ended for it. In the turn it would
  be folded away with it. The float is to be widened in a later step.
- **Picks and own words go in fields of their own.** oso keeps them apart until the driver writes them. Claude Code's driver joins
  them by `, `, as before, and what it writes is the same byte for byte. A label with a `, ` is no trouble on opencode.
- **A decline says what it does:** the keys' row has `C-c C-k decline, end the turn`, second, so that a narrow float keeps it
  (from 43 columns on), and the call's row says it afterwards. It takes no words, as on Claude: the turn is over, and the
  composer is there for them.
- **Every question needs an answer** before a send, as on Claude, though opencode takes a form with some left out.
- **Only the person answers them,** never an orchestrator. A form that waits is asked again after a crash or a restart, from its
  host's log, with nothing picked.

Not known: what opencode does with the error it gets for a form that oso cannot read at all, such as one with more than 32
questions. Since step 8.3b it gets a decline.

## As built, step 8.4 (2026-12-27)

A message into the running turn, [ADR 0303](0303-steering-a-running-turn.md)'s steering, for a session on opencode.
Measured with opencode 2.6.7 in a sandbox and a stand-in for the model. Not measured: a real model, Linux, and a subagent's
output meanwhile.

- **`C-c C-c` steers** where the handshake offers `_session/steering`. `↳` stands until opencode answers `injected`; then the
  message is the person's row. One waits for its answer at a time, and at most 8 may be unread. Any other is queued, as is a
  command that opencode lists, which would reach the model as plain words.
- **`promptRequired`:** no turn took it. It goes first in the queue, once, as the next message.
- **opencode never says that it was read.** Its messages have ids: the first with an id not seen before the answer has read it
  (264 of 264). A turn that ended with none left it unread, and opencode keeps it silently for the next prompt.
- **oso then sends one empty prompt,** which has the model read it (164 of 164). The session stays busy, and nobody is told that
  it is idle. An empty prompt costs a request and may run a tool, so it goes only where it is certain that the message is unread,
  and once for each message. In doubt nothing goes: after the message was sent, a call changed, a subagent wrote or runs, a
  text came with no id, or a compaction ran; the answer came after the turn's end; the turn was opencode's own; any
  prompt went since, which gave it to the model; or another oso sent the message. Nor does one go after a stop or a failure, while oso restarts or quits, or with a message queued, which
  brings it along.
- **A line under the message** says so where it stays unread: `opencode reads this with your next message`, or
  `opencode may not have read this yet` where that is not certain.
- **`C-c C-k`** cannot take back what joined: it stays with opencode, with that line, and the composer stays as it is. One
  with no answer yet waits for it, and goes back to a free composer if no turn took it. `C-u C-c C-c` interrupts and sends its
  message as the next prompt, which the model gets after the unread ones (60 of 60).
- **Over a crash or `oso-restart`** the host holds two more lines: the last message sent into a turn, and its answer once it
  joined, until it was read. That makes 61 at most, of 64. The empty prompt is not held. Its number is made of its message's,
  far above the others', so that an oso that never saw its line gives that number to no other request. One that no turn took,
  and that did not go since, is offered to the person and not sent.
- **A limit:** if opencode's process ends with a message unread, the model gets it with the next prompt all the same (measured
  once, after a `SIGKILL` and a load), but a load does not show it. Its row stays in this oso; one that resumes the
  session later has no row of it.

## As built, step 8.5 (2026-12-27)

Words left over that named Claude in a session on opencode, or were wrong there.

- **Its notes name opencode:** of a message not confirmed, of one the person's stop dropped, and of what its process wrote on
  standard error.
- **While it is being stopped** its line says `stopping…`, not `starting…`.
- **A rename** no longer says that the session answers to its old name until a resume, which is Claude Code's alone.
- **Its buffer is `*opencode: NAME*`,** after a rename and in a new oso too. A Claude Code session's stays `*claude: NAME*`.
- **A session host says `agent`,** for every session, in its rows and in the questions that stop it: a host does not say what
  it runs.
- **A message sent while it is being stopped** is held at once, as one sent after the stop is, and the composer says `queues until
  it runs again`. Before, it was held once the process had ended. It goes when the person sends once more after a resume; if the
  resume fails it stays in the queue.

## As amended after step 8.5 (2026-12-27)

opencode calls a command that failed `completed`, and gives its exit status beside it (recorded with 2.6.7). Its row showed no
error.

- **A command that ends with another status than 0, or by a signal, is an error,** live, from a host's log and in the turns of a
  load. Where neither is said, the call's own status decides.
- **A search that finds nothing is none:** a 1 from `grep`, `rg`, `git grep`, `git diff`, `diff`, `find`, `test` or `[`, where
  it is the line's last command. Claude Code treats these so, and only what was seen there is in the list. Any doubt about the
  line leaves it an error.
- **After a `&&`** the 1 may be an earlier command's, and shows no error either, as in Claude Code.

Seen with 2.6.7, one run each, with a stand-in model:

- **Ended by a signal:** `completed`, with no exit status and `signal: "SIGKILL"` or `"SIGTERM"`; the same after a load.
- **Past its time limit:** the command is not ended but goes on in the background: `completed`, with `status: "running"` in its
  metadata and no exit status. That is no error.
- **Stopped by the person:** `failed`, with `interrupted: true`. An error, as before.
- **How a command in the background ends is not known:** nothing was seen of it within 2 s of its end.

## As built, step 8.3b (2026-12-27)

The float is widened (ADR 0310, "Widened, as amended"): 32 questions, 99 options, a question with no options, and long texts. This
replaces "at most four questions, nine options each" of step 8.3, and its list of what is declined.

- **Still declined:** more than those bounds, a text over 16 KiB, which oso's reader of forms would have cut, or another shape than
  the tool's.
- **A form that oso cannot read is declined too,** where its id can be read, and not refused with an error: a decline was measured,
  so the row under the turn can say what happened and why. Without an id that can be sent back it is still an error.

## Where a read leads (2026-12-27)

A read is judged by where its path leads, not by how it is written. For `read`, `glob` and `grep` the plugin's hook asks
the system where the path leads, with `realpath`:

- **Inside, it runs unasked,** a link too: inside is the session's directory and its project's, each looked up anew each
  time. Where opencode names the whole disk as the project, as it does with none, only the session's directory counts.
- **Written as inside, and it leads out: it asks.**
- **Written as outside:** opencode asks about a directory, `DIR/*`, before the read. After a yes the read runs with no
  second question if it leads to below where `DIR` itself leads. If it leads to yet another place, it asks again. The
  hook knows `DIR` from opencode's own request for the same call; without one it takes the directory of the path.
- **`.env` asks by either name,** the one written and the one it leads to.
- **An `AGENTS.md` or `CLAUDE.md` that opencode gives with a file read,** from the directories between that file and the
  session's own, is judged the same way. One that leads out makes that read ask, even when the file itself is not
  there. opencode takes the directories above where the file really is, not above a link that led to it, and so does the
  hook.
- **A file that is not there** is judged by the nearest directory above it that is. A search at nothing asks, and so
  does a path that opencode takes for the home directory (`~`) or for another machine (`NAME:`).
- **`..` is taken away by the text,** as opencode does before it reads or searches.
- **What cannot be told asks:** a look that fails, a loop of links, one that takes over 2 s. A request stands at "ask"
  while the hook looks, and a hook that fails makes the read fail. A whole path in other capitals than the disk's asks
  too, on a Mac's disk that takes them for the same.
- The hook opens no file and lists no directory.

`just opencode-plugin` runs the hook under node with a stand-in for opencode, a case for each of these. Measured with
opencode 2.6.7 on macOS and a stand-in for the model: opencode waits for the hook, and its searches follow no link they
meet, so where a search starts is what counts.

What stays open:

- A link that changes between the look and opencode's read. Whoever changes it then already runs a program.
- A hard link, which nothing tells from the file itself. git carries none.
- The `AGENTS.md` or `CLAUDE.md` of the session's own directory and those above it: opencode reads them at the start,
  with no hook.
- `opencode_permissions = "own"`: opencode's own rules hold, and the hook is off.
- An opencode whose searches follow links.
- A later opencode that has `machines` (below) on under another name, and no tool `cd` with it.

**With each new opencode version** these are measured again: that `-machines` in `OPENCODE_FLAGS` takes the tool `cd` away,
that opencode waits for the hook and does not go on when it
fails, what the hook is told of a path, where a relative one begins and what becomes of `..`, which files are given with
a read, from above which directory, and whether `glob` and `grep` follow links.

Not measured: Linux, and a slow network volume.

The question that the person then gets says where the link leads (ADR 0182, "Where a path leads"; the author, 2026-12-28).

## opencode's `machines` is off in oso's sessions (2026-12-27)

With its experimental `machines`, which a configuration or `OPENCODE_FLAGS` turns on, opencode pairs with other computers and
gives the agent a tool `cd`, which changes the session's working directory while it runs. The hook decides by paths, and
nothing in a plugin's interface tells it that directory (2.6.7). So oso turns `machines` off for its own sessions (the author).

- **`OPENCODE_FLAGS` ends with `,-machines`,** behind what the person has in it. It counts over every configuration file, and the
  last word on a flag wins, so every other flag stays.
- **Set where the program starts.** The script that a POSIX login shell runs adds it after the shell's profile, which may set the
  variable too. Another shell starts opencode directly, and there the environment has it. Where a profile keeps the variable from
  being set, opencode does not start, and oso says why.
- **Behind that, the hook:** while opencode lists a tool `cd`, whoever gives it, no read, listing or search runs unasked.
- **For every version of opencode.** 2.6.7 ignores a name it does not know. oso cannot tell when a later one has another name for it.
- **What the person loses:** paired computers and `cd`, in oso's sessions alone. A session that had a working directory of its own
  works in oso's for it, and opencode keeps the other for elsewhere. What the agent runs in its shell has the variable too, so an
  opencode started there has no `machines` either.

Measured with 2.6.7 and a stand-in for the model, one run each: `machines` on by a configuration, by `all_flags`, by `OPENCODE_FLAGS`
and by its `all`; each with and without the ending; an empty value, spaces and an unknown name; and a session with a directory of its
own, resumed. Not measured: `cd` to another computer.

## The tools that oso does not know (2026-12-28)

In opencode each tool asks by itself. For a call that a script makes, oso's plugin asks first, and passes the person's yes on
("oso says which call of a script asks" below). It asks beside it about each call of a tool that oso does not know as opencode's
own, in the hook that opencode waits for before a tool runs:

- **Whoever makes the call:** the agent, a script in `execute`, or a subagent.
- **Known by name and by schema.** opencode tells a plugin nothing of who added a tool. The names of its own are a list in the
  plugin's text, and theirs describe their input with opencode's own library. One with such a name and a plain JSON schema is
  another's.
- **The question** says that a plugin or an MCP server may have added the tool, and shows its input whole. For a script's call it
  shows the script, then the tool's name and what the script gives it. What oso's plugin says goes in opencode's own request, as a
  text under a name that no file can have. The plugin refuses any other request that holds the name, as a call may name what it
  likes. One that oso cannot read, that stands beside other files, or that comes while the hook is off may only be denied.
- **A `patch` that another plugin replaced or changed does not run.** opencode shows the files of a call that the agent wrote as
  `patch` or `apply_patch` by the agent's own text, so no question could show what would run. The call's error says so. A person
  who uses such a plugin on purpose can turn the hook off with `opencode_permissions = "own"`. opencode's own `patch`, as the
  agent wrote it, asks by itself.
- **No answer means that it does not run:** a refusal, a stop, a hook that fails, an oso that is gone, or an input over 60,000
  bytes, which is refused with no question.
- **The tools of a connected MCP server are left to their own request,** by the server's name, oso's own among them.
- **A plugin's tool that asks by itself too asks twice.** The policies let no answer stand for another. The first question says
  that a second may come.
- **opencode's own that are not on the list ask first as well:** those of its browser, and those behind its experimental flags.
  Its tools for sessions, worktrees and automations are on the list, so nothing changes for them.
- With `opencode_permissions = "own"` the hook is off.

**A call that is not as the agent wrote it.** opencode sets some inputs right, and a plugin's hook may change any call, its tool
too. opencode's request shows the input that the agent wrote. So:

- oso's plugin, whose hook runs behind the others, compares what would run with what the agent wrote, as opencode's record of the
  message has it. A number or a truth value written as text counts as the same, and so does `cwd` for the shell's `workdir`.
- **Where they differ and the call asks, oso's plugin asks first:** what would run, then what the agent asked for. The tool's own
  request comes after it and shows the same.
- **A read, a listing or a search runs unasked** only if the changed one may: one changed to `.env` asks.
- Where the agent's own input cannot be found, the call does not run.

Measured with opencode 2.6.7 on macOS and a stand-in for the model: a question held for over five minutes, one held while the
plugin loads again, and a stop while one waits.

What stays open:

- **A plugin's tool that replaces one of opencode's and keeps its schema.** It counts as opencode's.
- **A plugin's tool under the name of a connected MCP server.** It counts as the server's, and nothing tells the two apart.
- **A plugin's hook that changes a call in a script.** The question shows the script, and nothing says what the script gave.
- **A hook that a plugin adds while the session runs.** It comes behind oso's, and what it changes then is not seen.
- **A plugin is code in opencode's process.** What it does outside a tool's call, no question covers.

**With each new opencode version** these are measured again: the names of its own tools, that their schemas are not plain JSON,
that opencode waits for this hook and does not run the tool when it fails, the order in which hooks run, that a request's changed
files reach oso whole, and of which tools opencode shows the files by the agent's own text. oso does not see it when a tool joins
those: a request then comes with nothing of what oso's plugin said.

## As built, step 9.1 (2026-12-27)

The start tools name a driver. No agent starts a session on opencode yet: a call that is right in all else is refused,
until step 9.2.

- **No `driver` named: the caller's own,** and not what `[sessions] driver` says, which is for the person's starts (the
  author).
- **`[sessions] agent_drivers` is a list of `"claude"` and `"opencode"`.** With one, the list alone counts: a caller
  whose own driver is not in it names one that is, and is told which. An empty list lets agents start no session. It
  widens what an agent may do, so it applies from oso's start only and never from a file other users in a group can
  change, as `opencode_permissions` does. Only a dev build reads it, until step 9.6.
- **Refused before anything is made or asked,** in this order: a driver not listed, the mode `tui` on opencode, a model
  that is not `provider/model`, and a system other than macOS.
- **The question the person answers, and what the echo area says of a start without asking, name the driver** when the
  call did, and whenever it is not Claude Code (the author).
- `session_list`, `session_state` and a start's reply give `driver` in every build. The tools' schema shows the argument
  in a dev build alone; a release takes `"claude"`, and refuses `"opencode"` as not listed.

## As built, step 9.2 (2026-12-28)

An agent's start runs on opencode, in a project. A session that a space's orchestrator starts came with step 9.4.
An agent's `session_resume` came with step 9.3. An orchestrator on opencode came with step 9.5.

- **A worktree the person makes from a session** follows `[sessions] driver`, as their other starts do.
- **oso's rules always hold for a session an agent started,** also on the person's `y`. `opencode_permissions = "own"`
  counts only where the person started the session (the author), by its record, at its start and at each resume; what the
  setting was before does not count. A worktree the person makes from a session is the person's, so there it counts
  (the author, 2026-12-28), though its brief carries facts of that session's, which may be an agent's worker under oso's rules.
- **Refused before the person is asked,** after what step 9.1 refuses: one that names no mode where
  `[sessions] mode` is the terminal (the author, 2026-12-28); one with no brief; and one in a directory that is not the root
  of a trusted project that is open.
- **A worktree's brief is made for one driver,** before its session starts, and the session starts on no other: a brief
  made for opencode would reach Claude Code without its escape.
- **No escape in a brief for opencode.** Claude Code's would reach the agent as text, and a space before a `/` does not hold
  there. What holds is that every form of such a brief starts with oso's own words, which a test checks, also for a brief
  that starts with white space or characters that do not show.
- **The report line.** `SendMessage` goes between two sessions on Claude Code. Where either is on opencode, an agent's brief
  asks for a report that oso keeps ([ADR 0352](0352-a-workers-report-checked-by-oso.md)): "When you finish or cannot go on,
  file a report with the oso tool session_report, then end your turn: the person and session NAME can read it."
  It names both (the author, 2026-12-28).
  - It wakes no one, as wakes are an orchestrator's (ADR 0302). The session that started it has to look.
  - Where the person makes the worktree, its brief says only which session handed the work over, as oso takes a report only
    of a session that another one started.
  - NAME is left out when that session does not run as the brief is sent. It is quoted, with what does not show escaped, and
    its middle goes past 80 cells, as it is another's text inside oso's line.
  - A start in a directory gets no such line, as with Claude Code.
- `messaging_name` is null for a session on opencode, as no `SendMessage` reaches it.
- **What a person should know:** such a session asks for every command and edit, and no one but the person can answer. Its brief may
  name the starter's transcript and plans, which are outside the project, so each read of them asks.

## As built, step 9.3 (2026-12-28)

A space's orchestrator resumes a stopped session on opencode of its space (the author, question 1), by ADR 0153's rules.
Until then only the person did.

- **Only where the person lets it use opencode:** the list of `[sessions] agent_drivers`, or with none its own driver, as for a
  start. Sessions on Claude Code stay as they were.
- **What keeps opencode from going on with it is said before the person is asked,** and looked at again at their `y`: a system
  other than macOS, a space's own directory, no transcript in oso, an opencode that has not ended yet, a session that opencode
  never opened, and a host that oso still looks for. For one that is archived without its buffer, the transcript is looked at once
  it is back.
- **Whose rules hold does not change with who resumes it** (the author): it goes by who started it. Where opencode's own
  hold, by `opencode_permissions = "own"`, the call always asks, also where agents start without asking.
- **The question says** "It runs on opencode.", and then "It runs under opencode's own rules." where they hold.
- **oso sends it nothing,** and opencode goes on with nothing by itself, as step 7.1 measured. The orchestrator is not told that a
  turn was cut off: the transcript says so to the person.

## As built, step 9.4 (2026-12-28)

A space's worker runs on opencode: one its orchestrator starts, one another of its sessions starts, and a worktree the person
makes from one. An orchestrator on opencode came with step 9.5.

- **A worker reads the directories its start names unasked** (the author, question 3). They are those that Claude Code would
  get with `--add-dir`: each a trusted repository of the space or a worktree of one, checked again with git just before the
  start; one that fails is left out, and said.
- **It takes two words to opencode, and neither alone does it.** A policy lets opencode's question for the directory pass; it
  takes the path as a pattern and as it is written. The plugin's hook then lets through only what leads, by its real path, into
  one of the directories, and only while that one is still where oso found it. ACP's `additionalDirectories` changes nothing in
  opencode 2.6.7.
- **The read itself is judged as one in the project is:** a link that leads out asks, and so does `.env` by name. Writes, edits
  and commands there ask.
- **At a resume the directories are looked up again** in the space as it is then, so one whose trust the person took back is
  not given. A process that runs keeps what it was started with.
- **The brief names them** as "You can also read: A, B.", without the words for Claude Code's working directories.
- **Its turn's end wakes the orchestrator** as another worker's does (ADR 0302), and its report is `session_report`'s (ADR 0352).
- **Only the person answers what it asks.** The orchestrator's rules (ADR 0186) answer nothing of opencode's.
- Measured with opencode 2.6.7, a stand-in model and one run of each case: also for subagents, which opencode ran in the
  background each time, and after `session/load` and `session/resume`. Not measured: a subagent in the foreground, a subagent's
  own subagent, and a file that becomes a link between the look and the read.

## As built, step 9.5, first part (2026-12-28)

A space's orchestrator runs on opencode where the person's setting says so. How it is woken, is asked for a review, is
succeeded and writes to a worker on Claude Code is the second part, below.

- **`[spaces] orchestrator-driver`** is `"claude"`, the default, or `"opencode"` (the author, 2026-12-28). It is read
  at oso's start only and never from a file that a group can change; an agent's restart names a change of it. It
  counts for each new orchestrator, one that an agent's `space_new` makes too. A resume keeps the driver its session
  has. Only a dev build reads it before step 9.6.
- **oso's rules always hold for it** (the author, 2026-12-28), whatever `opencode_permissions` says, as it acts on
  what other agents write. That narrows the answer of 2026-12-27, by which `"own"` counts for each session the person
  starts. opencode's own tools for sessions are off in it. Both are so too for one that orchestrated a space before.
- **In a space's directory** only a session that orchestrates it, or did, runs on opencode, under the space's gate
  ([ADR 0176](0176-native-orchestrators.md)). The directory gives no configuration (section 6): both variables that
  say so are set.
- **What it is told is in two files,** `opencode-space/ID/orders.md` and `space.md` in oso's state directory, named in
  `instructions`: the text with the space's instructions, and the space's header with its repositories. opencode tells
  the agent a changed file whole again at the next message, as measured, so a repository added repeats the short one
  alone.
  - oso writes them before each start and resume, for this user alone, whole and then renamed into place. One that is
    right stays as it is.
  - opencode says nothing of a file that is not there. So the session does not start, and oso says why, where a write
    is refused, something else than a file is in a file's place, a link among it, or a file does not read back as
    written.
  - They go when the space is deleted.
- **The text** is the one an orchestrator on Claude Code has, but for how it writes to a worker (`session_message`),
  hears of one (`session_report_read`) and has its requests answered: by the person alone.
- **It reads the space's trusted repositories unasked** (the author, 2026-12-28), by the rule of step 9.4, with its
  limits.
- **Five of oso's tools go unasked in it,** those that only read (the author, 2026-12-28): `session_list`,
  `session_state`, `space_status`, `worktree_list` and `session_report_read`. The policies allow them for an
  orchestrator alone, and the plugin lets through what they allow. A tool that another plugin adds under one of these
  names is asked about: a question of oso's own always asks.
- **Each write to `handoff.md` asks,** as any edit (the author, 2026-12-28), to be looked at again after a trial.

**What it cannot promise:** that the agent follows the text. Another process of this user can change the files after
oso read them back.

## As built, step 9.5, second part (2026-12-28)

- **A wake reaches it as a prompt of its own,** by the rules of [ADR 0302](0302-a-workers-turn-end-wakes-its-orchestrator.md).
  The wake says nothing of `SendMessage` where neither the space's orchestrator nor the session that started the worker runs
  on Claude Code, as none could have come.
- **It writes to a worker on Claude Code with `session_message`** (the author, 2026-12-28), if oso runs that worker natively:
  [ADR 0370](0370-an-orchestrator-writes-to-a-worker-on-opencode.md), "A worker on Claude Code". Such a worker's brief says
  that these messages may come, and names no `SendMessage`.
- **Text that oso composed is escaped for Claude Code alone:** a successor's brief goes by what the successor runs on, and
  a review's question by the session it is put into. opencode would show the agent the escape.
- **A repository added to the space** is given to it by a resume, as to any native orchestrator: its files and its
  configuration are made again. What it and the person are told names no `--add-dir`.
- **It has no `messaging_name`,** in `session_list` and in `session_rename`'s reply: `SendMessage` does not reach it. The
  reply of `space_new` names the tool that does.

## A request is known by its own id (2026-12-29)

A trial with a real model showed that opencode asks more than once about one call, each time under the call's id: a script in
`execute` about each call it makes, and an `edit` or `write` outside the project about its directory first, then about itself.
oso's plugin does so too, for a call that was changed. oso took the second for a repeat and refused it without a word, as it does
with Claude Code, whose call asks once. The agent then said that the person had refused.

- **On opencode a request is known by its own id alone.** Each is asked, also one after another was answered or refused. A
  script may go on after a call of its that was refused.
- **An answer goes only to the request it was given for:** the reason written after `N`, and the `y` to the question about unread
  rows, are kept with the request and not with its call.
- **What stays:** at most 16 requests wait for a session, an id is answered once, and for Claude Code a call is asked about once.
- **A request that oso refuses unasked says so,** on both drivers: a row in the conversation with the reason, and a line in the log
  without what the call would do.

Read in opencode 2.6.7's source: it sends the requests of a session one at a time, the next once the last is answered.

## A worker reports unasked, and a turn that a denial ended says so (2026-12-29)

- **`session_report` goes unasked in a session that another session started,** as it does for Claude Code (ADR 0352, section 8; the
  author, 2026-12-29). It is the one tool of oso's that changes something and does so; an answer of 2026-12-27 had left only those
  that read. A policy allows it for such a session alone, and the plugin's list has its name. In any other session it asks, and oso
  refuses it. With `opencode_permissions = "own"` opencode's configuration decides, which no agent's start has.
- **A turn that opencode ended because the person denied a request says so,** in a row (the author, 2026-12-29): "opencode ended the
  turn because you denied its request. To let it go on, deny with a reason: C-c D". opencode stops the turn at each denial, but
  in a script that catches it. oso sends no reason by itself.
- **Not said:** where the turn went on and ended by itself, where the person interrupted it, where they wrote a reason, and where
  oso or a space's orchestrator refused.

## oso says which call of a script asks, and gives the person's yes on (2026-12-29)

opencode's request about a call within a script shows the script and does not say which of its calls asks. So oso's plugin asks
first, and names the call.

- **oso answers opencode by itself here.** After the person's yes opencode asks about the same call once more, and oso
  answers that second question, one for each yes (the author, 2026-12-29). oso's plugin gives the answer, as it alone sees
  the request's ID and what it is about: with "once", to no other request, and never with "always".
- **The policy stays.** oso's policy makes opencode ask for each call but the free ones, whatever a hook says. So opencode's
  second request cannot be left out by a hook. It is also what holds when the plugin fails or is not there: opencode then
  asks the person itself. Without it a project's configuration could let calls run unasked.
- **A yes is for one request.** It is given on only if the session, the message, the script, the action, the targets and the
  details are the same as in what the person said yes to, and if no other open call of the message could have made that
  request. It is dropped once used, when a call of the session ends, when the turn ends, and after 5 s.
- **What cannot be told apart is asked twice:** the same call twice at once, commands at once that differ in their directory
  alone or of which one holds the other's text, edits at once, and any call beside one that asks for a directory outside.
- **The question** shows the action, its targets, for a file the change, and else what the script gave the call, a command's
  directory with it; the script comes after. Where more than one open call can have asked, a command's directory is said not
  to be known.
- **What stays open:** opencode's shell has a hook of its own, later than the one oso uses, by which another plugin can move
  the directory of a command after the person has seen it. The request does not say so. A plugin is code that the person let
  run.
- **A no may end other calls too:** opencode then refuses every request that waits from the same message, as it does today.
- **opencode's second request is not shown at once.** It is mostly taken back within milliseconds, as the plugin has answered
  it. So oso holds a plain request about a script's call for 300 ms, while its plugin is known to be loaded, and shows it
  then if it was not taken back. It is always shown, also where the connection or the session's host fails to say more.
  Counts, sounds and what an orchestrator sees follow the shown card, not the held one.
- A question over 60,000 bytes is not asked, and the call does not run.
- With `opencode_permissions = "own"` the hook is off, and opencode's request comes as it is.
- With each new version of opencode this is measured again.

## As built, step 9.6 (2026-12-29)

Every build reads the five settings: `[sessions] driver`, `opencode`, `opencode_permissions`, `agent_drivers` and
`[spaces] orchestrator-driver` (the author, 2026-12-29). Before, only a dev build did, as the parts above say. The start tools
show `driver` in every build.

- **Nothing changes for a person who writes none of them,** but that argument.
- **A version that oso was not tested with starts,** and its session says so (the author, 2026-12-29): once at each start and
  each resume, and not after `oso-restart` or a crash of oso's. Tested is 2.6; measured was 2.6.7. What is older, and 3.0 and
  later, is refused as before.
- **The guide calls it experimental** (the author, 2026-12-29).
- **A trial with a real model** came before this step, and what it found was mended. The cards for the calls of a script came
  after it. They ran with a real opencode 2.6.7, first with a stand-in for the model, then with a real one on the same Mac
  (2026-12-30). Both were told the scripts, and each card came as expected. Not tried: a script that a model writes of its own
  accord, and a hosted model, as the free one's service refused each request.

## Changes to accepted ADRs

- **ADR 0085:** a session tool that changes something with no question of oso's waits for the person's typing to be over ("A session
  tool waits the typing out, as amended" there), as the key that allows it in opencode is typing.
- **ADR 0121, "An agent's brief, as amended":** the escape is for Claude Code alone; and the report-back line is step 9.2's where
  one of the two sessions is on opencode.
- **ADR 0165:** "a native session is `claude -p`" becomes "is its driver's process". Q5 holds for
  every driver.
- **ADR 0121:** the record's fields; `*claude: NAME*` (step 8.5); the start tools' arguments.
- **ADR 0165, step 2, and `sessions/bridge.rs`:** the bridge's depth, stated by the driver (Q8).
- **ADR 0186:** the stand-in rules may name kinds of tools, as new words in the setting; a name of
  Claude's there goes on meaning that one tool (the author, 2026-12-23). Built.
- **ADR 0281 and ADR 0312:** what is kept and carried is the driver's to say; the blob gets
  `driver`.
- **ADR 0302:** a turn's end is the common event's, held as section 10 says.
- **ADR 0010 and ADR 0191** are unchanged.

## Consequences

- Claude's sessions behave as before; until step 6 that is each step's test.
- A second format to follow. ACP moves: its version 2 is in preview, and proposals for quotas and
  subagents could close some of the gaps above. An agent chooses the protocol version in the
  handshake, so oso stays on 1 until it decides otherwise.
- opencode sessions have fewer features, and say so.
- Permission requests from opencode are weaker evidence than Claude's (section 5).
- New spawns, `[sessions]` settings and protected files (`crates/*/tests`, `guardrails/`) need the
  author's approval in steps 1, 5 and 6.
- Each opencode session is two processes and some hundreds of megabytes (step 0).

## Alternatives considered

- **Asking rules set agent by agent,** by name. The second probe passed them with an agent added
  while the session ran, a saved "always" and a project's plugin; a denial became an ask; and oso
  would follow opencode's formats for agents (Q12).
- **The project's configuration off** in a project too. The tightest, but the project's own agents,
  commands, plugins and MCP servers would be missing (Q12).
- **`opencode serve` alone, over HTTP,** with an exception to ADR 0010. Exact, and one process, but
  a long-lived HTTP client in oso and a contract that broke twice in 2.x. The author chose the
  plugin (Q11).
- **ACP with subagents denied,** and no plugin. The simplest, but opencode loses its subagents.
- **Claude through ACP too, for one wire.** An adapter would stand between oso and `claude`, and the
  control requests oso relies on (usage, side questions, Remote Control) would be lost.
- **A public trait, or drivers as plugins.** A plugin would hold permission answers and spawn
  processes. Nothing asks for it yet.
- **A driver crate.** The events are used only by the tip crate; a crate can be cut later along the
  same line.
- **opencode's TUI in a terminal buffer only.** Possible today in any terminal, with none of the
  native session's requests, rows, wakes or restarts.
- **Copying the Claude code path for opencode.** The quickest first session, and two of everything
  after.

## Sources

- opencode, `anomalyco/opencode`, tags v2.6.7 and v1.19.6, and v2.0.0 to v2.5.0 for changes:
  `packages/cli/src/acp/`, `packages/opencode/src/acp/` (V1), `packages/core/src/permission.ts`,
  `packages/core/src/config.ts`, `packages/core/src/mcp/stdio.ts`, `packages/protocol/openapi.json`,
  `services/site/src/docs/content/` (`cli/acp.mdx`, `config.mdx`, `mcp-servers.mdx`,
  `instructions.mdx`, `providers.mdx`), `SECURITY.md`. Read 2026-12-22.
- Agent Client Protocol: <https://agentclientprotocol.com/protocol/v1/overview>,
  `/protocol/v1/session-setup`, `/protocol/v1/prompt-turn`, `/rfds/updates`. Read 2026-12-22.
