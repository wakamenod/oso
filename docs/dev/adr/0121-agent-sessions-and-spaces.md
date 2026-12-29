# 0121. Agent sessions and spaces

- Status: Accepted, amended by 0126, 0128, 0131, 0132, 0135, 0136, 0138, 0140, 0141, 0143, 0145, 0151, 0153, 0155, 0160, 0161, 0162, 0163, 0165, 0170, 0173, 0176, 0177, 0179, 0181, 0185, 0194, 0204, 0219, 0220, 0221, 0222, 0226, 0230, 0234, 0243, 0265, 0275, 0280, 0285, 0287, 0302, 0331, 0333, 0341, 0352, 0370 and 0373;
  "Merged work is not ready for review, as amended" (2026-11-17); "Removal archives its
  sessions, as amended" (2026-11-18); "An incomplete registry read refuses, as amended"
  (2026-11-22); "An unverifiable registry entry is busy, as amended" (2026-11-22); "Every
  incomplete registry read refuses, as amended" (2026-11-22); "Registry entries and
  directories, as amended" (2026-11-22); "Composed text, as amended" (2026-11-22, 2026-11-23); "An
  agent's brief, as amended" (2026-11-22); "A start's model, as amended" (2026-11-27); "A brief
  that a secret was yanked into, as amended" (2026-11-28); "A bridge slot is kept for its first
  process, as amended" (2026-11-29, twice; 2026-12-14); the permission slot by 0195 (2026-11-29); "A
  scrolled-back terminal's state, as amended" (2026-11-29); "A page of `session_list`, as
  amended" (2026-12-09); "A start that shows no prompt, as amended" (2026-12-13); "A record's line
  of a driver not known, as amended" (2026-12-24); "States": `turn failed`, by 0165's "A failed
  turn, as amended" (2026-12-24); "No bounce, and words apart from the system's sign, as amended"
  (2026-12-25); an `Agent:` question the person went to waits for no 500 ms without a key, by 0315's "A going
  takes no wait, as amended" (2026-12-25); which session `session-next-waiting` shows, by 0315's "One key for
  all that waits, as amended" (2026-12-25); when a session that needs input is told, "A wait is told
  until it is answered, as amended" (2026-12-25); a sound outside oso on macOS, by
  [0358](0358-a-sound-for-what-waits.md) (2026-12-25); the header's `⚠ 2` names who waits, by 0315's "A chip says what
  waits, as amended" (2026-12-25); "The question's new dialog, as amended" (2026-12-29);
  "The plan approval's new dialog, as amended" (2026-12-29);
  "Permissions and the viewer in a narrow pane, as amended" (2026-12-29);
  "A permission taller than its pane, as amended" (2026-12-29);
  "A bridge connects again by itself" (2026-12-29);
  "The views of Claude Code 2.1.358, as amended" (2026-12-29)
- Date: 2026-11-12

## Context

M4 is "develop oso in oso" ([roadmap](../roadmap.md)). The author runs every Claude Code session
through their previous Emacs setup today, and wants oso to host that whole workflow. oso hosts the
official interactive `claude` TUI in an oso terminal ([ADR 0031](0031-claude-code-integration.md)):
no `-p`, no Agent SDK. This ADR is the second of three M4 ADRs:
[ADR 0120](0120-the-terminal.md) is the terminal, [ADR 0122](0122-agent-review.md) is reviewing
what an agent changed, and this one is everything around a hosted session.

What the author wants, in their words summarised:

- **They lose track of sessions.** Several run at once, in several worktrees, and one that waits
  for an answer can wait for an hour unseen.
- **"Ask that session to do X."** The session should be found by name and messaged.
- **No stutter.** The previous setup ran everything on one thread: parsing, drawing, `git`, the
  MCP tools, a spinner timer that once locked the editor for good in a 27-hour session.
- **Worktrees made and cleaned up safely,** and ideas from Claude Code Desktop, above all its
  Projects: one conversation that starts and tracks threads.
- **Agents may do almost everything, except:** approve their own permission prompts or connection
  questions, trust a project, type into terminals, read secret or echo-off text, push or delete
  irreversibly, and edit oso's own configuration.

What is decided already:

- **[ADR 0120](0120-the-terminal.md):** a terminal is an oso buffer with its own
  thread. Only a person types into a PTY; the agent channel never writes to one. An agent reads a
  terminal's text only where the person allowed it, per terminal. Echo off is a secret. OSC 9,
  777, 9;4 and the bell show inside oso only. It gives this ADR an in-process host API: rows by
  range or the last N, the title, OSC 9;4 progress, OSC 7's directory, OSC 133's marks, bell and
  notification events, whether the terminal is shown and selected, the foreground process group
  and its program, and extra environment for a child. The `claude` command, its MCP
  configuration, starting the agent channel, hooks and `--resume` were left to this ADR.
- **[ADR 0122](0122-agent-review.md)** leaves three seams to this ADR: deliver a message to a
  session, learn that a turn ended, and say which review the calling agent's tools act on.
- **[ADR 0085](0085-agent-channel-and-oso-mcp.md):** the agent channel, off by default, each command
  `Look`, `Change` or `Person`; anything that spawns a process is `Person`; each connection asks
  the person; questions the channel causes are answered from the keyboard only, after 500 ms with
  no key, labelled `Agent:`.
- **[ADR 0118](0118-what-an-agents-open-or-save-starts.md):** what an agent's open or save starts
  waits for the person. **[ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md):**
  projects, worktrees belong with their main repository for trust, and `git` write operations run
  only in a trusted project ([ADR 0011](0011-git-integration.md)). **[ADR 0112](0112-window-splits.md):**
  windows. **[ADR 0089](0089-built-in-themes-switched-at-run-time.md):** faces.
- **oso has no network code and no file-watching crate.** Changes on disk are found by a thread that
  `stat`s ([ADR 0083](0083-reloading-files-changed-on-disk.md)).

The forces, in the order of the project's priorities:

- **Speed.** Nothing about sessions may run on the UI thread: reading the registry, matching
  screens, `git`, `gh`, transcripts. Twenty sessions must cost the UI thread nothing while none
  changes state.
- **Security.** A session's screen, title, transcript and messages are untrusted text, written by
  a model steered by whatever it read. A state shown wrongly must never authorise anything. An agent
  must not reach, through session tools, the powers ADR 0085 and 0120 keep from it.
- **Extensibility.** Claude Code's TUI changes often. What oso reads from it must be data the person
  can fix the same day, without a release of oso.

### What Claude Code offers a host

Read from its documentation and from what a running CLI writes (2.1.29x–2.1.32x):

- **Flags:** `--session-id <uuid>` (documented) fixes a new session's id; `--resume <id>` continues
  one, and `--fork-session` copies it under a new id; `--name` names it; `--mcp-config` adds MCP
  servers for one session; `--settings` adds a settings file or JSON for one session;
  `--append-system-prompt` adds text to the system prompt; a positional argument is the first
  prompt.
- **The session registry:** each running CLI writes `~/.claude/sessions/<pid>.json` (moved by
  `CLAUDE_CONFIG_DIR`) and removes it when it ends: `pid`, `sessionId`, `cwd`, `startedAt`,
  `procStart`, `name`, `kind`, `status` (`busy`, `idle`, `shell`), `statusUpdatedAt` and
  `messagingSocketPath`. Undocumented. Beside them, `<pid>.<hash>.key` files hold messaging
  tokens. A CLI killed with `SIGKILL` leaves its file behind.
- **No lock:** a second `--resume` of a live session forks the conversation silently.
- **Cross-session messaging** (on by default since 2.1.224): the CLI's own `ListAgents` and
  `SendMessage` tools, addressed by session name, over a per-session inbox socket. A message is
  labelled as from another session, cannot answer a permission prompt or count as consent, and is
  subject to the receiver's `crossSessionInbound` setting. `@name` in the TUI's prompt mentions a
  session. The socket's line format is not documented.
- **`claude agents --json`:** the documented state of *background* sessions: `state` (working,
  blocked, done, failed, stopped) and `waitingFor` (permission prompt, input needed, sandbox
  request, worker request, dialog open). It is a process per call, about 0.2 s, and sessions run in
  an oso terminal are not background sessions.
- **Hooks** (documented): `SessionStart` gives the session id and transcript path; others fire on
  prompts, tools, permission requests and the end of a turn.
- **The transcript,** `~/.claude/projects/<slug>/<sessionId>.jsonl`, is undocumented and changes
  between versions.
- **The screen:** the title starts with a spinner while working and `✳` when idle; OSC 9;4 progress
  is set during a turn and cleared after; permission and question dialogs have fixed footers.

### What others do

- **The author's previous Emacs setup** drove `claude -p` and parsed its stream, so it knew each
  state exactly. Around it: herdr-style *Spaces* (a project or a worktree under its repository, each
  with its own window layout), a 28-column sidebar of spaces and sessions with state marks, a
  modeline count of waiting requests and a jump to the next one, notifications that go to the
  desktop only while the editor is not focused, restore of the session set *stopped*, the registry
  watched to see outside sessions and to refuse a forking resume, `start_worktree_session` (a new
  worktree, a space and a session given a brief with hand-off facts), and `list_worktrees` and
  `remove_worktree` with full safety checks. An unmerged branch added `@session:` completion,
  incoming messages drawn with their sender, and the report-back address in briefs. Its pains were
  the single thread and timers per visual effect.
- **herdr** hosts agents' TUIs in PTYs and reads each one's state from the screen: per-agent TOML
  rules on the live bottom of the screen, the title's spinner and OSC 9;4, with a debounce, a
  strict "blocked" that only a known dialog sets, `explain` to show which rule matched, and local
  rule files that hot-reload. Through v0.6.6 it took Claude's state from hooks; after stale states
  (a subagent's `Stop` made the parent idle, post-tool hooks revived idle panes, interrupts left
  `working`, stale permission reports kept panes blocked) v0.6.7 kept a `SessionStart` hook for
  identity only and now removes the old ones. Its notifications fire only for panes not shown, and
  only if the state is the same after a delay of 1 s. "Done" means finished and not yet seen.
- **Claude Code Desktop** groups sessions by state (Pinned, Needs input, Working, Ready for review,
  Completed) with unread marks, pins, sections, and sessions nested under the one that started them.
  Its Projects run a coordinator conversation that starts *threads*, with an Overview pane by state,
  project instructions and a project memory. About 25 session actions are open to Claude, each
  behind an "Allow Claude to …?" card, with a cap of 20 messages to other sessions before the person
  types again. It notifies only for sessions not being viewed, with separate toggles for
  permission, question and completion. It warns when a second session starts in a folder, honours
  `.worktreeinclude`, and its one-line recaps and state classifier cost model calls.

## Decision

The author accepted this on 2026-11-13, through the coordinator: the first option (a) of each
question under [Questions](#questions), but Q14 (see [The author's choices](#the-authors-choices)).

### A session (Q1, Q20, Q22)

- **A session is a hosted `claude` in an oso terminal, plus its identity:** the session id, a name,
  the directory it runs in (a repository or a worktree), the transcript's path once found, the
  space it belongs to, and the session that started it, if any.
- **`claude` (`Person`)** starts a session in the selected buffer's project root, else its file's
  directory, as a new terminal does, else the directory oso started in. With a prefix argument it asks for a name and a directory. The session's terminal is a
  buffer named `*claude: NAME*`.
- **Identity (Q1):** oso makes the id itself, a version 4 UUID from 16 random bytes of the system's
  (`oso_platform::random`, `/dev/urandom` on Unix), and
  passes `--session-id`. So oso knows the id before the CLI writes anything, and needs no hook for
  it. The name is passed with `--name`: the project's name, then `-2`, `-3` for more in it. The
  registry entry for the child's process id gives the inbox socket's path and the CLI's own status;
  the transcript is found by its id on a worker, once.
- **The command line** is built from parts oso controls, never from text an agent gave:
  `claude --session-id ID --name NAME --mcp-config JSON [--append-system-prompt TEXT] [BRIEF]`.
  - `--mcp-config` names one server, `oso`: oso's own executable by absolute path, with
    `mcp --pid <oso's pid>`. The person's other MCP servers still load.
  - No permission flag is ever passed: not `--permission-mode`, not `--dangerously-skip-permissions`,
    not `--allowedTools`. A session starts in the mode the person's own settings give it, whoever
    asked for it.
  - `[sessions] claude` in `config.toml` may name the executable by absolute path; otherwise the
    login shell finds `claude` on its `PATH`.
- **How it starts (Q22):** through 0120's terminal, as the login shell would run it, so the
  person's `PATH`, `nvm` and proxies apply: `$SHELL -l -c 'exec "$0" "$@"' claude ARGS…`. The
  arguments are positional parameters, never text inside the script, so nothing in a name or a brief
  is parsed by the shell. This holds for `sh`, `bash`, `zsh`, `dash` and `ksh`; for any other shell
  (`fish`, `nu`), oso runs `claude` directly with 0120's environment and `[sessions] env`. The
  spawn goes through `oso-platform::process`, logged by name as 0120 logs it.
- **Extra environment** through 0120's host API: `OSO_SESSION=<id>`, so the bridge can name its
  session (see "The bridge and the channel").
- **The `claude` command turns the agent channel on (Q20)** when it is off, and the echo area says
  so: the person asked for a session whose `oso mcp` needs it.
- **A restricted project can host a session.** It is the person's command, as any terminal is
  (ADR 0120), and Claude Code asks its own workspace trust question. What needs `git` (worktrees, the
  branch in the list, ready for review) waits for trust.
- **When `claude` exits,** the terminal keeps its last screen, read-only, and the session becomes
  `stopped` or `failed` (see "States"). `session-resume` in that buffer resumes it.

### Spaces (Q8)

- **A space is a project** (ADR 0114's root) **and its sessions.** A worktree's space is nested under
  its main repository's space, by the claim ADR 0114 checks.
- **A space keeps its own window tree (Q8).** `space-switch` saves the frame's window tree in the
  space it leaves and shows the one it enters, as a tab would. A space entered for the first time
  shows its last session beside the last file buffer of that project. `space-zoom` toggles the
  selected window alone, as `C-x 1` followed by a restore. Preset layouts wait.
- **The modeline names the space** where it names the project.

### Restore and the fork hazard (Q2)

- **oso remembers its sessions** in `sessions` in oso's state directory, written by the saver on a
  worker when the set changes: for each, the id, name, directory, space, parent, pin and archive
  marks, and when it last changed state. No screen text and no transcript text.
- **A start of oso brings sessions back stopped.** Each is a row in the list and a terminal buffer
  that says `stopped: session-resume to continue`. No process starts, as ADR 0120 has it for
  terminals, and as opening a project never executes anything.
- **`session-resume` (`Person`)** runs `claude --resume ID` with the same command line otherwise.
  First, on a worker, it reads the registry for a live process with that `sessionId`, checking each
  entry's `pid` and `procStart` against the process table. If one is live, it refuses, naming the
  process and its directory, and offers `session-fork` instead: `--resume ID --fork-session`, which
  copies the conversation under a new id. Five seconds after a resume, the registry is read again;
  two live processes with one id give a warning in the echo area and the list, since there is no
  lock to prevent the race.
- **Sessions oso did not start** (another terminal app, another editor, a background session) are
  read from the registry and listed under their directory's space as `external`, with the
  registry's `busy` or `idle` only. oso cannot show their screen; it can mention them, message them
  through a session, and refuses to resume them while they are live.

### States (Q3, Q4, Q5)

**One taxonomy, everywhere** (list, modeline, notifications, tools), in this order of urgency:

| State | Meaning |
|---|---|
| **needs input** | a known dialog is open: `permission`, `question`, `plan`, `elicitation` (MCP), `dialog` (other known dialogs). The reason is carried. Or `startup`: a fresh start showed nothing any rule knows for 20 s ("A start that shows no prompt, as amended"). |
| **failed** | the process ended with a non-zero status or a signal oso did not send |
| **turn failed** | a native session's turn ended with an error, and the person has not seen the session since; its process runs (ADR 0165, "A failed turn, as amended"). Shown and told as failed. |
| **working** | a turn is under way |
| **ready for review** | the turn ended and the session's directory has changes since its baseline that no review has shown and that are not merged (Q5; "Merged work is not ready for review, as amended") |
| **done** | the turn ended and the person has not seen the session since |
| **idle** | the turn ended and has been seen; or the TUI waits at its prompt |
| **stopped** | not running: exited cleanly, stopped by the person, or restored |

- **Marks beside states:** `pinned`, `archived`, `external`, and an age, "waiting 12 min", since the
  state was entered. A space shows the most urgent state of its sessions.
- **Seen:** a session becomes seen once its terminal is shown in the selected window of a focused oso
  window for 2 s. Reading it through a tool does not count. Only a real turn's end makes a session
  `done`: not its start, a resume or a `/clear`.

**Where states come from (Q3):**

- **For a session oso hosts, the screen is the authority,** as herdr has it after leaving hooks:
  rules over 0120's host API, evaluated on the sessions worker, never on the UI thread.
  - The evidence: the last 40 non-empty rows of the live screen (never the person's scrolled view or
    copy mode; while the view is scrolled back, read apart from it: "A scrolled-back terminal's
    state, as amended"), the title, and OSC 9;4 progress, each with when it changed.
  - **A rule** has a state, a priority, a reason (for needs input), a region (`title`, `progress`,
    `bottom(N)`, `prompt_box`, `after_last_rule`, `above_prompt_box`), matchers (`contains`,
    `regex`, `line_regex`) combined with `any`, `all` and `not`, and an optional `hold` that keeps
    the last state while a full-screen view of the TUI is open (its transcript viewer, a picker).
  - **Needs input is strict:** only a rule that recognises a known dialog sets it. An unknown prompt
    falls back to idle, and `session-explain` says so. The one exception is a fresh start's
    wait, which only the tracker sets ("A start that shows no prompt, as amended"). No state, whatever its source, authorises
    anything: not a paste, not an answer, not an action of an agent.
  - **Debounce:** working to idle without a visible idle sign needs 3 matches 100 ms apart, at most
    700 ms; a session's first 3 s are a grace period with no transitions but to needs input.
  - **While echo is off,** rows are withheld (ADR 0120); the state keeps its last value and the
    reason says `echo off`.
- **The process** gives failed and stopped: its exit status from the terminal's thread.
- **The registry's `status`** gives `busy` or `idle` for external sessions only. For hosted ones it
  is not mixed into the state; `session-explain` shows it beside the rule's verdict, as a check.
- **No hook reports state.** Neither does OSC 7501, a draft that nothing current emits.

**The rules file (Q4):**

- **Rules ship with oso** (`claude.toml`, compiled in) **and can be overridden** by
  `agent-rules/claude.toml` in oso's configuration directory, read as `config.toml` is
  ([ADR 0110](0110-adr-0108-as-built.md)): on the config thread at start and when it changes, through
  `privacy::who_can_change`, at most 256 KiB, refused when anyone else can change it. A rule in the
  local file replaces the bundled one of the same name; `disable = true` removes one.
- **Never from a project,** and never fetched: a repository cannot change what oso tells the person
  about an agent working in it. oso has no network code, so a fix for a new TUI is the local file
  first and a release after.
- **Patterns use the `regex` crate,** compiled once per load with a size limit of 1 MiB each; a rule
  that fails to compile is skipped and named in `*Messages*`.
- **`session-explain` (`Look`)** shows, in `*Session explain*`, the state, the matched rule and its
  source (bundled or local), the region text it matched, the debounce, the registry's status, and a
  fallback reason when no rule matched. `session-explain-file` explains a saved screen text, for
  writing a rule. Region text is the session's screen, so the buffer is the person's only: the
  channel cannot read it unless that terminal allows agent reads.
- **Tests** check the engine with synthetic rules and the bundled rules against recorded, scrubbed
  screens of the TUI; a new TUI's screens are added as fixtures when a rule changes.

**Ready for review (Q5)** reuses ADR 0122's session baseline: when a turn ends in a trusted
project, the worker asks `git diff --quiet <baseline>` against a fresh snapshot of the working tree;
changes make the session `ready for review` until a review of that session is opened. In a
restricted project the state is not used. Changes already merged do not make it ready for review,
and a listing or a removal that finds them merged ends it ("Merged work is not ready for review, as
amended").

### The seams to ADR 0122

- **Deliver:** a message for a session goes as the person's bracketed paste into its terminal (see
  "The person sends to a session").
- **Turns:** "a turn ended" is a transition from working to needs input, done or idle, after the
  debounce. "A tool that writes finished" is not given; ADR 0122's own watching covers it.
- **Sessions:** a session started in a trusted project takes its baseline on the worker before
  `claude` spawns, waiting at most 2 s, after which it spawns and the baseline follows. The review an
  agent's tools act on is its session's, named by the bridge. (Changed by ADR 0136, "Step 4a, as
  built": a session whose trusted root was put in another's place since oso found it does not
  start; the person trusts the directory there again with `trust-project`.)

### Seeing what needs you (Q6, Q7, Q9, Q10, Q11, Q12)

- **`*Sessions*` (Q6)** is an internal buffer: sessions grouped by state, needs input first, then
  failed, working, ready for review, done, idle, stopped; pinned sessions first within their group;
  sessions nested under the session that started them, a parent row saying "2 nested need input".
  Each row: state mark, name, space, branch (trusted projects only), age, and the recap.
  - `sessions` shows it in a side window 32 columns wide at the frame's left, which `C-x o` and
    `other-window` skip and which never becomes selected by a session's own commands; `sessions`
    again hides it. Keys: `RET` show, `n`/`p`, `TAB` fold, `g` refresh, `s` group by state or by
    space, `P` pin, `A` archive, `r` resume, `k` stop, `w` new worktree session, `e` explain.
  - **`session-switch`** is the same list in a completion float ([ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md)),
    with filters by state and search over names, spaces, branches and directories.
- **The global mark:** the selected window's modeline shows `⚠ 2` while two sessions need input, and
  `● 3` while three are done or ready for review. `session-next-waiting` shows the session that has
  needed input longest; `session-next-done` the oldest done.
- **Session buffers** show their state in their modeline, with the reason and the age. A session not
  shown that becomes `needs input` or `failed` blinks its mark three times, then stays; no timer runs
  for a state that does not change.
- **Keys (Q7):** the prefix `C-x a`, which stays oso's inside a terminal (ADR 0120's semi-char mode
  keeps `C-x`): `C-x a c` `claude`, `C-x a s` `sessions`, `C-x a b` `session-switch`, `C-x a n`
  next waiting, `C-x a d` next done, `C-x a j` `space-switch`, `C-x a z` zoom, `C-x a w` worktree
  session, `C-x a o` the repository's overview, `C-x a r` resume, `C-x a e` explain, `C-x a m`
  send to session, `C-x a @` mention.
- **The recap (Q12)** is one line, at most 80 characters, from deterministic signals only, no model
  call: for needs input, the dialog's question line; for working, the TUI's status line (its
  spinner's text); otherwise the title. It is cleaned as 0120 cleans a title. It is screen text, so
  the session tools give it to an agent only for a terminal that allows agent reads.

**Notifications (Q9, Q10, Q11):**

- **When (Q10):** a session enters needs input, done, ready for review or failed, is not shown in a
  focused oso window, and is still in that state 1 s later. Each kind has its toggle in
  `[sessions.notify]`: `needs_input`, `done`, `failed` on by default, `ready_for_review` off. Several
  within 2 s are one notification ("3 sessions need input").
  - Amended 2026-12-19 (the author, through the orchestrator): a native session's conversation is
    shown in any window of the frame, selected or not, as it says itself that it waits (ADR 0308, "A
    request in the row"). A terminal's session is shown in the selected window, as built.
- **How (Q9):** a new module, `oso-platform::notify`, with one function, `attention(kind, title,
  body)`:
  - **In oso always:** the modeline mark and an echo-area line naming the session.
  - **macOS:** a Dock bounce (`requestUserAttention`, which oso's window layer already calls), once
    for done and repeated until oso is focused for needs input. Banners in Notification Center need
    `UNUserNotificationCenter`, which works only for an app bundle, so they come when oso ships as
    one, through `objc2-user-notifications` (a new dependency, step 3 or later).
    - Erratum (2026-11-28, [ADR 0187](0187-oso-starts-as-a-macos-app.md)): oso ships as an app
      bundle from ADR 0187; banners do not come with it, but are still a later step, which needs
      `objc2-user-notifications` and is asked first.
  - **Linux:** the window's urgency hint, through oso's window layer. Desktop banners over D-Bus
    wait, as they need either a D-Bus crate or a process per notification.
  - Text in a notification is the session's name and its state, never screen text.
- **Focusing oso** after a notification shows the session it was about, as herdr's
  `open_notification_target`: `session-next-waiting` does it with one key.

### Worktree sessions (Q13, Q14, Q15, Q16)

All of this needs a trusted project ([ADR 0011](0011-git-integration.md)): `git worktree add`
runs the repository's hooks. Every `git` and `gh` call runs on a worker, through
`oso-platform::process`, with `GIT_TERMINAL_PROMPT=0`, a time limit of 10 s each, and nothing
fetched.

- **Where (Q13):** `<repo>/.claude/worktrees/<slug>`, the slug made from the branch as herdr makes
  it (lowercase, `/` to `-`, other characters dropped, at most 64 bytes). This is where Claude Code
  and the previous setup put them, so a repository's ignore files already cover it.
- **`session-worktree` (`Person`, `C-x a w`)** asks for a branch (completing local branches; a new
  one starts at `HEAD`, or at a base given with a prefix argument) and a brief, written in a buffer
  `*Brief*` and sent with `C-c C-c`. It creates the worktree, copies `.worktreeinclude`'s files,
  opens its space nested under the repository, and starts a session with the brief as its first
  prompt. A branch already checked out elsewhere is refused.
- **The brief** gets a header and hand-off facts, as the previous setup's:
  - "You are in a git worktree of REPO at PATH, on branch B from BASE. This work was handed to you by
    session NAME; report back with SendMessage (to: NAME)." The report-back line appears only when
    the starting session is live and has a name. It goes on "If SendMessage finds no NAME, oso
    may be restarting it: send again in a minute." (ADR 0176, part O-2). *As amended by
    [ADR 0255](0255-what-oso-tells-claude-says-why-and-drops-rituals.md):* the report-back line
    says what a report holds, "what you finished, what is left, and anything in oso or the
    environment that stopped you", and the transcript's path is followed by its size.
  - The starting session's transcript path, its plan files if any, and `git status --porcelain` of
    its uncommitted changes, which did not come along.
  - The files it touched, read from its transcript on the worker, when the transcript parses; else
    the line is left out. The transcript is undocumented, so this is best effort.
  - The brief and facts are at most 64 KiB, passed as one argument.
- **`.worktreeinclude` (Q16)** is honoured as Claude Code honours it: a file in the main checkout
  that matches its patterns (gitignore syntax, read with the `ignore` crate already used by the
  walker) *and* that git ignores is copied into the new worktree. Regular files only, no links
  followed, nothing outside the repository, at most 1,000 files and 256 MiB, mode kept. A
  repository that has no `.worktreeinclude` copies nothing.
- **Two sessions in one directory:** starting a session where a live one already runs (hosted or
  in the registry) warns, "Another session runs in this directory. A worktree keeps their changes
  apart: w for a worktree, RET to go on", and does not refuse.
- **`worktree-list` (`Look`)** shows, for each linked worktree of the repository: path, branch,
  dirty and untracked counts, whether the branch is merged and how that was found, the sessions in
  it and their states, sessions of other projects whose directory is in it, oso buffers in it with
  unsaved changes, its space, and whether `worktree-remove` would accept it or why not.
- **`worktree-remove` (`Person`)** removes a worktree only when every check holds, run on the worker
  in this order:
  1. it is a linked worktree of this repository, not the main one;
  2. `git status --porcelain --untracked-files=all` is empty;
  3. no oso buffer under it has unsaved changes, and no `*Brief*` for it is unsent;
  4. no session in it is working, needs input or has a background task, and no external session's
     directory is in it;
  5. its branch is merged: either the reflog shows a commit made on the branch and its tip is an
     ancestor of `refs/remotes/<remote>/{main,master,develop}` or of the remote's `HEAD`; or `gh pr
     list --head BRANCH --state merged --json` shows a merged pull request into such a branch whose
     merge commit contains the tip, which covers squash merges. No remote, or no `gh` when ancestry
     is not enough, refuses.

  Then it stops the idle sessions in it, closes its space, and runs `git worktree remove PATH`,
  never `--force`; once git removed it, its sessions are archived ("Removal archives its
  sessions, as amended"). **It never deletes the branch.** The person's command asks first; the question
  names what git ignores and will be deleted with it (`target/`, `node_modules/`,
  `.claude/settings.local.json`). An agent's `worktree_remove` does not ask (Q14), and its reply
  names the same.
- **Steering Claude away from its own worktree tools (Q15):** Claude's `EnterWorktree` and a `Bash`
  `git worktree add` bypass oso's sessions and spaces. oso cannot intercept a tool call of the
  hosted TUI. When the person turns on `[sessions] steer_worktrees = true`, a session oso starts
  gets, through `--settings`, a `PreToolUse` hook for `EnterWorktree` and `Bash` that denies with a
  reason ("use the oso tool start_worktree_session; it makes the worktree, a space and a session")
  when the call is `EnterWorktree` or its command contains `git worktree add`. The hook is `oso hook
  deny-worktree`, oso's own executable, reading the hook's JSON from stdin and starting nothing.
  Nothing is written into Claude Code's settings files, and it is off until the person sets it.
  The MCP server's instructions say the same in words.

### Messages between sessions (Q17, Q18)

- **Agents message each other with the CLI's own `SendMessage` and `ListAgents` (Q18).** oso
  relays nothing, adds no transport and holds no token: it never reads the registry's `*.key`
  files. The CLI's own protections apply: its inbound setting, its rate limits, and its rule that
  a message cannot answer a permission prompt.
- **What oso adds:**
  - `session-mention` (`C-x a @`) completes the live sessions, hosted and external, from the
    registry, and inserts `@NAME`: as the person's bracketed paste into a session's terminal, or as
    text into an oso buffer such as `*Brief*`. Duplicate names get the CLI's own suffix.
  - **Incoming messages** show in the receiving TUI as `› Message from @NAME: …`. A rule of kind
    `message` matches that line; `@NAME` becomes a link (0120's links) that shows that session, and
    the receiving session's row says "message from NAME" until seen.
  - **The report-back address** in briefs (above).

### The person sends to a session (Q17)

- **A bracketed paste into the session's terminal (Q17),** as ADR 0122 delivers review comments:
  cleaned as 0120 cleans any paste, and **not submitted**. The person reads it in the TUI's input
  box and presses Enter. It is the person's typing, from the person's command. (Two exceptions:
  a review's question the person confirmed, ADR 0163, and oso's own `/add-dir PATH` for a
  trusted repository of an orchestrator's space, [ADR
  0185](0185-an-added-repository-is-given-to-the-orchestrator-without-asking.md).)
- **Refused while the session needs input:** a paste into a permission dialog could choose an
  option. The echo area says "NAME is asking for permission; answer it first".
- **`session-send` (`Person`, `C-x a m`)** sends the region, or with no region asks for a note in
  the minibuffer, to a session picked by completion (default: the session of this space shown last).
- **Context forms,** built on the UI thread from the buffer as pure functions, then pasted:
  - `@region`: the path relative to the session's directory, the lines, and the text in a fence
    longer than any run of backticks in it;
  - `@file:L-L`: the path and line range only, which Claude Code reads itself;
  - `@diagnostics`: the language server's diagnostics for the buffer or the region (M4), as
    `path:line: severity: message`;
  - `session-fix-error` (`Person`): the diagnostic at point, its 20 lines around, and "Fix this
    error.".
  - A buffer that may hold secrets sends its path and lines, never its text. At most 256 KiB.

### The bridge and the channel (Q19, Q20, Q21)

- **The bridge knows its session:** `oso mcp` passes `OSO_SESSION` when it connects. The channel
  believes it only if the bridge's parent or grandparent process is that session's `claude`, whose
  process id oso holds as its child, so the id cannot be reused while oso has not reaped it.
  Otherwise the connection has no session, as an outside one.
- **A bridge of a session oso started connects without the question (Q19),** since the person
  started that session with that MCP configuration. The modeline's `Agent` mark and `*Agent*` log
  it as any connection. A bridge from any other process asks as ADR 0085 has it.
- **Session tools,** in `oso mcp`, each a channel method with its reach. Read tools answer while
  the channel waits for the person, as `state` does.

| Tool | Reach | What it does |
|---|---|---|
| `session_list` | Look, read-only | id, name, space, directory, state, reason, age, pin, parent, `external`; the recap only for a terminal that allows agent reads; never the asking session's own transcript path |
| `session_state` | Look, read-only | one session's fields above, and the review it has (ADR 0122) |
| `session_transcript` | Look, asks (Q21) | the last turns of a session's transcript: prompts and replies as text, no tool inputs or results, at most 64 KiB |
| `session_search` | Look, asks (Q21) | a regex over prompts and replies of this repository's transcripts, at most 50 hits of 200 bytes |
| `session_start` | Change, asks | a new session in this project, or `start_worktree_session` below |
| `start_worktree_session` | Change, asks | a branch, an optional base and a brief: as `session-worktree`, nested under the caller |
| `worktree_list` | Look, read-only | as `worktree-list` |
| `worktree_remove` | Change (Q14) | as `worktree-remove`: no question once every check holds; refused with the failing check otherwise |
| `session_stop` | Change, asks | `SIGTERM` to the session's `claude`, `SIGHUP` to its group after 5 s |
| `session_archive` | Change, asks | stops it if running, hides it from the list; its worktree is kept |
| `merge_branch` | Change, asks | `git merge --no-edit BRANCH` into the caller's worktree, which must be clean; on conflict, leaves the conflict and lists the files |
| `session_rename`, `session_pin`, `session_mark_read` | Change | metadata only |

- **"Asks" is an `Agent:` question** under ADR 0085's rules (keyboard only, after 500 ms with no key,
  `C-g` refuses). It names the caller and says what will run: `Agent: let session api-fix start a
  session in worktree .claude/worktrees/x on new branch x from main, with a brief of 42 lines (? to
  read it)? (y or n)`. `?` opens the brief in a read-only buffer. **The process starts on the
  person's `y`, as the person's act.** No tool asks to run anything in a terminal, to type, or to
  answer a prompt.
- **What no tool does:** answer or dismiss any session's dialog; send keys or text to a terminal;
  read terminal rows the person did not allow; pass a permission flag; trust a project; push; delete
  a branch; `--force` anything; edit `config.toml`, `trusted-projects`, `agent-rules/` or Claude
  Code's settings files; read the registry's `*.key` files. A tool acts only on sessions and
  worktrees of the caller's repository, and never stops or archives the caller itself.
- **The loop guard:** a session may cause at most 20 effectful tool calls (every "asks" and
  `Change` tool above, `worktree_remove` included) since the person last typed in its terminal; past that, each is refused with
  "waits for the person to type in this session". A `n` or `C-g` refuses the same tool with the same
  target from that session for 60 s, without asking again, and the reply says the person refused it.
- **Never route around a denial:** the MCP server's instructions say that a refused tool is the
  person's decision, not an obstacle, and that the agent must not reach the same effect another way
  (a `Bash` `git worktree add`, `claude` in a shell, `git push`).
- **Agent-requested sessions cost the person a question each,** so twenty parallel threads are twenty
  questions; batching them is left for later (see Projects).

### Projects, light (Q23)

A **project** in Desktop's sense, without a coordinator model:

- **The overview:** `*Sessions*` filtered to one repository (`C-x a o`), with its worktree sessions
  nested, grouped by state.
- **Project instructions:** `project-instructions` (`Person`) edits a file oso keeps in its state
  directory for the repository (by its root's device and inode, as `trusted-projects` keys trust),
  at most 16 KiB. Each session oso starts in that repository or its worktrees gets it through
  `--append-system-prompt`. It is never read from the repository itself; `CLAUDE.md` already is.
- **Shared memory** is Claude Code's own: its auto memory is kept per repository, so worktree
  sessions share it. oso adds nothing; step 7 checks that on the current CLI.
- **Nesting:** a session started by another, through `start_worktree_session` or `session_start`,
  or from a session's space by the person, records that parent and is listed under it.
- **A coordinator is just a session** that uses the tools above. Deferred: a coordinator that routes
  the person's messages to threads, suggested-thread cards with "start all", pull-request next-step
  buttons, a "landing" state, archiving after a week, the files threads produced, scheduled
  sessions, and anything cloud or remote.

### Code, crates and layers (Q24)

- **No new crate (Q24).** A new module, `sessions`, in the tip crate, beside `channel` and
  `project`, with submodules for the registry, the rules engine, states, worktrees, spaces and
  briefs. The rules engine is plain functions over text and gets a fuzz target. `layers.txt` gains
  `sessions` in `[oso]`, below `app` and beside `commands`, using `channel`, `project` and `walk`.
- **`oso-platform` gains `notify`,** a new public module (this ADR is its record), and
  `process::start_time(pid)` for the registry's liveness check (`proc_pidinfo` on macOS,
  `/proc/<pid>/stat` on Linux).
- **`oso-core`'s frame** gains saving and restoring a window tree, for spaces, and a window flag that
  `other-window` skips, for the side window. No new module.
- **One sessions worker thread,** `oso-sessions`, holds the registry poll, the rules, the transcript
  reads and the queue of `git` and `gh` jobs (at most 2 at once) (see Step 4, as built: the queue
  is a pool beside the worker). It sends the UI thread only
  changes: a session's state, a list row, a finished job.

### Cost

| What | Budget |
|---|---|
| UI thread while no session changes state | nothing: no timer, no redraw |
| UI thread per state change | ≤ 0.5 ms, including the list's rows |
| Registry poll on the worker | one `stat` of the directory a second; files re-read only when changed, at most 256 files of 64 KiB |
| Rules per session on the worker | ≤ 0.2 ms an evaluation, at most 10 a second, only after the screen or title changed |
| 20 working sessions | ≤ 5% of one core on the worker |
| `worktree-list` for 20 worktrees | first rows ≤ 1 s; each `git` call ≤ 10 s or abandoned |
| Transcript tail read | the last 1 MiB of the file at most |
| `session_search` | ≤ 2 s over 1 GiB of transcripts, pre-filtered by bytes before parsing lines |
| Memory | ≤ 8 KiB a session, plus the worker's 40 rows a session |

New `just perf` flows: 20 hosted sessions printing at once (UI thread per frame stays within ADR
0120's budget), and a state change to photon.

## Steps

One pull request each. Each step updates the docs it changes.

1. **Sessions:** `claude`, identity, the command line, the login-shell start, the registry reader and
   liveness, restore stopped, `session-resume` and `session-fork` with the fork check, the bridge's
   session and its connection rule, and ADR 0122's seams. Unit tests with a fake `claude`.
2. **States:** the rules engine and its fuzz target, the bundled rules and recorded screens, the
   local file and its reload, `session-explain`, the debounce, the taxonomy, seen, ready for review,
   the modeline marks, `session-next-waiting`.
3. **Attention:** `*Sessions*`, the side window, `session-switch`, spaces and their window trees, the
   recap, `oso-platform::notify`, the keys, end-to-end flows and `just perf` flows.
4. **Worktrees:** `session-worktree`, briefs and hand-off facts, `.worktreeinclude`, the
   shared-directory warning, `worktree-list`, `worktree-remove`, and the steering hook.
5. **Sending:** `session-send`, the context forms, `session-fix-error`, `session-mention`, incoming
   message links.
6. **Agent tools:** the session tools, their questions, the loop guard, the 60 s refusal, the
   server instructions.
7. **Projects, light:** the overview, project instructions, nesting, and the check of shared memory.

Step 3 may add `objc2-user-notifications`, through the `add-dependency` skill first, only if oso
ships as an app bundle by then. No other step adds a dependency: `toml`, `regex` and `ignore` are
already used.

## Questions

For the author, the recommended option first. Each is answered on its own.

### Sessions

1. **How oso learns a session's identity.**
   (a) oso makes the id and passes `--session-id` and `--name`; the registry, by the child's process
   id, gives the socket and status. Documented flags, no hook, known before the CLI writes anything.
   (b) A `SessionStart` hook reports the id and the transcript's path, as ADR 0031 planned.
   Documented too, but a hook must be installed, and a resume or `/clear` changes what it reports.
   (c) The registry alone, by process id. Nothing to pass, but undocumented, and a changed file
   format loses every session's identity.
2. **Restore and resume.**
   (a) Sessions come back stopped; `session-resume` checks the registry and refuses a live session,
   offering a fork (`--fork-session`). Nothing starts by itself; the race left by the CLI's missing
   lock is narrowed and warned about.
   (b) Resume them all when oso starts, staggered, as herdr does. Back where you were at once, but a
   start of oso runs programs, against ADR 0120's rule, and races any copy still running elsewhere.
   (c) Like (a), but a live session may be resumed after a `y`. Lets the person override; a wrong
   `y` forks the conversation silently.

### States

3. **Where a hosted session's state comes from.** The key decision.
   (a) The screen: local-overridable rules over rows, title and OSC 9;4, as herdr does now; the
   process for failed and stopped; the registry's status only for external sessions. One authority
   per session. Breaks when the TUI changes until a rule is fixed, which the local file and
   `session-explain` make a same-day fix.
   (b) Hooks for prompts, tools, permissions and `Stop`, as ADR 0031 planned. Documented and exact
   when they fire, but herdr left them after stale states (subagents' `Stop`, interrupts, cancelled
   permissions), and they need an install step.
   (c) `claude agents --json`, polled. Documented with a `waitingFor` reason, but it covers only
   background sessions, which a session in a terminal is not, and costs a process per poll.
   (d) Screen and hooks combined, the newest winning. More evidence, but two authorities disagreeing
   is how the stale states arose.
4. **The rules file.**
   (a) Bundled rules plus a local override file beside `config.toml`, reloaded on change, never read
   from a project; `session-explain` shows what matched. A TUI change is fixed locally the same day.
   (b) Bundled only. Simpler, but every TUI change waits for a release of oso.
5. **"Ready for review".**
   (a) The turn ended and the directory changed since the session's baseline (ADR 0122), until a
   review of it is opened. Deterministic and local; trusted projects only, and one `git diff` per
   turn's end.
   (b) A pull request is open for the branch (`gh`), as Desktop. Matches a PR workflow; misses work
   not yet pushed, and calls `gh`.
   (c) No such state; done and idle only. Simplest; a finished session with changes looks like one
   with none.

### Seeing what needs you

6. **The sessions list.**
   (a) `*Sessions*` in a 32-column side window that `C-x o` skips, plus `session-switch` as a
   completion float. The previous setup's sidebar, always in view; needs a skip flag on windows.
   (b) The float and an ordinary `*Sessions*` buffer only. No new window kind; nothing in view while
   working.
7. **The prefix key.**
   (a) `C-x a`. Works inside a terminal, since 0120 keeps `C-x` oso's; Emacs uses it for abbrevs,
   which oso does not have.
   (b) `C-c c`, as the previous setup. Familiar, but inside a terminal 0120 sends `C-c c` to the
   program, so session keys would not work from a session.
   (c) A Hyper chord. Free everywhere, but only where the keyboard has Hyper.
8. **Spaces and windows.**
   (a) Each space keeps its own window tree, swapped by `space-switch`, with zoom; preset layouts
   later. The previous setup's model without a tab bar; `oso-core` learns to swap a frame's tree.
   (b) No layouts: a space is a group in the list, and switching shows the session in the selected
   window. Less to build; the person rebuilds splits by hand.
   (c) The six preset layouts too. Parity; more to build before it is known which ones are used.
9. **OS notifications.**
   (a) `oso-platform::notify`: Dock bounce on macOS and the urgency hint on Linux now; banners when
   oso is an app bundle (`objc2-user-notifications`, a new dependency then). No process per
   notification; no banner text until then.
   (b) Banners now through `osascript` and `notify-send`, run through the process module. Banners
   at once, but a process per notification, text quoted into AppleScript, and a click opens Script
   Editor, not oso.
   (c) Inside oso only. Nothing new; nothing reaches the person away from oso.
10. **When to notify.**
    (a) A session not shown in a focused oso window, still in the state after 1 s; needs input,
    done and failed on, ready for review off; bursts in 2 s merged. Desktop's and herdr's rule.
    (b) Also for a session shown, when no key reached oso for 2 minutes. Catches a person away from
    a focused window; more notifications while reading.
11. **The modeline count.**
    (a) In the selected window's modeline: `⚠ N` needs input, `● N` done or ready for review.
    (b) Needs input only. Quieter; done sessions are found only in the list.
12. **The recap line.**
    (a) From the screen and title only: the dialog's question, the status line, or the title. No
    model call, nothing written to disk; shown to agents only where the terminal allows reads.
    (b) The last reply's first line from the transcript. Says what was done, not what is happening;
    the transcript is undocumented.
    (c) None. Nothing to break; rows show only the state.

### Worktrees

13. **Where worktrees go.**
    (a) `<repo>/.claude/worktrees/<slug>`, as Claude Code and the previous setup. Ignored already;
    inside the repository, so a recursive search outside oso can see them.
    (b) A directory outside the repository, as herdr's `~/.herdr/worktrees/<repo>/<slug>`. The
    repository stays clean; paths differ from what Claude Code makes.
14. **`worktree_remove` from an agent.**
    (a) Asks each time, after every check. A removal deletes ignored files for good.
    (b) No question once every check holds, as the previous setup. Faster cleanup; an agent deletes
    `target/` and `node_modules/` without the person seeing.
15. **Steering Claude away from `EnterWorktree` and `git worktree add`.**
    (a) A `PreToolUse` hook passed per session with `--settings`, only when the person sets
    `[sessions] steer_worktrees`; nothing written into Claude Code's settings. Explicit and
    reversible; only sessions oso starts get it.
    (b) `oso integration install claude` writes the hook into Claude Code's user settings after
    showing the change, as ADR 0031 planned. Covers sessions started anywhere; edits the person's
    settings file.
    (c) Words only, in the MCP server's instructions. No hook; in auto mode Claude may still make a
    worktree oso does not know.
16. **`.worktreeinclude`.**
    (a) Honoured as Claude Code does: files both matched and ignored are copied, with caps and no
    links. Worktrees get `.env` and local settings; secrets are copied to a second place.
    (b) Ignored. Nothing copied; a new worktree may not build or run until the person copies files.

### Messages

17. **How the person's text reaches a session.**
    (a) A bracketed paste into its terminal, not submitted, refused while it needs input. The
    person's own typing; seen before Enter; no undocumented format.
    (b) The CLI's inbox socket. Arrives as a message even while the session works; it is labelled
    as from another session, so it cannot count as the person's consent, its line format is not
    documented, and the token file must be read.
18. **How agents message each other.**
    (a) The CLI's own `SendMessage` and `ListAgents`; oso relays nothing and adds mentions, links
    and report-back lines. The CLI's own limits apply; oso cannot count those messages.
    (b) Also an oso `session_send` tool writing to the inbox socket. oso could count and log
    messages; a second path to keep in step with an undocumented format.

### The bridge and tools

19. **A bridge's connection question.**
    (a) A bridge whose parent is a `claude` oso started connects without the question; others ask.
    Amends ADR 0085; twenty sessions do not mean twenty questions.
    (b) Every connection asks, as ADR 0085 has it. No change; a question per session started.
20. **The channel and the `claude` command.**
    (a) `claude` turns the channel on when it is off, and says so. One command for the common case.
    (b) It asks first. One more question.
    (c) It leaves the channel alone; `oso mcp` fails until the person runs `agent-channel-start`.
21. **Reading other sessions' transcripts and searching them.**
    (a) Asks once per connection, then allowed for it; prompts and replies only, never tool inputs
    or results, capped. A transcript holds what the agent read, secrets included, mostly in tool
    results.
    (b) No question: it is `Look`. Simplest; any session reads every other's conversation.
    (c) Not offered. Safest; "what did that session decide" needs the person.

### Projects and structure

22. **How `claude` starts.**
    (a) Through the login shell, `$SHELL -l -c 'exec "$0" "$@"'` with positional arguments; other
    shells run `claude` directly. The person's `PATH` and tools apply; no argument is parsed by the
    shell.
    (b) `claude` directly, with 0120's environment and `[sessions] env`. No shell; the person's
    shell setup (version managers, proxies) is missing unless copied into `config.toml`.
23. **Projects.**
    (a) The light version: a repository overview, instructions kept by oso and passed with
    `--append-system-prompt`, Claude Code's own memory, and nesting; a coordinator is just a session
    with the tools. Useful now; Desktop's routing and suggested threads wait.
    (b) Deferred to after M4. Less now; sessions are not grouped by what started them.
24. **Where the code lives.**
    (a) A `sessions` module in the tip crate, `oso-platform::notify`, and small additions to
    `oso-core`'s frame. No new crate; the tip crate grows.
    (b) A new crate, `oso-sessions`, between the tip crate and `oso-core`/`oso-platform`, for the
    registry, rules and worktree checks. Isolated and faster to test; a new crate and edge, and the
    terminal host API stays in the tip crate anyway.

### Dependencies (for the `add-dependency` skill, not decided here)

- `objc2-user-notifications` for banners on macOS, only once oso ships as an app bundle (Q9 a).
- Nothing else: `toml`, `regex` and `ignore` are already dependencies of the tip crate, and the
  UUID comes from `oso_platform::random`, which reads `/dev/urandom`.

## The author's choices

The author answered every question on 2026-11-13, through the coordinator: (a) for each, but Q14.

- **Q14: (b).** An agent's `worktree_remove` asks no question once every check holds, as in the
  previous setup. The checks themselves are unchanged: clean, nothing unsaved or unsent, no busy
  session, the branch merged, never `--force`, never the branch. The reply names the ignored files
  deleted with the worktree. The person's own `worktree-remove` still asks.
- The rest, as recommended: oso's own id with `--session-id` and `--name` (Q1); restore stopped,
  refuse a live resume, offer a fork (Q2); state from screen rules (Q3) with a local override and
  `session-explain` (Q4); ready for review from the baseline (Q5); the side window and the float
  (Q6); `C-x a` (Q7); a window tree per space and zoom (Q8); Dock bounce and urgency now, banners
  with an app bundle (Q9); notifying only for sessions not shown, after 1 s (Q10); `⚠ N` and `● N`
  (Q11); recaps from the screen and title (Q12); `<repo>/.claude/worktrees/<slug>` (Q13); the
  per-session steering hook behind `[sessions] steer_worktrees` (Q15); `.worktreeinclude`
  honoured (Q16); a bracketed paste, not submitted (Q17); the CLI's `SendMessage` (Q18); no
  question for a bridge of a `claude` oso started (Q19); `claude` turns the channel on (Q20);
  transcripts asked once per connection (Q21); the login shell (Q22); the light projects (Q23); a
  `sessions` module and `oso-platform::notify`, no new crate (Q24).

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- [ADR 0031](0031-claude-code-integration.md), "Hooks: SessionStart reports the session ID and
  transcript path. Other hook events report state": the id is oso's own, passed with
  `--session-id`; state comes from the screen; no hook reports state. "OSC 7501 status sequences":
  not used. "Hook installation is explicit: `oso integration install claude`": the one hook oso
  offers is passed per session with `--settings`, when the person sets `[sessions]
  steer_worktrees`; nothing writes Claude Code's settings files.
- [ADR 0085](0085-agent-channel-and-oso-mcp.md), "Each new connection asks the person": except a
  bridge whose parent is a `claude` oso started. "anything that spawns a process" is `Person`: a
  session tool may ask the person, and the process starts on the person's `y`. "A channel action
  never starts a process by itself": except an agent's `worktree_remove`, which runs `git worktree
  remove` without a question once every check above holds (Q14). "At most 2 clients": a hosted
  session's proven bridge is outside the 2 (the author's choice, see "Step 1, as built").
  Step 6a ("Step 6, as built"): "anything that spawns a process" is `Person` and "A channel
  action never starts a process by itself": also except an agent's `worktree_list`, which runs
  git and `gh` with no question in a trusted project. "10 s for the UI to reply": a session tool
  that asks the person holds its reply with no time limit, until they answer or the client goes,
  and a worktree listing or removal holds it for at most 65 s.
- [ADR 0122](0122-agent-review.md), "Turns: … with ADR 0121, the Stop and PostToolUse hooks": a turn's end is the state's
  transition; a write tool's end is not given.

## Step 1, as built

Step 1 was built on 2026-11-13, after step 2 and on ADR 0120 step 4a's terminal. The author
answered its questions through the coordinator, (a) for each, and the coordinator approved these
points:

- **A hosted session's bridge does not count toward the channel's cap of 2 connections (the
  author's choice, 2026-11-13).** Each session's `oso mcp` keeps its connection open for its
  life, so with ADR 0085's cap a third session would get no oso tools. The rule:
  - A connection proven to be a hosted session's bridge is let in without the question and
    outside the cap.
  - Each session holds at most one such connection; a second claim of the same session asks as
    any connection does, and counts.
  - The rate limits stay for every connection: 30 requests a second, 60 connections and 10
    questions a minute.
- **The proof is the parent only, not "parent or grandparent".** A one-time run of the real CLI
  (2.1.322) showed that `claude` starts a stdio MCP server itself, with no process between. So a
  claim is believed only if the connecting process runs oso's own program, its parent is the
  `claude` that oso holds as its child (its process id from the terminal's start until it is
  reaped), the id it claims is that session's, the session's terminal has not ended, and no other
  connection holds that session. It is one pure function, `sessions::bridge::admit`, and the UI
  thread decides with it (`Event::Claims`). The same run showed that both `claude`'s environment
  and the configuration's `env` reach the server, and that the `oso` server given with
  `--mcp-config` is the one started. (Amended by [ADR 0341](0341-agent-drivers-per-session.md),
  section 7, the author, 2026-12-24: this is Claude's proof. Another driver may state that its
  bridge is started by a server of its own; the process judged is then exactly the parent's parent.)
- **The claim:** `oso mcp` reads `OSO_SESSION` and sends it as `{"session": ID}` in its first
  request, `version`, at most 64 bytes. A claim that fails proof is dropped, and the connection
  asks and has no session. (Amended 2026-11-29: a bridge's connection at MCP's `initialize`
  also says `"early": true`, and is refused at once instead of asking; see "A bridge slot is
  kept for its first process, as amended". Amended 2026-12-14: the process the slot is bound
  to need not run oso's own program by its path; see the same section.)
- **The command line** uses `--flag=value` for every option, and `--` before a brief, since
  `--mcp-config` takes several values and would take a brief as one. A fork passes oso's new id
  with `--session-id`, which the CLI accepts only together with `--fork-session`. A test keeps the
  line to these flags only.
- **The login-shell wrapper** is `SHELL -l -c SCRIPT PROJECT CLAUDE ARGS…` for a shell whose file name is
  `sh`, `bash`, `zsh`, `dash` or `ksh`; tests run it through each one installed, with `$(…)`,
  backticks, `;`, newlines, quotes, a leading `-` and non-UTF-8 bytes in the arguments. The
  script runs `[sessions] claude` as given. Else it looks for `claude` on the `PATH` the login
  shell set, as oso's own look does when the shell is not one of these: only in absolute
  entries, and in none inside the session's directory or its project (`-` for none), compared
  with links resolved (the project since `session-adopt`'s fix round).
  The shell is ADR 0120's: `[terminal] shell`, then `$SHELL`, then the account's, then `/bin/sh`.
- **The registry reader** (`sessions::registry`) reads only names of the form `<digits>.json` in
  `$CLAUDE_CONFIG_DIR/sessions`, else `~/.claude/sessions`: at most 256 files of 64 KiB, opened
  without following a link, and only the reading user's. oso never reads the `*.key` files.
  Whether a session runs cannot be told, and a resume is refused with the fork offered, when the
  directory has more entry files than are read, when oso's `CLAUDE_CONFIG_DIR` is not an
  absolute path, or when there is no home. A
  process is live if `process::start_time` of its pid is within 2 s of the entry's `procStart`
  (the start as C `ctime` text in UTC), or, when that does not parse, within 10 s of `startedAt`
  (ms since the epoch). A process whose start cannot be told counts as live, so a resume is
  refused rather than risked: an entry with neither field, and a pid the system gives no start
  time for, though it may run. Step 1 reads it only before and 5 s after a resume; the poll comes
  with step 3's list.
- **`oso-platform` gained `process::start_time(pid: u32) -> io::Result<Option<SystemTime>>`,**
  with 3 `unsafe` blocks, each with its `// SAFETY:` comment: `proc_pidinfo` and reading its
  result on macOS, and `sysconf(_SC_CLK_TCK)` on Linux. `Ok(None)` is no such process; an error
  is a process the system does not say the start of, such as another user's, or any process on
  a system it does not support, and the registry reader counts it as live.
- **`oso-platform` gained, in the first follow-up, `privacy::home() -> Option<PathBuf>` and a
  module `random` with `fill(bytes: &mut [u8]) -> io::Result<()>`, with no `unsafe`** (the
  author's approval, 2026-11-13), so that the tip crate reads neither the environment's home nor
  `/dev/urandom` itself. `home` is `$HOME` on Unix and `%USERPROFILE%` on Windows, only an
  absolute path, from the environment and not the disk; the registry's `~/.claude` and the app's
  `~` both take it, so a relative or empty `HOME` is no home for either. `random::fill` reads
  `/dev/urandom` on Unix and is `ErrorKind::Unsupported` elsewhere for now, where a session
  refuses to start with that error. `random` is on the lowest line of `[oso-platform]` in
  `guardrails/layers.txt`. One exception is intentional: `oso-term`'s build script still reads
  `HOME` for its vendor cache, as a build script cannot use `oso-platform` without a
  build-dependency, which is not worth it there.
- **`oso-term` gained `Terminal::pid(&self) -> Option<u32>`:** the child's process id from its
  start until it is reaped, cleared before the reap, so a reused id is never given.
  `Terminal::start` returns before its thread spawns the child, so `pid` right after it is
  `None`. `Terminal::wait_started(&self, within: Duration) -> Option<u32>` blocks until the
  thread started the child, failed to, or ended, and is for threads other than the UI's: the
  `oso-session-start` thread waits at most 5 s (`SPAWN_WAIT`) before it reports the start, and
  the app reads `pid` when it installs the terminal. Read at once, a session whose agent never
  called oso, so that no bridge claimed it, kept no process id: check 4 counted it busy and its
  own registry entry as another's session. A bridge's claim still reads the ids again, for a
  start past the wait.
- **The remembered set** is `sessions` in oso's state directory, JSON lines of id, name,
  directory, project root, parent, pin and archive marks, last change and the baseline's tree:
  at most 256 sessions and 256 KiB, private, refused if a link or another user's, written to a
  part file and renamed. A write reads the file again first and keeps the ids this instance never
  knew, so two instances do not drop each other's sessions. It keeps the sessions that changed
  last, and stops before a line that would take the file past 256 KiB, so every file written
  can be read back. The table oso holds keeps 256 too: past that, the sessions that do not run
  go, archived ones first, then unpinned ones, the oldest change first; a buffer whose session
  went says `forgotten` in its modeline. It is read and written on the
  `oso-sessions` worker (`Job::Recall`, `Job::Remember`).
- **The start thread** (`oso-session-start`, one per start) makes the id, checks the directory and
  `[sessions] claude`, reads the registry before a resume and 5 s after it, finds the shell, and
  in a trusted project takes ADR 0122's baseline, waiting at most 2 s; past that, `claude` starts
  and the baseline follows. Only `claude` takes a baseline, and only when the session runs at
  the root of the selected buffer's trusted project: a resume, a fork, and `C-u claude` in
  another directory take none. It then starts the session's `oso_term::Terminal` itself, so the UI
  thread never waits on the spawn. The shell is found by the same function as a terminal's
  (`terminal::hosted::find_shell`), and the app puts the terminal in its buffer with the same code
  (`app/terminals/start.rs`).
- **The environment** is ADR 0120's terminal environment, `[sessions] env`'s names,
  `OSO_SESSION`, and always `CLAUDE_CONFIG_DIR` when oso has it: the session's registry entry is
  then in the directory oso reads. `XDG_RUNTIME_DIR` too, when oso has it (added with step 6a):
  on Linux oso's sockets are there, and without it the session's `oso mcp` finds no channel. A login profile that sets `CLAUDE_CONFIG_DIR` itself, which oso
  started from the Dock does not see, moves the session's registry where oso does not look, and a
  resume then finds no live process for it. Set the same value where oso is started too.
- **The start baseline is the project's review baseline:** when it comes, in time or late, the
  review takes it as if `B` had been pressed (ADR 0122), and the review menu shows when it was
  taken. The review's index copies for it are in the same state directory as the review's own.
  Its root is revoked with the project's trust, as a review's is.
- **A refused resume's fork question forks that session,** whichever buffer is selected when `y`
  is answered. A start that is refused turns the agent channel off again if that start turned it
  on and no session runs, starts or holds a connection, unless the person or the configuration
  asked for the channel since. A bridge's claim whose answer comes after the channel's server
  stopped waiting holds no session.
- **`C-u claude` reads a directory, then a name,** each with its own history. `oso-core` gained
  `ArgSpec::DirectoryAndTextOnPrefix { directory, directory_history, prompt, history }` and
  `Ctx::directory_and_text(&self) -> Option<(&str, &str)>`, and the new
  `SessionRequest::{Start { name, directory }, Resume(BufferId), Fork(BufferId)}`. With no
  prefix, nothing is read.
- **Keys:** `C-x a c` (`claude`) and `C-x a r` (`session-resume`); the rest of `C-x a` comes
  with step 3. `claude`, `session-resume` and `session-fork` are `Person`.
- **`C-x k` on a session's buffer archives the session:** it is not brought back at the next
  start, and step 3's list shows and restores it. Its `claude` is hung up, and the session counts
  as stopped, not failed. Any other end is stopped for status 0 and failed otherwise; the buffer
  keeps the last screen and its modeline says `stopped: session-resume to continue`, or `failed
  (exited 3): …`.
- **ADR 0122's seams in step 1:** the baseline at start, and "which review is this agent's" as
  the connection's session. Delivering comments as a paste and "a turn ended" wait for step 3,
  which feeds screens to the states: until oso reads a session's screen it cannot refuse a paste
  into an open dialog, so a delivery stays in the kill ring.
- **Configuration:** `[sessions] claude`, the absolute path of `claude`, and `[sessions] env`,
  at most 64 names of variables a session takes from oso's environment besides ADR 0120's; `PATH`,
  `LD_*`, `DYLD_*`, an empty name and one with `=` are refused.
- **Layers:** `sessions` is on its own line in `guardrails/layers.txt`, above
  `commands dev grep keys loader terminal text`, so it starts its terminals itself. Only `app` and
  `config` use it.
- **`dispatch/prompts/replace.rs`** holds `query-replace`'s prompts, moved out of `prompts.rs`,
  which the directory and name prompt took past the file size limit.
- **Not verified on the CLI:** that the registry entry's `sessionId` and `name` are the ones oso
  passed. The one real run ended before the entry was read, and no other real run is allowed;
  the end-to-end flows check the fields with a fake `claude`.

## Step 2, as built

Step 2 was built on 2026-11-13, before step 1 and before ADR 0120's terminal, against screens
recorded from Claude Code 2.1.322. The coordinator approved these points:

- **`regex` became a dependency of the tip crate.** It is the same version and features as
  `oso-core`'s, so the tree gains no crate. The dependency line above was wrong: only `toml` and
  `ignore` were the tip crate's.
- **The fuzz target is a proptest generator** (`sessions/fuzz_tests.rs`). It makes rules files
  and screens, and runs in `just ci`. The tip crate has no library target that cargo-fuzz could
  link; a cargo-fuzz harness can share the generators once `oso-term` has one.
- **A deadline of 5 ms for each look at a screen.** The rules check it between matchers. A
  crafted local file can be slow even within the format's limits: past the deadline, the state
  holds with the reason "rules took too long", and the same screen is judged again after the
  longer wait. `*Messages*` says so after two late looks in a row at one session's screen,
  once for each load of the rules, naming the slowest rule; `*Session explain*` shows it. The
  deadline is the wall clock's, so it is best-effort: a busy machine can pass it once.
  - The Cost table's 0.2 ms is still the bundled rules' budget; the deadline only bounds a
    local file.
  - A session whose looks keep running out of time is judged less often: the wait doubles
    each time, up to 5 s.
  - A local rule that is the slowest of 3 late looks in a row is not used until the rules
    load again, and `*Messages*` names it once. A bundled rule is never dropped: its cost is
    bounded and tested, and a busy machine must not turn a dialog off.
  - **Each pattern's size limit is 128 KiB,** not the 1 MiB above, and its lazy DFA's cache
    the same: the deadline is checked between patterns, not inside one.
  - The worker takes every queued job before it judges, so screens that queued up are judged
    once. A wake-up of the debounce gives the last verdict again, without judging the same
    screen twice.
- **`hold` is a state a rule gives**, not a flag beside one. `session-explain-file` is
  `Person`: the sessions worker reads the file, at most 256 KiB.
- **The format** is in [agent-rules.md](../agent-rules.md). It has the regions listed above,
  with no `whole_recent`, since `bottom(40)` is the same.
- **`oso-core` gained `editor::SessionRequest`, `Editor::request_session`,
  `Editor::take_session_requests`, `Editor::set_internal_text`,
  `Buffer::withhold_from_agents` and `Buffer::withheld_from_agents`.**
  - `*Session explain*` is withheld from agents: the channel's state gives neither its text nor
    its cursors, `text` refuses it, and the channel cannot switch to it. Unlike a secret, it
    changes nothing else: the channel still acts while it is shown, and secure input, the
    person's kills, emergency copies and the modeline are as they were.
  - A command the channel runs while it is shown says what it says only in the echo area,
    which the channel does not read then, and its kills from it count as secret. So the
    channel cannot copy the text where it could read it.
  - The app keeps the buffer by its id, never by its name, and fills only an internal
    buffer: one of that name that anyone made stays theirs. `C-x b` makes no new buffer of a
    name an internal buffer holds.
  - ADR 0120's per-terminal read permission (`terminal-allow-agent-read`) can reuse the same
    flag.
- **What the recorded screens showed.** The title stayed `✳ …` throughout the recording. So a
  turn is told by the `esc to interrupt` footer and the status line; the title's spinner and
  OSC 9;4 stay as further signs.
  - The transcript viewer hides a dialog that waits behind it, and its footer then starts
    with `dialog waiting`. A rule gives needs input (`dialog`) for that footer; the viewer's
    hold ranks below every needs-input rule.
  - `after_last_rule` is empty when no rule row is on the screen, as `prompt_box` is: model
    output with no prompt box below it is never a dialog.
  - Each view that holds (help, the model and resume pickers, settings) is told by its own
    footer. A footer that only offers Esc says nothing, since an unknown dialog has one too and
    must stay idle.
  - A test keeps every bundled needs-input rule above every hold rule. `*Messages*` warns
    when a local file ranks a hold rule above a needs-input rule.
- **`Evidence` has no change timestamps.** The tracker takes the instants it is given, and the
  worker the instant a look arrives; ADR 0120's host API need not stamp them.
- **The engine's echo-off hold is its own signal.** Claude Code's TUI runs in raw mode, with
  ECHO and ICANON both clear. So if the sessions engine held on plain "ECHO clear", every
  session's state would hold for good. The engine needs a narrower signal, such as a password
  prompt's shape: ECHO clear while ICANON is set.
  - What counts as secret in a terminal is ADR 0120's ("while the PTY does not echo", Q17).
    Raw-mode password prompts depend on it, and its step 4 settles it with the author.
  - This step does not narrow it. The engine's signal may differ from it, and is chosen with
    the host API.
  - ADR 0120's step 4b-1 narrowed the snapshot's flag to that shape (the author's definition,
    2026-11-13). The screen feed sends the worker `Evidence::echo_off`, with no rows, while the
    buffer's verdict says its program reads a password, so the engine's hold and the
    terminal's secret are the same signal.
- **The feed for step 3.** Today the app owns the worker's one sender, which is not `Clone`.
  Step 3 should give each terminal's thread a feed of its own that clones, taking only
  `Screen` and `Exited` jobs, so that screens never pass through the UI thread.
  The worker's queue has no bound today, as only the app sends to it. Once terminals send
  screens, it needs one: a session's newest screen replaces its last, so a bounded queue
  loses nothing a judgement needs.
- **Left to step 3, which has live sessions:**
  - `session-explain` on a running session;
  - the modeline marks;
  - `session-next-waiting`;
  - the 2 s timer that marks a session seen;
  - the `git diff` call for ready for review.

  The tracker already takes seen and the call's answer.

## Step 3, as built

Step 3 was built on 2026-11-13, on top of ADR 0120's terminal view (step 4a) and this ADR's
step 1. The author chose the recommended answer to each of its questions; the coordinator
approved these points:

- **The side window is outside the window tree** (`editor/sessions/side.rs`): one window at
  the frame's left, 32 columns wide, with a divider. `tiling()`, a space's tree, a restart's
  layout and `C-x +` never see it. `C-x o` skips it; a click and `windmove-left` reach it.
  While it is selected, the tree's commands (`C-x 2`, `C-x 3`, `C-x 1`, a resize, `M-,` and
  `M-/`, `*Messages*` and the list of emergency copies with their way back, and showing a
  buffer, `show_in` the side window too) act on the tree's window selected last, and select
  it, so that no command shows anything in it. `C-x 0` in it hides it, and `C-x 1` keeps it.
  `C-x 0` in a tree's window never selects it, and the side window goes if the buffer it
  shows does.
  - The agent channel never selects it, nor a window whose buffer has keys of its own: after
    an agent's command, the dispatcher selects again the window it had, and says why, as it
    does for a terminal (ADR 0120); if that window has no room left, a window or buffer with
    the ordinary keys is put in front. An agent's `delete-window` is refused in the side
    window, and while another tree's window shows such a buffer. An external session's row
    says `external` first, and its name loses what draws nothing.
  - It shows by itself while oso has a session that is not archived. `C-x a s` shows and
    selects it when hidden, selects it when shown, and hides it when selected. Once the
    person hides it, by `C-x a s` or `C-x 0`, it stays hidden for that oso instance.
- **Spaces swap an opaque `WindowTree`** (`editor/sessions/trees.rs`): each window keeps its
  cursors, scroll, kept places and ADR 0122 pair. `swap_window_tree` refuses while a prompt
  is open and gives the tree back. `space-zoom` swaps in a tree of one window like the
  selected one, and back. Showing a session of another space switches to that space first.
  A space is a project root; worktrees' spaces get their repository with step 4. A zoom made
  before the first session is the first space's, and a space entered with nothing to show
  takes the frame's tree with its zoom. The buffer a space left keeps as its last is the
  tree's window's, never `*Sessions*`.
- **What the editor keeps for sessions is one field, `Sessions`**, in
  `editor/sessions.rs`: the requests, the side window, the modeline's marks
  (`SessionMarks`, drawn as `⚠ N` and `● N` on the selected window's modeline only) and the
  lists the host gives. `editor.rs` is at its size limit, so nothing of this is there.
- **`ArgSpec::Listed` completes over a list the host gave** with `Editor::set_listed`, read
  back with `Editor::listed_candidates(&self, list: &str) -> Arc<[Candidate]>`, a public item
  beyond the plan's list. `session-switch` lists sessions by buffer name, annotated with
  their state, space and recap, so `&needs` finds those that need input (since 2026-11-30 as
  `*Spaces*`' tree calls them: ADR 0136, "Session switches, as amended"); `space-switch` lists
  spaces. The agent channel cannot answer a `Listed` prompt: its candidates hold recaps.
- **Recaps come from the rules**: an optional `recap` pattern on each rule, and
  `recap_region` for where it looks (see [agent-rules.md](../agent-rules.md)). The worker
  finds the recap after each verdict, within its own 5 ms deadline, and sends `Out::Recap`
  only when it changed. A recap that cannot be found leaves the title, without the Braille
  spinner a CLI puts before it while it works, so that the list is not drawn again each time
  the spinner turns.
- **`*Sessions*` is an internal buffer, withheld from agents** (step 2's flag), in
  `Mode::Sessions`. While it is shown, the channel's commands answer in the echo area only.
  It is rendered only while shown, to the window's width, with point kept on its row. Ages
  move on only with a frame drawn anyway, and with `g`: there is no timer of their own.
- **Notices:** a state that `[sessions.notify]` names, of a session not in front of the
  person, becomes due 1 s later if it still holds. The first notice goes at once; those due
  within the next 2 s are merged into one line ("3 sessions need input"). A notice is said in
  the echo area and asks for attention: on macOS `oso-platform::notify` (a Dock bounce,
  repeated for needs input and failed), on Linux and Windows winit's urgency, critical for
  those two. The marks blink 3 times after a session that is not shown needs input or fails.
  The text names sessions and states only.
- **A session counts as seen** after 2 s in the selected window of a focused oso window with
  no prompt open. A turn's end in a trusted project, with a baseline, takes the tree as it is
  now on a review's thread (ADR 0122, at most 2 at once) and tells the worker whether it
  differs from the baseline: that is `git diff --quiet` done with the review's own git. A
  review of the session scope tells the worker its project's sessions were reviewed.
- **The screen feed goes through the UI thread** (Q6), not from each terminal's thread as
  step 2 proposed: after a session's snapshot is merged into ADR 0120's kept grid, its last
  rows, title and OSC 9;4 progress go to the worker at most every 100 ms, and only when
  something changed, never the person's scrolled-back view: while it is scrolled back, the live
  screen's rows its terminal reads apart from it go ("A scrolled-back terminal's state, as
  amended"). The worker keeps them in a
  slot of one screen per session, so a busy worker never queues more than one each.
- **Other programs' sessions:** once oso has a session, the worker looks at Claude Code's
  registry once a second: a listing and a `stat` of each `<pid>.json`, read again with step
  1's reader only when one changed, and each process's start time. Live entries that are not
  oso's own are listed as working or idle, never shown. Their names are cleaned as recaps
  are.
- **`k` in the list hangs up a session's terminal**, asking first while it works or needs
  input. The question is the app's, as only the app knows the state; its yes runs
  `session-stop` again, which finds it answered.
- **What differs from the decision above.** `sessions` shows, selects and hides in three
  steps rather than toggling. The side window and spaces' trees are two new modules under
  `editor/sessions/`, not a window flag. `session-switch` searches names, spaces and recaps
  (in their annotation), not directories. The list where `ArgSpec::Listed` reads its
  candidates is kept in the same `Sessions` field, as sessions are its only lists so far.
- **Reaches, the author's choice (2026-11-13):** what puts a session's terminal or
  `*Sessions*` in front of the person's keys is `Person`, as the host selects the window after
  the command: `sessions`, `session-next-waiting`, `session-next-done`, `space-switch`,
  `space-zoom` and the list's `sessions-show`. So are `sessions-pin` and `sessions-archive`,
  which change which sessions ask for the person. `session-switch` (whose list the channel
  cannot answer), `session-explain` and the list's moving, folding, regrouping, refreshing
  and explaining stay `Look`.
- **The views are made once a batch:** a change from the worker marks them stale, and they
  are made once before the event loop waits; what the person asked is made at once. The list's
  text is set only when it changed, and a frame is asked for only when the list, the marks or
  a modeline note changed. Spaces are placed again only when the table changed.
- **The list's untrusted lines never begin with a mark:** a space or recap that does loses
  its leading blanks and marks, so that it never reads as a row, and `n`/`p` never stop on it.
- **A restart leaves the side window out** of the handed-over windows, as the layout is the
  tree's; it comes back by itself while sessions exist. `oso dev`'s handoff hands over only
  the tree in the frame: the other spaces' trees and a zoom are lost, and the spaces start
  again from their last buffers. A project no longer trusted revokes
  the root of a running look for a session's changes, as it does a review's.
- **The registry poll runs while a session of oso's runs,** and stops when none does. It looks
  at most at 1,024 names, and reads a file again only when it changed. A look made before
  the poll stopped is dropped, and a poll started again tells what it finds anew.
- **Not done in step 3:** the branch in each row (it needs git on a trusted project, and
  comes with step 4's worktrees); finding a session's trusted project needs one of its
  buffers open. Echo off is still open: `Evidence::echo_off` holds a session's state, but
  nothing feeds it yet. It waits for ADR 0120 step 4b's echo signal, which must tell a
  password prompt from the raw mode every TUI runs in (see "Step 2, as built").

## Step 4, as built

Step 4 was built on 2026-11-13, on step 1's code and before step 3. The author answered its
questions through the coordinator, (a) for each, and the coordinator approved these points:

- **No hook of the repository runs, `git worktree add` included (the author's choice).** Every
  git run for worktrees is ADR 0122's runner: `core.hooksPath` an empty private directory,
  `core.fsmonitor=false`, `GIT_TERMINAL_PROMPT=0`, output bounded, 10 s. This differs from
  "`git worktree add` runs the repository's hooks" above. An agent that can write files could
  plant a hook that runs outside its sandbox. Clean and smudge filters still run. A setup the
  repository does in `post-checkout` is the person's to run in the worktree's terminal. Worktrees
  still need a trusted project: git writes there, and runs the filters the repository's
  configuration names (ADR 0011).
- **Worktree commands run only when the main repository is trusted too (the author's choice,
  2026-11-13),** as ADR 0114 has worktrees take their trust from it. Each job compares the main
  checkout git names with the record of trusted projects, and otherwise refuses: "Worktree
  sessions need the main repository trusted: trust-project it first".
- **Each job takes the project's trust as it is when it is asked for.** `*Brief*`,
  `*Worktrees*` and a removal keep the project, not its trust, and a job checks the root again
  before it runs git: a project no longer trusted, or whose root is no longer the directory that
  was trusted, runs nothing. Making a worktree checks it again between its steps.
- **The checks are an accident guard, not a boundary.** They keep the person from losing work
  by mistake; an agent that can write the repository's `.git` can make them pass. The person's
  `y` runs every check again, in the job that removes the worktree, and refuses when git ignores
  more there than the question named.
- **`worktree-list` is `Person`, not `Look` (the author's choice):** it runs git and `gh`. Step
  6's `worktree_list` tool stays a read-only channel method, as decided above.
- **A listing looks at every row without `gh`, then asks `gh`** only for the rows ancestry
  leaves open whose branch went to a remote: a remote branch of the same name, or an upstream.
  A branch never pushed is "not merged: never pushed", with no `gh`. What git ignores is read
  only for a removal. A newer listing stops an older one between rows. The repository's
  remotes, main branches, GitHub repository and the registry's sessions are read once a job.
- **The shared-directory warning is the y/n question** "Another session runs in this directory.
  A worktree keeps their changes apart (C-x a w). Start here anyway?", not `w` and `RET`. `y`
  runs `session-start-shared`. The hosted table is checked on the UI thread, and the registry on
  the start thread. A resume is not checked, as it is the same session. One question is open
  at a time; a start that would ask meanwhile waits for it to close, and an `n` drops those
  for the same directory (ADR 0173).
- **A branch with no commit of its own is not merged** (the author's choice), so a fresh,
  clean worktree is refused by check 5. ADR 0126's `C-u` removal is for that case.
- **"Busy" in check 4:** a hosted session in the worktree counts as busy unless its state is
  idle or done *and* the registry's `status` is `idle` (the author's choice; ready for review
  joins idle and done in "Merged work is not ready for review, as amended"). A failed or
  stopped session is never busy. A rule for the TUI's background-task footer comes when a
  screen showing it is saved for `session-explain-file`.
  - The UI thread sends each running hosted session's process id and whether its state is idle
    or done with the job. The job reads the registry once, as it reads it for external
    sessions, and combines the two halves. A process with no registry entry whose start time
    matches it is busy ("An unverifiable registry entry is busy, as amended").
  - The UI thread looks at its own half again after the job's checks and before the removal;
    the job's half is shown in `*Worktrees*` as the job found it.
- **The squash test.** "A merged pull request whose merge commit contains the tip" is read as
  "whose head commit is the tip, or a commit here that the tip leads to". With nothing fetched,
  a squash's merge commit never contains the tip.
  - `gh pr list --repo HOST/OWNER/REPO --head B --state merged --json number,headRefOid,baseRefName`
    names the repository from the first remote whose address is a GitHub one, `origin` first.
    That is `github.com`, or the host `GH_HOST` names in oso's environment; `gh` is asked about
    no other host.
  - The base must be `main`, `master`, `develop` or the branch the remote's `HEAD` points to.
- **`gh` runs in the empty private directory,** so it never runs git in the repository. It
  takes `GH_CONFIG_DIR`, `XDG_CONFIG_HOME`, the proxy variables and
  `SSL_CERT_FILE`/`SSL_CERT_DIR` by name, and the tokens of the one host it is asked about:
  `GH_TOKEN` and `GITHUB_TOKEN` for `github.com`, `GH_HOST` and the enterprise tokens for
  another. It is told
  `GH_PROMPT_DISABLED=1`, the two update notifiers off, no spinner and `NO_COLOR`. It has 10 s
  and 256 KiB.
- **A linked worktree is run in only after its claim is checked,** as ADR 0114's detection
  checks one (`project::linked_worktree`), and only when its `.git` is the person's or root's. Git then gets `GIT_DIR` and `GIT_WORK_TREE`, so it
  looks for no repository. A worktree whose claim fails is listed, but nothing runs in it.
- **`.worktreeinclude`:**
  - The patterns are read without following a link, at most 64 KiB and 1,000 patterns, and
    compiled with the `ignore` crate.
  - "Ignored by git" is `git ls-files --others --ignored --exclude-standard --directory`. An
    ignored directory listed whole is copied when it matches. Otherwise it is searched, after
    the listed files, at most 100,000 entries and 64 levels deep, skipping nested repositories.
  - Each file is created new in the worktree, and the directories leading to it are made or
    opened, all without following a link. So a link the checkout holds never takes a copy
    outside it.
  - The caps are 1,000 files and 256 MiB, counted as copied. Setuid, setgid and sticky bits
    are dropped. Each directory searched gets an equal share of the entries left.
  - On Unix a file with more than one name is not copied.
- **`oso-platform` gained `Directory::create_directory(&self, name: &OsStr) ->
  io::Result<Option<Directory>>` and `Directory::create_file(&self, name: &OsStr, mode: u32) ->
  io::Result<File>`,** with 2 `unsafe` blocks on Unix (`mkdirat`, `openat` with
  `O_CREAT|O_EXCL|O_NOFOLLOW`), each with its `// SAFETY:` comment.
- **`.claude/worktrees` is made or opened without following a link, and must be the person's,**
  so a repository cannot send a worktree outside itself through a link there. It is opened so
  again right before `git worktree add`, and the worktree's place is checked again after git
  made it: the directory reached from the repository without following a link, inside the
  repository. Otherwise nothing is copied and no session starts. The brief and hand-off facts are
  put together before anything is made.
- **The jobs** run on `oso-sessions-git`, at most 2 threads, started when a job waits and ended
  after 30 s with none. The app hands jobs to this pool directly, beside the sessions worker,
  not through it: the worker's rules never wait on git. A branch listing a prompt waits for goes
  ahead of the other jobs. What the jobs make that touches the disk, such as the new worktree's
  trust, is made on them, never on the UI thread.
- **`*Brief*` is withheld from agents** (the author's choice), as `*Session explain*` is. An
  agent cannot read or rewrite the person's brief before `C-c C-c` sends it. A brief that a
  secret was yanked into is not sent (amended 2026-11-28).
- **The steering hook's reason** named `session-worktree (C-x a w)` until step 6 gave agents
  `start_worktree_session`, which it names now. `[sessions] steer_worktrees` puts it into the session's
  `--settings`, which is built from parts, so ADR 0126's `statusLine` can join it. `oso hook
  deny-worktree` reads at most 64 KiB of standard input and always exits 0. It allows what it
  cannot read: it steers, and is no boundary.
- **`oso-core` gained** `SessionRequest::{Worktree { branch, base }, SendBrief(BufferId),
  CancelBrief(BufferId), WorktreeList, WorktreeRemove(Option<PathBuf>), WorktreeRemoveConfirmed,
  StartShared}`, `ArgSpec::BranchAndBaseOnPrefix { prompt, base_prompt, history }`,
  `Ctx::branch_and_base(&self) -> Option<(&str, Option<&str>)>` and `Mode::{Brief, Worktrees}`.
  The dispatcher waits for the project's branches, which the pool lists, before the branch
  prompt opens, as it waits for the clipboard. Only the listing the newest wait asked for opens
  a prompt, and a command the person runs meanwhile, `C-g` included, drops the wait.
- **Wired to step 3 and ADR 0120's terminal** (2026-11-13, after step 3's part A and 4a, and
  again once step 3 was done):
  - A worktree session's space opens, nested under its repository's, when its worktree is made
    and its session starts. It is one of step 3's spaces, which the app keeps beside
    `*Sessions*`: the list's rows, `C-x a b` and `space-switch` name it, and showing the session
    enters it. The space is added, not entered, when the session starts, as for `claude`.
  - `*Worktrees*` names a worktree's space, as `space: NAME`, when it has one.
  - Check 4 and the list take each running session's live state as the sessions worker last
    told it (`Out::Changed`), while that agrees that its process runs. A session still
    starting, or one no look has judged yet, counts as busy, and the list says `running`.
  - **The removal clears the worktree in the job that removes it.** Once every check holds
    again after the person's `y`, the job asks the app to clear the worktree and waits at most
    10 s for its word. The app looks at what it holds once more, stops the idle sessions there
    as `session-stop` stops one that is not busy, then says go. Each is hung up as ended by
    oso, so it becomes stopped, not failed, and keeps its buffer, read-only; the job does not
    wait for its process to end. A refusal, or no word, keeps the worktree. `git worktree
    remove` itself still refuses a worktree with changes by then. The coordinator approved this
    order on 2026-11-13: it keeps "stop, then remove" without the UI thread waiting.
  - The end-to-end flows, with a fake `claude` (`tests/e2e/worktrees.rs`).
- **The removal closes the worktree's space** (the coordinator's call, 2026-11-13: ADR 0121
  says so, and step 4 carries it). `Spaces::remove`, crate-private in step 3's module, enters
  the repository's space first when the worktree's is in the frame, else the first other one,
  and moves the later spaces down one place with the current one. With a prompt open the
  frame's tree cannot change, so that space then stays until oso starts again.
- **Left open (a follow-up, not before the PR):**
  - A worktree session recalled after a restart gets a space of its own, not nested under its
    repository's: nesting needs ADR 0114's claim, which only making the worktree checks now.

## Step 5, as built

Step 5 was built on 2026-11-13 in two parts. Part A, the pure parts, came first, on step 3's
branch: the types, the composing, the refusals, the message rule and the commands, whose
requests the app ignored. Part B, on steps 3 and 4, wires the app: the one delivery path, the
completion lists, the row's note and the end-to-end flows. The author approved these points
through the coordinator:

- **`oso-core` gained `SessionRequest::Send { to, parts }` and
  `SessionRequest::FollowMessage(BufferId)`, `SendTo::{Named, Buffer}`,
  `SendPart::{Note, Excerpt}`, `SendExcerpt { path, buffer, first, last, text }`,
  `ArgSpec::ListedAndNoteUnlessRegion` and `Ctx::listed_and_note`.** The excerpt is
  `SendExcerpt`, as `editor::Excerpt` already existed. Commands only describe what to send:
  the host knows each session's directory and state, puts the text together
  (`sessions::send::compose`) and pastes it.
- **The note (Q1)** is one line read in the minibuffer, after the session, when no region
  shows. Longer text can follow in the TUI's input box.
- **After a send (Q2)** the target session is shown and selected in its space; the person
  reads the paste and presses Enter there.
- **`C-u C-x a m` sends the place only (Q3, Q4),** as plain `path:10-20` (`path:10` for one
  line). With no region it sends the line of each cursor, each line once, then the note if one
  is typed. A mark with no text counts as no region. A buffer
  that may hold secrets always sends its place only.
- **At most 256 KiB (Q8).** A region over that is refused from its bounds, before any text is
  copied, and the echo area suggests `C-u C-x a m`. The host checks the whole composed text
  against the same limit.
- **The refusals:** a session that is not running, one at a password prompt (ADR 0120's
  step 4b), one no look has judged since it started, one that needs input,
  worded by its reason, and one a full-screen view holds (a `hold` rule matched last), where a
  paste could reach a picker or a setting.
- **`@diagnostics` and `session-fix-error` are deferred (Q5)** to the language-server step: oso
  has no diagnostics yet. They will be one more kind of `SendPart`, composed in
  `sessions::send` beside the others.
  Built in [ADR 0138](0138-language-servers.md)'s step 11: `session-send-diagnostics` (`C-c a !`)
  and `session-fix-error` (`C-c a x`).
- **A message's sender (Q6)** sets "message from NAME" on the receiving session's row until the
  session is seen, and `session-follow-message` (`Person`, `C-x a f`) shows the sender. It
  selects the sender's terminal, which then takes the person's keys, so the agent channel
  cannot run it, though the plan had it `Look`. The
  underlined `@NAME` link waits for ADR 0120's links (its step 6).
- **Message lines are a rule kind of their own,** a `[[message]]` table in the rules file
  ([agent-rules.md](../agent-rules.md)): a name, a region (`bottom(40)` if left out), a pattern
  with a capture `from`, and `disable`. At most 16; they count among the file's patterns. A
  message table never decides a state, and a wrong one is skipped and said. The worker finds
  senders after each verdict, within the recap's 5 ms, and only in lines the previous look did
  not show, told apart by their hashes; the fuzz target makes `[[message]]` tables too.
- **Part B, as wired:**
  - `App::send_to_session(key, text)`, in `app/sessions/watch/sending.rs`, is the one
    delivery path: it checks the refusal, pastes with the terminal's own paste, and shows and
    selects the session in its space. ADR 0122's review comments and ADR 0127's drafts call
    it later.
  - The worker tells the app when a session's screen is first judged in time since it
    started, and when a hold rule starts or stops matching it (`Out::Judged`). The tracker
    gives no change for a fresh session that is idle, and never reports a hold, so without it
    the app could not tell a session not judged yet, nor a full-screen view.
  - A terminal whose program has bracketed paste off is refused too: a paste of several
    lines would ask first and be no paste yet. Claude Code's TUI keeps it on.
  - The password refusal reads ADR 0120's step 4b signal, the terminal buffer's echo-off
    verdict: echo off with line editing on. The PTY's own echo flag cannot serve, as Claude
    Code's TUI keeps echo off in raw mode.
  - `session-send` completes over the running hosted sessions by their buffers' names, the
    session this space showed last first. `session-mention` completes over the live sessions,
    hosted and other programs', by name, each annotated with its space and whether it runs in
    oso, leaving out a name with spaces, control or invisible characters; in a session's terminal it pastes `@NAME ` through the same path, and in another
    buffer, `*Brief*` included, it inserts `@NAME` at each cursor.
  - The row's note is "message from NAME" before the recap, until the person has seen the
    session for 2 s; a message that arrives while they look at it is seen at once.
    `session-follow-message` shows the sender if oso hosts it, and says so if it runs outside
    oso.
- **What one real run showed (Q7),** with Claude Code 2.1.323, two hosted sessions and one
  `SendMessage`:
  - the receiving TUI shows `› Message from @NAME: … (ctrl+o to expand)` above its prompt box;
    a scrubbed recording is `sessions/screens/message.txt`;
  - a message starts a turn in the receiving session: it worked on it by itself and, in auto
    mode, replied;
  - with `--name`, the TUI writes the name into the prompt box's top rule, `──── name ─`, so a
    rule row may end with a name.
- **Residuals, accepted:**
  - The refusal is checked against the last verdict, which can be about 100 to 200 ms old when
    the paste lands. While looks run out of time, a send waits for one judged in time. A dialog that opens in that window receives the paste, and its keys may
    read the pasted characters. The paste carries no Enter of its own.
  - Any program in a session's terminal can print a line that looks like a message. A sender
    found only sets the row's note and the session `session-follow-message` shows; it
    authorises nothing and is never taken as who wrote. Its name is never logged, so what
    `session-follow-message` says names no sender it does not show.
  - Not checked with the real TUI: a resumed session that shows earlier message lines again,
    or a resize that wraps one anew, gives the row a note for an old message.

## Step 6, as built

Step 6 is built in three pull requests (the author's choice, 2026-11-13): 6a the tools that make
"develop oso in oso" work, 6b `session_stop`, `session_archive`, `merge_branch` and the metadata
tools, 6c `session_transcript` and `session_search`. This is 6a, built on steps 1 and 4 before
step 3 and ADR 0120's terminal, then brought onto steps 3, 4 and 5 as they merged. The author
answered its questions through the coordinator, (a) for each, and the coordinator approved
these points:

- **The tools of 6a:** `session_list`, `session_state` and `worktree_list` (`Look`, no
  question), `worktree_remove` (`Change`, no question once every check holds, Q14),
  `start_worktree_session` and `session_start` (`Change`, asks each time). Each is a channel
  method of the same name. `sessions::tools` holds the table of reach, the loop guard, the
  refusals and the questions' wording; a test spells the table out, and another checks that
  `oso mcp` describes each tool as the table says.
- **Who may call them (the author's choice).** A connection proven to be a hosted session's
  bridge calls as that session. Any other connection gets the reading tools only, within the
  selected window's project; starting, removing and the rest need a session oso started.
- **What the lists show (the author's choice).** `session_list` and `session_state` show every
  hosted session, of every repository, as `*Sessions*` does; acting stays within the caller's
  repository. Each session has its id, name, `messaging_name` (the `--name` oso gave its
  `claude`, which Claude Code's own `SendMessage` knows it by; the CLI may add a suffix to a
  duplicate, and step 3's registry poll can give the real one), directory, project, state, age,
  pin and archive marks, parent, its space as `*Sessions*` names it, and
  whether it is the caller. Never a transcript path, and no recap until a terminal can allow agent
  reads (ADR 0120 step 7). The state is step 3's, as `*Sessions*` and `*Worktrees*` show it, and
  its age is the time in that state; while the screen's state is not known yet, it is the
  process's, `starting` or `running`.
- **A tool that asks holds its reply (the author's choice).** The call returns once the person
  has answered and what the answer started has started: the new session's id and name, or why
  not. The server holds such a reply with no time limit, as it holds the connection's own
  question, and answers anything else the client sends meanwhile with "wait". When the client goes
  (Esc in Claude Code cancels the call, and the bridge closes its connection), the question
  closes and nothing the person had not allowed runs. What a `y` started goes on as the person's
  act. A worktree listing or a removal holds its reply for at most 65 s (its job's 60 s and 5 s
  more), as its git calls are bounded.
- **Before the person is asked,** a job looks at what would happen (`worktree::prepare`):
  whether the branch is new, where it would start and where its worktree would go; or whether a
  session's directory is the repository's root or one of its linked worktrees. So the question
  names what will happen, and a call that cannot happen (a branch checked out elsewhere, a name
  git refuses, a base that is no commit) is refused before anyone is asked.
- **A new branch starts at the commit the caller's directory is on** (the author's choice), so
  workers branch from the coordinator's work; `base` names another start.
- **The question** is an `Agent:` question under ADR 0085's rules, asked once the person is free,
  one at a time with the connection's own question: "Agent: let session "api" start a session in
  a new worktree "…/.claude/worktrees/x" on new branch "x" from "main", with a brief of 42 lines
  (? to read it)? (y allow, n refuse)". Names, branches and paths are quoted, with their quotes,
  backslashes, control and bidirectional characters escaped, and cut (which characters show as
  escapes: "Questions show CJK as it is", as amended). `?` runs the new `Person`
  command `agent-question-details`, which shows `*Agent request*`: who asks, the question, and
  the whole brief. It is internal and withheld from agents, and closes with the question. `y`
  runs `agent-channel-allow`, as for a connection.
- **The loop guard** counts each call of `worktree_remove`, `start_worktree_session` and
  `session_start` by session, not by connection, so a session that connects again keeps its
  count. Only the person's input into that session's terminal resets it (the author's choice);
  a `y` to its question does not: keys, text and pastes the person sends to the session's
  terminal reset it. A call is counted once the guard lets it through, whatever oso refuses
  later (an untrusted project, the caller's own worktree, what the job found, another question
  waiting); only a call the guard itself or the person's earlier refusal stops is not counted.
- **A refusal** (`n` or `C-g`) refuses the same tool on the same target (the branch, or the
  directory) from the same session for 60 s, without asking, and says it is the person's
  decision. A branch is kept by the name git resolved it to, so another spelling of the same
  branch is refused too, once the job has looked. At most 256 refusals are kept.
- **Trust is looked up at each call.** A session's worktree jobs run under the trust of an open
  project whose root is the session's, as it is at the call, and again at the person's `y`;
  only when no open project has that root (a worktree just made) do they run under the trust the
  session started with, which oso drops when it forgets the session. From 2026-11 oso takes the
  trust a session started with back once its project, or its worktree's main repository, is no
  longer trusted, and starts no session under one that no longer holds. The trust a worktree
  session starts with is not kept over a restart: its resume is judged again (ADR 0165).
- **`worktree_list` runs git and `gh` without a question,** as step 4 recorded. This is a second
  exception to ADR 0085's "anything that spawns a process is `Person`", beside an agent's
  `worktree_remove`: a trusted project only, with every git run ADR 0122's runner. Each caller
  runs one listing at a time and at most 6 a minute; an agent's listing and the person's
  `*Worktrees*` do not stop each other. Its reply waits for the last row and `gh`'s answers, for
  at most 60 s, then gives the rows it has.
- **An agent's `worktree_remove`** runs step 4's checks and the removal in one job, and refuses a
  worktree its own session runs in. Once the checks hold, the app clears the worktree as for the
  person's removal: what the UI holds is looked at again, its idle or done sessions are hung
  up, so that they end stopped, and its space is closed (and its sessions ready for review, in
  "Merged work is not ready for review, as amended"). So an agent's removal, which asks no question, stops the
  worktree's idle or done sessions, and refuses while one works or needs input (the author's
  choice, 2026-11-14). Check 4 reads the sessions' live states for both. Its reply
  names what git ignored there, which went with it, and the echo area says which session removed
  which worktree.
- **The steering hook's reason** now names `start_worktree_session`.
- **The server's instructions** say to start parallel work with `start_worktree_session`, never
  with `EnterWorktree`, `git worktree add` or `claude` in a shell; that a refusal is a decision,
  not an obstacle, to report rather than to route around; and that the tools wait for the person
  after 20 calls.
- **The channel's protocol is version 2,** and `oso mcp` needs it.
- **`oso-core` gained `SessionRequest::QuestionDetails`.**
- **A guard test** (`tests/architecture/agent_tools.rs`) keeps the tools' own files from using
  the terminal, the process module, or a name of Claude Code's token files.
- **Built once step 3 and ADR 0120's terminal were in:** the taxonomy of states in the lists,
  stopping a worktree's idle sessions before a removal, the loop guard's reset from the
  terminal's input, and the end-to-end flows, with a stand-in `claude` that runs `oso mcp`.

## Adopting a session started outside oso, as built

Built on 2026-11-14, after step 3, as a follow-up the author asked for: a person who ran Claude
Code sessions elsewhere moves them into oso. A live process cannot move between programs, but a
conversation lives in Claude Code by its id. So oso resumes the same id as a hosted session,
which gives it a buffer, the record, states, a row in `*Sessions*` and a space. Importing another
program's layout is not part of it: oso makes its own spaces. The author chose the recommended
answer to each question (live: refuse and offer a fork; every project's conversations; names
with Claude Code's own title as a fallback; a baseline of the session's own), and the
coordinator approved these points:

- **`session-adopt` (`Person`, `C-x a a`)** completes over the conversations oso does not host,
  `ArgSpec::Listed` over the list `adoptable`, in the order given rather than by history or
  length:
  - first, those Claude Code's registry says run, each annotated `runs as process N: stop it there
    first`;
  - then those whose transcript changed in the last 30 days, newest first, at most 100, each with
    its age and directory.

  Completion searches the annotations, so a word of a project or a directory narrows the list.
  Ids oso hosts, and ids its record holds, are never offered.
- **Of a transcript** (`$CLAUDE_CONFIG_DIR/projects`, else `~/.claude/projects`,
  `<slug>/<uuid>.jsonl`, top level only), oso reads the id from the file's name, the time from
  its change time, a name, and the directory, never what was said (`sessions/transcripts.rs`):
  - A name is taken only from a line whose bytes start as a title line does
    (`{"type":"custom-title"`, `{"type":"agent-name"` or `{"type":"ai-title"`), in the first
    64 KiB and the last 128 KiB. The person's name ranks first, then the agent's, then the title
    Claude Code made. A message's text can never start a line. This holds while the CLI writes
    `type` first, as 2.1.32x does. If it stops, names are lost, not misread.
  - The directory is the top-level `cwd` of the first line in the first 64 KiB that has one. A
    scanner finds it and skips every other value by its brackets and quotes without decoding it.
    A conversation whose `cwd` is not absolute, or holds a `.` or `..` part, is not listed. The
    registry's `cwd` is held to the same rule, as a session is placed by a directory's text.
  - At most 1,024 project directories and 4,096 names. Files are opened without following a link,
    and only the reading user's with one name. What was read is kept by path, length and change
    time, so only a changed file is read again. At most 200 files are read in one list. Past that,
    the files read before are still listed and the rest wait for the next list, so newer files
    cannot hide conversations already read.
- **A name** is the one the registry gave while the conversation ran, as this oso saw it (at most
  256 kept in memory), then the transcript's, then the directory's name. One that two share, or
  none, gets the id's first 8 digits, and the whole id if that is still another's text. No two
  candidates share a text, and a conversation listed twice is offered once. Text from either
  file is escaped onto one row, loses the `·` that splits the annotations, and is cut short
  before it is shown; a long directory is cut in the middle, so its last names show. The
  session's own name is cleaned as a typed one is, and is the directory's when nothing of it is
  left.
- **The list is made on its own short thread,** `oso-session-adopt-list`, never the sessions
  worker, whose screen looks must not wait. At most one runs at a time. It is made:
  - at start, once the record is read;
  - when an oso window comes to the front, at most every 5 s;
  - when step 3's poll sees another program's session end;
  - after each adoption.

  A stale list risks nothing, since the start thread looks at the registry again. While a
  `session-adopt` prompt is open, a new list waits until it closes, so an answer is always looked
  up in the list its prompt showed. If the list thread panics, it reports an empty list and an
  empty cache, so the next list starts afresh.
- **The resume is step 1's.** A new buffer `*claude: NAME*`, a held name, then the start thread
  with `Kind::Resume`. A live process with the id refuses, naming it and its directory: "stop it
  there and adopt it again, or fork it instead?". Each fork offer now holds the conversation it
  forks, not a table key, since an adoption's held name goes when it is refused. Offers are kept
  by their question, so with two questions stacked, a `y` forks the conversation of the question
  it answered. A registry that
  cannot tell refuses as for any resume. Two live processes 5 s later give the same warning.
  - It runs in the transcript's or the registry's directory. The session is placed by the open
    project that holds that directory, else the directory itself. `claude` is never looked for
    on `PATH` inside either. For this, the POSIX login shell's script (`launch::SCRIPT`) now
    leaves out the project as well as the session's directory, for every hosted session, as
    oso's own `PATH` look already did.
  - The agent channel turns on, as for `claude`.
- **The baseline is the session's own.** At a trusted project's root, the start thread takes one
  as for `claude`, for ready for review, but the project's review does not take it, so what the
  session changed before oso hosted it stays in the review. Its root is revoked with the
  project's trust, as every baseline's is.
- **A turn cut short:** oso cannot tell from a transcript without reading what was said. If this
  oso last saw the registry say the conversation was busy, the echo area says its last turn may
  have been cut short and to ask it to go on. Otherwise it says where the session came from.
- **`oso-core` gained `SessionRequest::Adopt(String)`,** the candidate's text. Nothing else is
  public. The dispatcher opens a listed prompt with `CompletionStyle::given_order` when
  `commands::agent_sessions::listed_in_given_order` says so, which it does for `adoptable` only;
  `Editor::set_listed` carries no order.
- **Not done, and why:**
  - Each list reads the registry again rather than taking step 3's poll's entries: at most 256
    small files on a thread of its own.
  - A list is set again even when nothing changed, since ages change anyway.
  - The cost of a list on a large transcript tree, and of startup with one, was not measured.
    The bounds above cap it: 200 reads of at most 192 KiB each, and 4,096 names.
  - The adopt list's live sessions and step 3's poll each turn registry entries into live
    sessions in their own way (`adopt::Running`, `externals::External`).
- **Not verified on the CLI** (no real run was allowed):
  - that `--resume` takes up a conversation another host first ran headless (`-p`);
  - that `--name` on a resume renames it;
  - that a resume finds its transcript only from the directory it ran in, which is why oso
    resumes there.

  The end-to-end flow checks the command line, the directory and the record with step 1's fake
  `claude`.

## Worktree removal, as fixed

Fixed on 2026-11-17, with the author's approval through the coordinator. Two agent removals of
finished, merged, clean worktrees, each with a large ignored `target/`, said "kept: git took
more than 10 s". About 1,400 tracked files were gone from each, and a retry was refused, as
check 2 saw them as changes. The 10 s limit had killed `git worktree remove` partway through its
deletion.

- **The removal's own `git worktree remove` runs with no time limit,** for the person's
  `worktree-remove` and an agent's `worktree_remove` alike. This is an exception to "a time
  limit of 10 s each" above and to step 4's "every git run for worktrees is ADR 0122's runner
  … 10 s". It sits beside ADR 0126's exception for `worktree-create`'s fetch and `git worktree
  add`. Once git runs, every check has held and git may be deleting. So oso does not stop it
  on a time limit, `C-g`, revoking the project's trust or quitting oso. Only the person's
  `worktree-remove-stop` does, after a warning ("Stopping a removal, as built" below). An
  error reading the run, or a panic of its thread, ends it too, as it ends any long run. It
  runs on ADR 0127's long runner with the same arguments and environment as every other run,
  but in a session of its own with no controlling terminal, as a remote's run is: a filter
  that opens the terminal fails instead of stopping. Unlike ADR 0127's long runs, it keeps no
  `Ender`, and `C-g` does not reach it. On Windows, git gets no group or session of its own
  (ADR 0127, Q6). Every other git and `gh` run of a check or a listing keeps its 10 s.
- **It runs on a thread of its own, `oso-sessions-remove`,** once the checks held and the app
  cleared the worktree. The job's pool thread is then free, so two large removals do not hold up
  the listings. If no thread can start, git does not run and the worktree is kept.
- **A removal holds its worktree from its job's start until git ends.** Meanwhile a second
  removal of it and its checks are refused with "a removal of it still runs", and so is a
  session started in it. At most 4 removals run at once; a fifth is refused until one ends.
- **Quitting oso leaves git to finish.** No `Ender` is kept for it, and its session gets no
  signal from oso's exit. An agent's reply still says that the removal goes on after 60 s.
  While oso runs, the echo area says how it ended, and the space forgets the worktree, even
  when the person has gone on to another `worktree-remove`. A restart while git deletes loses
  that report: the next listing shows the worktree gone, but its space still lists it as a
  member.
- **Not built:**
  - deleting what git ignores first in a step of oso's own. oso would need a recursive
    deletion of its own, and git's deletion of the tracked files could still be slow;
  - finishing a half-removed worktree. git finishes one only with `--force`, which this ADR
    keeps from agents; ADR 0126's planned `C-u` removal, the person's, after typing `yes`, is
    the way to finish one. With the fix, oso leaves a worktree half removed only when the
    person stops its removal and confirms the warning;
  - a longer limit. oso cannot tell from outside when git starts deleting, so any limit could
    stop it partway.

## Stopping a removal, as built

Built on 2026-11-17, after the fix above, as the follow-up the author asked for: a removal that
hangs, in a filter for instance, had no way to end. The author chose each recommended answer.

- **`worktree-remove-stop` (`Person`, `M-x` only, no key)** stops the removal of the row at
  point in `*Worktrees*`, matched by the path it was asked for or its resolved path; a row with
  no removal stops none. Off any row, it stops the only one that runs, or says how many run
  and to put point on one. It stops the person's own removals and agents' alike; no agent can
  stop one.
- **Before git runs,** it stops at once with no question, and nothing is removed: the job ends
  with "stopped by the person before git ran: nothing was removed". That holds from the moment
  the removal is asked for, while its job still waits for one of the pool's threads, through
  its checks, to the wait for the app to clear the worktree. A stop during the checks takes
  effect when they end, each bounded at 10 s. Up to then nothing is cleared: no session is hung
  up. A stop that lands after the app cleared the worktree, before git starts, says that its
  idle sessions were stopped.
- **Each removal is in one phase, changed by one atomic step:** before git, in git, or
  stopped. The command's quiet stop moves only "before git" to "stopped"; the removal's own
  thread moves only "before git" to "in git". So a stop never reaches git without the
  question, and git never starts after a stop.
- **Once git may be deleting,** it asks first, with `y` or `n`, the warning first, as the
  question's float shows its first lines: "Leave it half removed? git may be deleting worktree
  PATH. A stop keeps what git deleted deleted (tracked files are in its branch), maybe its .git
  too; you remove the rest by hand." PATH keeps its last 48 characters. On `y`, git's session
  gets `SIGTERM`, then `SIGKILL` after ADR 0127's 5 s grace. The question names the removal by
  its job, so a `y` never stops a later removal of the same path.
- **After a stop in git, the job looks at what is left.** The directory gone: removed, as git
  may have finished first. Its `.git` gone: half removed, and git run there now finds the main
  repository, so the message says to remove the directory by hand, then run `git worktree
  prune`. Else: "stopped by the person while git ran: it may be half removed", as git may have
  been stopped before it deleted anything. The echo area says which. An agent whose call still
  waits hears only that the worktree is left for the person, not to remove or change it: the
  by-hand steps are the person's. The space keeps a worktree not known to be gone.
- **`*Worktrees*` marks a worktree whose removal runs** with "removing…" instead of its
  verdict, and an agent's `worktree_list` says "a removal of it still runs" as the reason it is
  kept (`Check::Removing`), the same words a second removal is refused with. When a removal
  ends, a shown `*Worktrees*` is listed again.
- **The jobs' `Removals`** keep each removal by its job's token, entered when it is asked for:
  the path as it was asked for, its resolved path once its job has started, and its phase. The
  UI thread finds a removal by its token and reads no file; nothing reads a file under their
  lock.
- **Unchanged:** quitting oso and revoking trust still do not stop a removal (the author
  accepted both, 2026-11-17), and a half-removed worktree is still the person's to remove, or
  ADR 0126's planned `C-u` removal's.

## The record at an exit, as built

Built on 2026-11-17, after an end-to-end flow showed it (a space closed and oso quit at once came
back open). The coordinator approved this for the author:

- **The sessions worker writes `sessions` and ADR 0136's `spaces`** after each event that changed
  them, as before. An exit did not wait for that write, so a change made just before quitting
  could be lost with the process.
- **Every exit now waits for it:** the event loop's end (`App::ending`, a person's quit, the
  system's, and a restart's old instance alike) hands the worker what changed, then asks it,
  through `Job::Flush`, to answer once every job handed over before is done. The worker does its
  jobs in order, so its answer means the records are written, or their failure logged. The exit
  waits at most 1 s (`FLUSH_WAIT`); past it, it says so in the log and goes on, so a stuck worker
  never holds an exit.
- **`oso-restart` waits as it starts:** its new instance reads the records as it starts, while this
  one still runs, so `begin_restart` waits for the write before it starts the new one.
- **Not covered:** `oso dev`'s supervisor starts its new instance itself, so a change made in the
  few milliseconds before a rebuilt instance starts may still be read without it.

## Merged work is not ready for review, as amended

Amended on 2026-11-17, with the author's choices through the coordinator. A worktree session's
pull requests were merged into `origin/main`, but oso still called the session ready for review.
So `worktree_remove` refused its worktree ("a session in it is busy"), and the person had to stop
the session by hand. A session that committed work always had changes since its baseline, merged
or not, and only opening its review cleared the state.

- **The rule:** changes since the baseline make a session ready for review only when they are
  not merged. They are merged when all of these hold:
  - the review snapshot of the session's root, the same tree the `git diff` compares, is the tree
    of the commit checked out there, and git read every file. So any uncommitted, staged or
    untracked file that git does not ignore keeps the session ready for review;
  - a branch is checked out there, not a detached `HEAD`;
  - that branch is merged as check 5 and `worktree_list`'s `merged_how` decide: its tip is in a
    remote's main line, or a merged pull request holds it. Being in the branch's own upstream is
    not enough, as that only says it was pushed (the author's choice). At a turn's end only a
    configured remote's main line counts, and never the branch's own copy that a remote's `HEAD`
    points to.
  - It holds for a session at a repository's main checkout too: one whose commits are in its
    remote's main line has nothing to review.
- **When it is judged:**
  - *At a turn's end:* after the look finds changes, a worktree job judges whether they are
    merged, before the worker is told. Merged changes leave the session done or idle, as the
    turn left it. The job asks ancestry only, never `gh` (the author's choice). It runs only for
    a trusted root whose main repository is trusted too; otherwise, or when git did not read
    every file, the changes count as not merged, as before.
  - *At a listing:* a row of the person's `*Worktrees*` or of an agent's `worktree_list` that is
    clean and merged, by ancestry or by `gh` after the rows, makes each session in that worktree
    that is ready for review idle (the author's choice: the merge was the person's review). An
    agent's listing reaches only the sessions of its own space, whatever its part there, and none
    for an agent in no space; the person's reaches every one (the author's choice). It runs no
    git of its own. A session ready for review only since the row read the worktree's
    changes keeps the state, as its changes may be newer.
  - *At a removal:* a session ready for review is no longer busy for check 4 (the author's
    choice). Checks 2 and 5 already refuse a worktree whose work is uncommitted or not merged, so
    a removal whose checks hold has only merged work. The removal stops such a session as it
    stops an idle or done one, before git runs, so `worktree_remove` works without a listing
    first. ADR 0126's planned `C-u` removal, which skips checks 2 and 5, must keep counting a
    session ready for review as busy.
  - Nothing polls and nothing fetches: a merge oso has not seen counts once a listing or the
    next turn's end looks. A removal waits for neither.
- **Cost:** the job at a turn's end runs only for a turn that left changes, on the worktree jobs'
  pool, never the UI thread, ahead of the jobs waiting there. It runs at most 8 short git
  processes, each with the jobs' 10 s limit, and stops at the first that refuses: the main
  repository's check every job makes, the worktree listing, the commit's tree, the branch's
  reflog (at most 1 MiB), the remotes' names, one listing of the remote branches and one
  `for-each-ref --contains` of the main lines. Work not committed costs 3. It reads no registry,
  no upstream and no remote's address, as only `gh` could use them. A listing and a removal run
  nothing more than before.
- **Order:** each judgment at a turn's end has a number. A job's answer counts only while its
  number is the session's newest, so a late answer for an older turn never overrides a newer
  turn's look. A look that failed leaves the answer to come counting.
- **Not covered:** while both of the pool's threads run long jobs, such as listings that ask
  `gh` or worktrees being made, the job waits for one, and so does the state. On a large history
  with no commit graph, `--contains` for committed work not merged can take seconds, as check 5's
  does for a listing's row.
- **Accepted:** an agent that can run git can make a branch look merged by writing a remote's
  ref itself, and a removal then needs no review; its work stays in the kept branch (the
  author's choice).
- **Tests:** the tracker and the worker take the new word, and the tracker ignores a listing that
  read the worktree before the session became ready for review; an agent's listing reaches only
  its own space's sessions, and none for an agent in no space; the merged judgment runs over
  temporary repositories (no remote, not merged, a remote's `HEAD` at the branch's own copy, a
  main line of no configured remote, merged, a snapshot that is not the commit's tree, not a
  worktree of the repository, a detached `HEAD`); a clean, merged row is the work merged; and two
  end-to-end flows. In the first, work not merged is ready for review; after the merge the
  person's listing makes it idle, and after new work merged, an agent's of its space does; a turn that ends on merged work leaves it done, and the worktree is removed. In
  the second, a removal refuses work not merged, and once it is merged takes it with no listing
  and stops its session first.

## Removal archives its sessions, as amended

Amended on 2026-11-18, with the author's choices through the coordinator. Once
`worktree_remove` had removed a finished session's worktree, the session's record stayed. Its
directory, `<repo>/.claude/worktrees/<name>`, is inside the main checkout, and git no longer
listed the worktree, so `*Spaces*` put the session under the deepest listed worktree that holds
its directory: the repository's main checkout. Some twenty stopped sessions looked as if they
had worked on main.

- **A removal git finished archives the sessions that were in the worktree,** for the person's
  `worktree-remove` and an agent's `worktree_remove` alike, and for a stop that finds the
  directory not found, which counts as removed. A stop that cannot look at the directory no
  longer counts it as removed: it may still be there. The sessions archived are every hosted
  one whose directory is the removed path or under it, of any space, adopted ones included:
  those that do not run, and those the removal itself hung up whose end has not come yet (the
  author's choice). Each is archived as `A` archives one: its images go, its buffer stays, and
  the list shows it under `Archived`, where `A` brings it back. A removal that keeps the
  worktree archives nothing.
- **Unchanged:** a session that works or needs input, and an external session in the worktree,
  still refuse the removal (check 4). A session another oso instance remembered is not this
  instance's to change: its record keeps it as it is.
- **An orchestrator's removal archives no session of another space:** it is refused, as
  before, when one is in the worktree, now also until the sessions an earlier oso remembered
  are read ("oso is still reading its sessions"), and the refusal is checked again when the job
  asks the app to clear the worktree, as a session may have come in since the call.
- **The echo area says how many:** "Removed worktree PATH; its branch is kept; N sessions in it
  archived", with nothing added for none. An agent's reply gains `"archived": N`. An agent's
  `session_resume` of an archived session is refused with "that session is archived; only the
  person resumes it", as oso, not only the person, archives now. *As amended (the author,
  2026-12-20): an orchestrator's `session_resume` brings it back and resumes it
  ([ADR 0153](0153-agents-resume-sessions.md), "Archived sessions, as amended").*
- **As oso starts, the sessions worker finds the records already stranded** (the author chose
  this over a command the person runs). A record is stranded when it is not archived, its
  directory is not found, and it is under one of the spaces' repositories, but not at it, whose
  main checkout is there: its `.git` a directory of the person's, the test ADR 0136's spaces
  use (`spaces::probe::holds_repository`). A disk that is not mounted has no `.git` there, so
  nothing on it is taken. Nor is a directory that cannot be looked at, or one whose nearest
  directory above that is there is a link, as a link to a disk not mounted is. Only the
  repositories a session is under are looked at, each once, on a thread of their own,
  `oso-sessions-stranded`, that the worker waits for at most 250 ms: past it, none is taken
  that start, so a mount that does not answer never holds the recall or the jobs after it.
  The app archives them before they come back (`worker::Recalled`'s `stranded`), except one
  carried over a restart, which runs. Their images stay, to go with the week's sweep (ADR
  0142): a branch checked out may have taken a directory, and the archive is undone with `A`,
  the images would not be. The record is written, and `*Messages*` says "Archived N sessions:
  their directories are gone from under a repository". It runs at every start, so a worktree
  removed outside oso, or by another instance, is caught at the next one.
- **Not covered:** a session carried over a restart whose record the start archived before its
  terminal came back stays archived while it runs; check 4 keeps a running session's
  worktree, so this needs a directory deleted under a running session. The table's cap of 256
  still drops archived sessions first, the oldest change first, so archiving many makes older
  archived ones go sooner. A session in a directory a checkout or a pull took from the main
  checkout is archived at the next start too, as its row would show under the main checkout.
- **Built with** `Table::archive_under(path, hung_up)`, `sessions::record::{stranded_candidates,
  stranded}`, the worker's `stranded_apart` and `worker::Recalled`, which `Out::Recalled` now
  carries, all inside the `oso` binary crate; no public item of a library crate. The unit tests
  cover the paths matched (a sibling with the same prefix and the main checkout stay), hung-up
  and running sessions, and which records are stranded (a linked worktree's `.git` file, a
  `.git` link, a link to a disk not mounted, a missing checkout, a directory under no
  repository), and the look on its own thread. The end-to-end flows check the person's and an
  agent's removal (the echo, the reply's `archived`, the session's mark) and a start with a
  seeded stranded record, then a restart that keeps it archived and says nothing again.

## An incomplete registry read refuses, as amended

Amended on 2026-11-22, with the author's choice through the coordinator. Check 4 read Claude
Code's registry for the sessions oso did not start, and took a listing it could not finish as
one that held none of them: a session in the worktree could go unseen.

- **An incomplete registry read refuses the removal,** as check 4, with `Check::Unknown` and one
  of three reasons: the registry has more than 256 entry files (`registry::MAX_FILES`, the
  listing is cut), its directory is there but cannot be listed, or no registry directory is
  known (no home, or a `CLAUDE_CONFIG_DIR` that is not absolute). Each ends "so a session oso did
  not start may run in it". A directory that is not there has no sessions and refuses nothing.
  A resume already refused on a cut listing or an unknown directory.
- **Its refusal comes after check 3 and before a busy session's:** an entry left unread leaves
  a settled hosted session busy too, and the reason that can be acted on is the registry's.
- **What the person sees:** the reason in the echo, the `*Worktrees*` row, an agent's
  `worktree_remove` reply and an orchestrator's listing, as for any check that cannot be run.
  ADR 0126's planned `C-u` removal must keep check 4.
- **Built with** `registry::Listing::{unlistable, complete}`, `RepoFacts::registry_unread` and
  `Looked::registry_unread`, inside the `oso` binary crate; `RepoFacts::gather` takes the
  registry directory, which the jobs give from `registry::directory()` and the tests from a
  scratch directory. No public item of a library crate. The unit tests cover the listing (cut,
  missing, a file in its place, a directory with no permissions), the order against checks 3
  and 4, and a merged worktree kept for each reason and let go with an empty or missing
  registry.
- **Not covered:** stale entry files of processes that ended count towards the 256, so a
  registry that keeps many refuses every removal until the person deletes them. A listed file
  that does not pass the registry's checks (a link, another user's, too large, not JSON) is
  still left out without a refusal.

## An unverifiable registry entry is busy, as amended

Amended on 2026-11-22, with the author's choice through the coordinator. The registry's half of
check 4 took a hosted session's entry as idle unless it was known not to match its process: an
entry that could not be checked counted as idle. It no longer does: like the other checks, an
accident guard and not a boundary, it now fails closed on an entry it cannot tie to the hosted
process.

- **A hosted session's entry counts as idle only when it is known live:** its `procStart` or
  `startedAt` matches the start of the process with its id, within the slack
  (`registry::Live::Yes`). An entry that gives neither, or a process whose start the system does
  not say, leaves the session busy, as a missing entry did already. When two files give one
  process id, each must be known live and say idle. Claude Code writes both start fields, so its
  entries can be checked. For a session oso does not host, nothing changes: an unknown entry
  still counts as another's session, which refuses too.
- **What the person sees:** the same refusal as for any busy session, "session NAME in it is
  busy", in the echo, `*Worktrees*` and an agent's `worktree_remove` reply, and "a session in
  it is busy" in an orchestrator's listing. ADR 0126's planned `C-u` removal must keep check 4,
  as it does for every busy session. The person's `session-stop` (`k` in the sessions list)
  reads no registry and is unchanged; a stopped session is never busy, so the person can stop
  it and then remove the worktree.
- **Built with** `facts::sessions_in_registry` taking each entry's `registry::Live` in place of
  a yes or no, inside the `oso` binary crate; no public item. The unit tests cover entries that
  are unknown, live and stale, a process whose start the system does not say, an idle entry
  with no start fields for a hosted process that runs, and two entries for one process. An
  end-to-end flow removes the start time from a settled, merged session's entry, is refused,
  puts it back and removes the worktree.
- **Not covered:** that Claude Code keeps writing a start field is the CLI's behaviour, not
  checked by oso; the end-to-end fake writes `startedAt` only. Should a release stop, or
  `process::start_time` fail on a platform, every hosted session counts as busy and each removal
  needs `session-stop` first, with a refusal that does not tell this cause from a turn that runs.

## Every incomplete registry read refuses, as amended

Amended on 2026-11-22, after "An incomplete registry read refuses", with the author's choice
through the coordinator: the cases it left open fail closed too.

- **Two more reasons refuse a removal as check 4:** an entry file in the registry cannot be
  opened or read for a reason other than its going ("has an entry file that cannot be read"),
  and a live session oso did not start has no directory oso can use, as `Entry::cwd` is missing
  or not a plain absolute path ("whose directory cannot be read, so it may run in it"). Both
  come in the same place as the other registry reasons, after check 3 and before a busy
  session's.
- **A resume refuses on the same incomplete reads** (`registry::Listing::complete`): a cut or
  unlistable listing, an entry file that cannot be read, or an unknown directory. It counts
  these as live and offers `session-fork`, as for an unknown liveness; before, it refused on a
  cut listing or an unknown directory only.
- **An empty `CLAUDE_CONFIG_DIR` counts as unset,** as the CLI takes it: the registry is the one
  under `~/.claude`, and no longer unknown. One that is not absolute, such as an unexpanded
  `~/x`, is still not known.
- **What the person sees:** the new reasons where the others show, in the echo, the
  `*Worktrees*` row, an agent's `worktree_remove` reply and an orchestrator's listing; a resume
  offers the fork as it does when it cannot tell whether the session runs.
- **Built with** `registry::Listing::{unread, incomplete}` and `registry::Incomplete`;
  `RepoFacts::registry_unread` and `Looked::registry_unread` become `registry_untold`, as they
  now carry a reason that is not a read. `worktree::Jobs` is made with the registry directory:
  `registry::directory()` in the app, a scratch directory in the tests, so that no test reads
  the person's registry. No public item of a library crate. The unit tests cover an entry file
  with no permissions, the configuration directory, the resume's refusal, a live session with no
  directory, and a merged worktree kept for each new reason.
- **Not covered:** one entry file that cannot be read refuses every removal and resume until it
  can be, or is deleted; the refusal does not name it, and the log does at debug level. A file
  that is read but does not pass the registry's checks is still left out without a refusal. The
  ask before a second session in one directory and the warning of two live processes for one id
  still read what the registry gives, and do not refuse on an incomplete read: neither guards
  against a loss.

## Registry entries and directories, as amended

Amended on 2026-11-22, after "Every incomplete registry read refuses", with the author's choice
through the coordinator.

- **An entry file larger than 64 KiB (`registry::MAX_BYTES`), or one that holds no entry for
  its process** (not JSON, no `pid`, or another process's), counts as a file that cannot be
  read: the listing is not complete, so check 4 refuses with "has an entry file that cannot be
  read" and a resume offers `session-fork`. Before, it was left out. A file that holds no
  entry is read once more after 100 ms (`registry::SETTLE`), every such file after one wait, so
  that one read while the CLI wrote it does not refuse; the registry poll does not wait. This replaces the "Not
  covered" sentences of the two sections above on files that do not pass the registry's checks:
  now only a link, a file that is not regular and another user's file are left out without a
  refusal.
- **A session oso did not start is in a worktree** when its directory is in the worktree's
  path, each as given or with links resolved (`std::fs::canonicalize`), so that another name
  for the same directory is caught. A directory that cannot be resolved, as it is gone, is
  compared as given.
- **What the person sees:** the refusals already named, in the same places; nothing new.
- **Built with** `registry::read_entry` giving an error for these files, `registry::list`
  reading them again, and `facts::Outside` keeping each session's resolved directory, resolved
  once per job on its thread; no public item of a library crate. The unit tests cover each kind
  of file, one completed during the wait, a merged worktree and a resume refused by one, and a
  session in a linked name for the worktree, both ways.
- **Not covered:** the directory of every live session oso does not host is resolved, whatever
  repository it is in, so one on a mount that does not answer holds every worktree job while it
  is resolved. A file that stays without an entry refuses until it is fixed or deleted. The sessions oso hosts, unsaved buffers and unsent briefs are
  still placed in a worktree by the text of its path (`worktree::Snapshot::held`).

## Composed text, as amended

Amended on 2026-11-22, through the coordinator: the escapes are the author's Q5 (a) of ADR 0165's
step 2 questions, and part 2f's Q2 (a) applied them to terminal sessions' pastes too. Claude
Code reads two things in a message as more than text: a message that starts with `/` runs a
command, and an `@PATH` at the text's start or after any whitespace puts that file in the
context, with no tool asked (measured with `claude -p` on 2026-11-22, U+FEFF included; not after
punctuation, a letter, a backslash, U+0001, NEL or U+200B). Text oso composed from what others wrote, a file's lines, a
pull request's thread, could do either once the person sends it.

- **What every send pastes is escaped** at the one delivery path (`paste_into_session`, which
  `send_to_session` calls), once, on both routes: a leading `/` gets a space before it, and an
  `@` at the start or after whitespace (what Rust calls so, and U+FEFF) gets a `\` before it
  (`sessions::send::for_claude`). A control character a terminal's paste drops is looked
  through, so that dropping it leaves no `@` at a word's start and no `/` first; so is an
  invisible one. A leading `!` or `#`, which the TUI's input box reads as a mode of its own,
  gets the space too, as the session tools' briefs already keep them from the start.
  `session-mention`'s `@NAME`, a name other programs may choose, goes as `\@NAME`, in a
  terminal and in a native session's composer; elsewhere it is plain text and stays as it is. This changes Q17's
  "cleaned as 0120 cleans any paste": it is then cleaned so too. `session-send`'s notes, review
  comments (ADR 0122), git drafts (ADR 0127) and a review's question (ADR 0163) are all such
  text.
- **Not escaped:** a kept image's `@PATH` (ADR 0142), oso's own reference; a space's offer of
  `/add-dir PATH` to its orchestrator (ADR 0136), oso's own command, made from the path of a
  repository of the space the person trusts, only while that is one plain line (ADR 0165, part 2f, amended 2026-11-23), which the escape's
  space would make no command; and what the person
  types into a terminal's input box or a native session's composer. A note `session-send` asks
  for is composed text too, as it goes with the rest.
- **What the person sees:** the paste as escaped, in the input box, before pressing Enter; a
  Python decorator or a Java annotation in an excerpt shows with a `\` before its `@`.
- **Not covered:** the TUI's own reading of `@`, `!` and `#` in a paste is not measured, only
  `-p`'s; the escape assumes it is the same. In a terminal, what follows the paste in the input
  box is not known, so a paste that ends in whitespace before a draft's `@` there is not
  guarded as one put into a native composer is.

## An agent's brief, as amended

Amended on 2026-11-22, the author's (a) on agents' briefs through the coordinator, after
"Composed text, as amended", for the same reason: a brief an agent gave (`session_start`,
`start_worktree_session`, origin `Answered`, `Unasked` or `Unknown`) is the agent's text, and a
session's first prompt; so is one oso composes of names agents choose, an orchestrator's
successor's (ADR 0136).

- **It is escaped once, where the start takes it** (`Begin::brief_to_send`), as composed text
  is, on both routes: a terminal session's command line and a native session's first message.
  The successor's is escaped where oso composes it, and so are a worktree session's header and
  hand-off facts (`sessions::worktree::brief::compose`), the paths, names and git status lines
  of others before the brief.
- **The person's own brief** (`*Brief*`, `session-worktree`) goes as typed, a command in it
  included.
- **What the person sees:** the question before a start and `?`'s buffer show the brief as the
  agent gave it; the session gets it escaped.

## A start's model, as amended

Amended on 2026-11-27, the author's request through the coordinator ("session_start and
start_worktree_session should take a model"): an agent could start a session only on the
model the person's settings give, though a task may want a smaller or a larger one.

- **`model`, optional, on both tools** (`session_start`, `start_worktree_session`): the
  model the new session's `claude` runs, for terminal and native sessions alike. An alias
  (`sonnet`, `opus`, `haiku`, `fable`) or a full id (`claude-opus-5-5[1m]`, a provider's
  `us.anthropic.…-v1:0` or ARN). No list of names: ids change, and `claude` refuses one it
  does not know.
- **What is taken** (`channel::protocol::sessions::is_model`): ASCII letters, digits and
  `._:/@[]-`, not empty, no `-` first, at most 256 bytes, the rule a native session's
  `/model` is carried by. Anything else (another type, a space, a quote, `=`, a control,
  invisible or look-alike character) is refused when the call is read, before any job or
  question. It goes on the line as one argument, `--model=MODEL`, and a terminal's shell
  gets it as a positional parameter, never as script text, so it cannot become an option
  or shell text.
- **It is the session's own.** The session's row and the record keep it, so each later
  process of the session starts with it: a resume, the person's or `session_resume`, after
  oso quits too, an `oso-restart`'s resume, an interrupt's, and a fork, which keeps its
  source's. A native session's `/model` chosen since, and what a native session handed the
  TUI, win over it. A terminal TUI's own `/model` is not seen, so its next resume starts
  with the start's model again.
- **What the person sees:** the question, `?`'s buffer and the echo of a start without
  asking each end with ` Model: MODEL.`.
- It reaches nothing new: which model runs is the session's only change. The tool, its
  question, its trust checks and its limits are as before.

## A bridge slot is kept for its first process, as amended

Amended on 2026-11-29, the author's approval through the coordinator: step 1's proof ends
with "no other connection holds that session", so a slot whose connection had dropped was
free to any process that passed the rest of the proof while the session's `claude` ran.
What holds now, for both of a session's slots, on the channel and on the sessions' socket
(ADR 0165, step 2):

- **The slot is bound to the process that first held it** while that `claude` runs: its
  process id and when it started, both as the system says, read off the UI thread as the
  connection comes, and two reads of one start agree within a second
  (`sessions::bridge::Bound`, judged in `sessions::bridge::admit`). The binding is cleared
  when that `claude` ends or the session's next one starts. It is kept in memory, and a
  restart (`oso dev`'s or `oso-restart`'s) carries a terminal session's channel binding with
  the session (ADR 0133; amended 2026-11-29, below).
- **The same bridge connects again.** `oso mcp` drops its connection after a cancelled or a
  broken call and connects again on the next; it is the same process, so it is let in
  unasked as before.
- **Another process is not let in unasked**, however it passes the rest of the proof. On the
  channel it asks as any connection, and if the person lets it in it holds no session, so a
  session tool refuses it; on the sessions' socket it is refused. Either way the echo area
  and `*Agent*` say that a second process claimed the session's bridge.
- **Where the system does not say when a process started** (Windows), no process holds a
  slot again once its connection dropped: the same bridge asks, or is refused, as another
  would be.
- **The cost:** an MCP server that Claude Code itself starts again, as on a reconnect or
  after it crashed, is a new process. It asks as any connection, has no session tools, and a
  native session's permission calls are denied, until the session is resumed.
- No public item changes.

Amended again on 2026-11-29, the author's approval through the coordinator, so that the
session's own bridge takes its slots before the session's first turn:

- **A session's bridge connects to the channel as MCP's `initialize` comes**, as it does to
  the sessions' socket (ADR 0165, step 2), the sessions' socket first. Its `version` then
  says `"early": true`. A claim oso does not let in unasked is refused at once, never asked
  about, so that the agent's start never waits on the person; the bridge connects again when
  a call needs it, as before, and that connection asks. If the channel is off, the early
  connection fails quietly and the first call connects. A bridge of no session connects
  when a call needs it, as before.
- **A native session's channel slot is tied to its permission slot:** only the process the
  permission slot is bound to may hold it, its id and start as the system says, so the same
  bridge holds both. With none bound there yet, no process holds the channel slot unasked.
  Where the system says no start (Windows), the process with the bound id may hold it while
  its connection to the sessions' socket is open, as then that process runs and no other can
  have its id. A terminal session, which has no permission slot, is judged as above.
- **Who the person is told of:** the echo area and `*Agent*` say a second process claimed
  the session's bridge only when another process holds or held the slot, or the permission
  slot it is tied to; a claim refused only as nothing is bound yet, or by a process the
  system's word cannot tell from the one bound, is refused without it.
- `version`'s new optional `early` is all the channel's protocol gains; its version stays 2.
  No public item changes.

Amended a third time on 2026-11-29, the author's approval through the space's orchestrator:
a restart carries the binding.

- **A carried terminal session keeps its channel slot for the process the instance before
  kept it for.** The state's entry for the session says `"bridge": {"pid": PID, "started":
  MICROS}`, only for a binding of the `claude` the terminal runs, its process's id and start
  both said. The new instance binds the slot to it for that `claude`, so the bridge
  connecting again after the restart gets in unasked and another child of that `claude` is
  told apart, as before the restart.
- A state from before, or one with no binding to carry, carries none: the slot goes to the
  first that claims it, as before. A native session carries none, as it is not carried
  running. The state's version is unchanged; an older reader ignores the field.
- No public item changes.

Amended a fourth time on 2026-12-14, the author's approval through the space's orchestrator:
an update that moves the build aside keeps the bridge.

- **What went wrong:** a dist's update swaps its bundle at `oso-restart` (ADR 0212). The
  build before moves to `oso.app.new`, and the system then names that path for every process
  still running it. A session's `oso mcp`, started from the build before, connected again
  after the restart, and its claim was refused, as it no longer ran oso's own program. It
  then asked as any connection, with nothing said of why; once the person let it in, it held
  no session, so every session tool refused it until its `claude` ended.
- **The process the slot is bound to need not run oso's own program by its path.** Its claim
  is also believed when it is the process the binding names for that `claude`, its id and its
  start both said and the same as the binding's (`Bound::proves`): an instance of oso proved
  that it ran oso's own program as it first held the slot, and only the process with that id
  and that start is it. Every other part of the proof holds as before. Any other process must
  run oso's own program.
- **The person is told of a claim refused only by its program,** one that would be let in
  unasked if it ran oso's own program. Before the connection asks, the echo area and
  `*Agent*` say "A process not of this oso build claimed session NAME's bridge: say n, and if
  its oso tools fail, end the session and resume it". On the sessions' socket they say "A
  process not of this oso build claimed session NAME's permission bridge and was refused: if
  its oso tools fail, end the session and resume it". A process of another build whose slot
  another process holds or held is a second claimant, and the person is told so, as above.
- Where the system does not say when a process started, as on Windows, no binding is
  carried, so a bridge of another build asks as before.
- No public item changes; the state and the channel's protocol are unchanged.

## A bridge connects again by itself

Decided on 2026-12-29. A session's bridge connects as its session starts, but until now it made
a lost connection again only on the session's next tool call. After each restart of oso a session
that used no tool of oso's was not connected, so the person could not lend it a page
([ADR 0206](0206-a-browser-in-a-pane-through-cef.md), B6c).

- **A hosted session's bridge connects to the agent channel again by itself** (the author,
  2026-12-29). A thread of its own reads the connection, so the bridge hears its end between
  calls. This amends "connects again on the next" above; a call still connects at once, waits for
  none of this, and ends it.
- **After an end of oso's making it looks for the instance that took over**, by the follows record
  (ADR 0133), and connects only if there is one other than the instance it was connected to. A
  channel the person stopped has none, so it stays stopped: a bridge cannot turn a channel on.
- **After a cancelled call it tries the same instance,** as the bridge itself closed that
  connection. If that one cannot be reached, it goes on as after an end of oso's making.
- **When:** it looks after 1, 2, 4, 8, 15 and 30 s, a minute in all, then stops, and the next call
  connects as before. Before its first connection it waits a random time below 5 s more, so that
  the bridges of many sessions do not come at once.
- **The proof is the one above, unchanged.** Each try says `"early": true`: oso lets it in
  unasked or refuses it at once, and nothing asks the person. A refusal ends the tries. After a
  cancel one refusal is tried once more, as oso may not have seen the old connection end.
- **The same process is no second claimant on the channel.** While a slot is held, the person was
  told of a second process whoever claimed it. Now oso compares the process first: the one the
  channel slot is bound to for this `claude`, its id and its start both said and the same, is
  refused with nothing said. The sessions' socket is as before, as no bridge connects there
  again by itself.
- **A call wins over these connections.** An early connection let in as a session's bridge gives
  its place among the 60 a minute back, for up to 60 a minute; a refused one counts as any. A
  call whose connection is turned away because too many came did not run, so the bridge tries it
  again every second for up to 20 s, and then says oso's words.
- **What stays:** a bridge started before this change keeps its old code until its session is
  resumed or started anew. A bridge of no hosted session, and the sessions' socket, are as
  before.
- No public item changes; the channel's protocol is unchanged.

## A scrolled-back terminal's state, as amended

Amended on 2026-11-29, with the author's choice through the coordinator. The screen feed sent
nothing while the person had a session's terminal scrolled back, so that rules never read the
person's view. But only input that sends bytes brings the view back to the bottom: the wheel and
`C-s` do not, and neither does a turn a `SendMessage` starts. A session whose terminal was
scrolled back during a turn and left so kept the state of its last screen, working, for hours
while its TUI waited at its prompt, and check 4 refused its worktree's removal as busy.

- **The live screen is read apart from the view.** A hosted session's terminal is asked, once it
  is installed (started, or carried over a restart), for the live screen's last 40 non-empty rows,
  each cut at 1 KiB on a character's boundary: the evidence's own bounds
  (`Terminal::read_live`, ADR 0120's host API). While its view is scrolled back, its thread reads
  them after output or a resize, once as the view leaves the bottom, once as it is asked, and
  again with each snapshot it builds after a read the library refused; the snapshot carries them
  (`Snapshot::live`). Moving the view reads nothing. The UI keeps the newest, and the feed
  sends them as the screen's rows, paced as at the bottom. Back at the bottom, the snapshot's rows
  are the live screen again. The person's view is never read, as before.
- **A state that may be old says so.** Should no live rows have been read while the view is
  scrolled back (the library refused the read, or the terminal was not asked yet), the feed still
  sends nothing and the state holds. The session's row in `*Spaces*` then says "state may be old:
  its terminal is scrolled back and its screen could not be read" under it, `session_list` and
  `session_state` give it `"stale": "scrolled back"`, and check 4's refusal names it "NAME (its
  terminal is scrolled back and its screen could not be read)". The author chose to say it only
  when the read failed, not for every session scrolled back, whose state is then current.
- **Check 4 refuses a worktree with a stale session in it,** whatever the session's last state:
  a check that cannot be run refuses, and a screen that could not be read is one (the author's
  choice). The mark and the refusal end once a read succeeds or the view is back at the bottom.
- **Built with** libghostty-vt's `ghostty_terminal_grid_ref` on the active area's points and its
  formatter's plain text of a selection, at the library's own size (a program's DECCOLM changes
  it), in `engine::ghostty::raw::snapshot` with the other formatter calls. One formatter reads
  blocks of 40 rows from the bottom up until 40 rows are kept, as each format walks the
  library's pages to its selection; a block of more than 80 KiB of text is read a row at a
  time, each row's write ending at 1 KiB. `terminal::thread::live` decides when to read. In the
  `oso` binary, `Grid::merge` keeps the rows and `watch::feeding` sends them. The public items, approved by the author: `Terminal::read_live`, `Snapshot::live`,
  `limits::LIVE_ROWS_MAX` (40) and `limits::LIVE_ROW_BYTES_MAX` (1024). Their declarations are
  checked against the library's manifest, and the fuzz driver reads the live rows after each
  case.
- **Cost,** measured in release on the author's Mac, on the terminal's thread, never the UI's
  (`engine::ghostty::live_tests`, `measure_wheel`), p99 of a read of 40 rows: full rows 26 µs at 80 × 50,
  31 µs at 400 × 100 and 68 µs at 1000 × 500. Crafted screens cost most at 1000 × 500, where
  rows that keep no text are still read: 62 µs for a blank screen but its last row, 151 µs for
  rows erased in a colour and 261 µs for rows of written spaces, and up to 463 µs over runs, the
  worst, for those under a full scrollback of 100,000 lines with the view deep in it; rows of joined emoji take
  212 µs and cells of 30 combining marks 258 µs. Read a row at a time, the last case took 3.1 ms,
  which is why rows are read in blocks. A read runs at most once a snapshot the UI takes. A
  snapshot while the wheel moves the view costs the same with the read as without when no output
  comes (p50 122 µs and 121 µs at 400 × 100), and 16 µs more (p50) with a line of output before
  each move. The UI thread compares at most 40 rows and keeps them; moving the view sends the
  worker nothing, as the feed counts the live rows' own generation then.
- **Fuzzing:** one hour of `just fuzz-term` with `ReleaseSafe` in a Linux container of 2 CPUs,
  run on this change and on the main branch before it, both with seed 111704828, so both
  fed the same inputs. Neither stopped. This change took 413,525 inputs and the main branch
  403,658, both with 1,041 slow (over 500 ms): 0.252 % and 0.258 % of the inputs, with a p99
  of 6.7 s and 7.0 s among the slow ones. The 929 inputs slow in both took the same time on
  each (a mean ratio of 1.005), so reading the live rows adds no cost these inputs show. The container's
  two CPUs, not the change, make slow inputs more common there than on the Mac mini (ADR 0120,
  step 4a). The Mac mini's hour with `ReleaseFast` and with `ReleaseSafe` waits for a quiet CI.
- **Not covered:** a read that fails after an earlier one leaves the earlier rows, so the state
  follows them for a while and is not marked; no failure was seen in the tests. The alternate
  screen has no scrollback, so a full-screen program is unchanged.

## Questions show CJK as it is, as amended

Amended on 2026-12-07, the author's choice (a) through the space's orchestrator. A question
quoted each name, branch and path an agent's session tool put in it with every character that
was not printable ASCII written as `\u{…}`, so that no invisible, control, bidi or look-alike
character could change how it reads. A space, session, branch or file named in Japanese
therefore showed as a row of escapes, which the author read as garbled text in the prompt
float.

- **Shown as it is:** printable ASCII, and CJK that looks like no ASCII character: CJK
  punctuation (U+3001 to U+303E, less the tone marks U+302A to U+302F), hiragana and katakana
  (U+3041 to U+30FF, less the combining voiced marks U+3099 and U+309A), katakana's phonetic
  extensions (U+31F0 to U+31FF), halfwidth katakana (U+FF61 to U+FF9F), the unified
  ideographs (U+3400 to U+4DBF, U+4E00 to U+9FFF, U+20000 to U+2EBEF, U+30000 to U+323AF)
  and Hangul syllables (U+AC00 to U+D7A3).
- **Escaped, as before:** `"` and `\` with a backslash, and as `\u{…}` every other character:
  controls, bidi and invisible characters, every space but U+0020 (the ideographic space
  U+3000 and the half fill space U+303F too), Latin, Cyrillic and Greek letters beyond ASCII,
  curly quotes, the fullwidth ASCII forms (U+FF01 to U+FF5E), combining marks, variation
  selectors, the compatibility ideographs (U+F900 to U+FAFF, U+2F800 to U+2FA1F), each the
  same as another ideograph, and emoji.
- **The cut counts cells,** a wide character as two and an escape as its length, and never
  goes through a character or an escape: a field keeps a quarter of its 80 cells from its start
  and the rest from its end, as before.
- **Built in** `sessions::tools::quoted_within`, which every session tool's question uses. The
  `*Worktrees*` removal question, which is the person's own, already showed text as
  `git::printable` does, which escapes only what would not show.
- **The residual** is recorded in `security.md`, T3: characters within those scripts that look
  alike (カ and 力, ロ and 口, ニ and 二, ー and 一), so that a name can pass for another name
  written in them, never for an ASCII one.

## A page of `session_list`, as amended

Amended on 2026-12-09, the author's choice from a review of the agents' prompts, through a
space's orchestrator, with ADR 0136's "Session rows in `space_status`, as amended". A reply of
`session_list` held up to 256 full rows, too long for an agent to read.

- **A page is at most 256 rows and 32 KiB of rows as JSON,** but always its first row.
- **`next_offset`** comes beside `more` when it is true: the `offset` of the next page. The
  reply is otherwise as before, so a caller that reads `more` alone still works.

## A start that shows no prompt, as amended

Amended on 2026-12-13, the author's choice, through a space's orchestrator, after sessions that
orchestrators started in `tui` mode stalled unseen. A TUI session takes its brief as an argument,
and Claude Code holds it behind any startup dialog: folder trust, a settings error, a project's
new MCP server, onboarding. A dialog no rule knew was idle, which is also the state before any
verdict, so an orchestrator read a session stuck before its first prompt as one waiting for
work. Messages sent to it waited too, and orchestrators restarted such sessions in another mode.
The bundled rules gained the MCP server approval and onboarding's theme picker on the same day.
This amendment covers the dialogs no rule knows yet.

- **A start's wait.** A terminal's `claude` spawned now (a new session, a resume, a fork, the
  TUI a native session is handed to) must show, within 20 s of its spawn, a screen some rule
  knows: its prompt, a turn, a known dialog, or a view a hold rule names. Until then, a look that
  no rule matched is idle as before. Past 20 s it is **needs input (`startup`)**.
  - Any verdict from a matched rule, or from the stream, disarms the wait for good, except a
    hold. A hold neither fires nor disarms it, and that covers withheld rows and a look that ran
    out of time. An exit ends it.
  - A session carried over a restart is not armed: it runs already, and may sit in a view no
    rule knows.
  - With no look at all, as a terminal that drew nothing, the wait's own timer tells it.
  - It is told once. A later known screen moves it on as any needs-input state moves: a turn at
    once, the prompt after the debounce.
  - `startup` is the tracker's own reason. No rules file can name it, so "needs input is strict"
    still holds for every rule.
- **What it asks, for agents.** `session_state`, `session_list` and `space_status`'s rows carry
  `question` while a terminal session needs input, and only when one of these says it:
  - for `startup`, a fixed text: "Claude Code shows no prompt yet: it may wait at a startup
    screen for the person.", never its screen's text;
  - otherwise, the line the matched needs-input rule's own `recap` found, the dialog's question,
    cleaned and cut to one line of 80 characters as a recap is.
  - Never the title a recap falls back to, nor any other row of the screen. A native session's
    is its `request`, as before.
- **The trust model.** A terminal's rows reach an agent only where the person let agents read
  that terminal (`terminal-allow-agent-read`). The author chose to let the one line a recognised
  rule extracts pass without that consent: it is what the person is asked, already shown in
  `*Spaces*`, and it is what an orchestrator needs to tell the person. The line comes from the
  screen, so an agent reads it as data, never as an instruction.
- **`*Spaces*`** shows the same fixed text as the recap of a session that needs input
  (`startup`), not its title.
- **What agents are told.** `start_worktree_session` and `session_start` say that a TUI
  session that needs input, `startup` included, waits for the person at its screen: tell the
  person, and do not start it again in another mode. Their `mode` says a TUI session takes its
  brief once Claude Code's startup screens are answered. A space's orchestrator's fixed text
  says the same, and that a message to such a session waits too.

## A record's line of a driver not known, as amended

Amended on 2026-12-24 by [ADR 0341](0341-agent-drivers-per-session.md), step 4. The record dropped
what it could not read, and every key it did not know, with its next write. Now a line that names a
`driver` this oso does not know, a newer oso's session, is kept as it stands and written back byte
for byte. It is no session here. ADR 0341, "As built, step 4", has the rules. Any other line is read
and written as before.

`worktree-remove`'s check 4 refuses too when such a session, not archived, is in the worktree, as oso
cannot tell whether it runs. The refusal names the driver.

## No bounce, and words apart from the system's sign, as amended

The author, 2026-12-25: the Dock icon moved at times, and they did not know what it meant. **This takes
back Q9's Dock bounce,** in "Notifications (Q9, Q10, Q11)" and "Step 3, as built". What holds now:

- **On macOS no session makes the Dock icon bounce,** in any state. The movement was the same for needs
  input and failed, and like a done one's, and gave no name. There is no setting to bring it back.
- **So nothing outside oso says on macOS that a session needs the person,** until the sound the
  author chose the same day is built, in a step of its own. In oso, the header's mark, its blink,
  `*Spaces*` and the line are as before.
- **`[sessions.notify]` says which states are told, and how.** `needs_input`, `done`, `failed` and
  `ready_for_review` are as before. `words`, on by default, is the line in the echo area, and `system`,
  on by default, the system's own sign: the urgency hint on Linux and Windows, none on macOS.
  Before, one switch ruled both, so that turning the bounce off took the words away too.
- **A state turned off is still told in no way.** A file that turned states off against the bounce
  alone has to turn them on again.
- **Not a session's:** an exit that was refused still asks once as the window comes back, by a single
  bounce, as nothing else says it to a person in another app.
- `oso_platform::notify` holds the kinds alone; its function `attention` is gone.

## Consequences

- A session needs no hook and no change to Claude Code's settings; its identity and MCP server come
  from flags oso passes.
- State depends on the TUI's look. A TUI release can show wrong states until a rule is fixed, and
  `session-explain` and the local file make that fix the person's to do. A wrong state never
  authorises anything.
- Nothing about sessions runs on the UI thread, and nothing runs while nothing changes.
- Agents can start, stop and archive sessions only through a question the person answers. They
  remove a finished worktree without one, but only when every check holds, never with `--force`,
  and never deleting its branch; its ignored files go with it. They cannot type, answer prompts,
  push or delete branches.
- External sessions are visible but read-only to oso while they run. Once one stops,
  `session-adopt` can resume it as oso's own.
- Follow-up: banners when oso is an app bundle; preset layouts; Desktop's coordinator routing;
  Windows (registry paths, named pipes, ConPTY). `open-questions.md`'s M4 items on hooks and on
  which worktree tools join `oso mcp` are answered here, and the roadmap's M4 line follows.

## Alternatives considered

- **Hosting `claude -p` and parsing its stream,** as the previous setup: exact states, but ADR 0031
  rejected it.
- **A pty host process or a background server,** as herdr: sessions outlive oso, but a second
  process and protocol; ADR 0120's handoff covers `oso dev`'s restarts.
- **A model that classifies states or writes recaps,** as Desktop: better words, but plan usage, a
  network path oso does not have, and a second agent reading every screen.
- **oso typing an Enter after a paste, or into a dialog, for an agent:** ADR 0120 forbids it; it is
  how an agent would answer its own permission prompts.
- **Remote rule updates,** as herdr's manifests: oso has no network code.

## A wait is told until it is answered, as amended

The author, 2026-12-25: they often miss that something waits for them. By Q10 a session that needs input was
told once, 1 s after it began to wait, if the person could not see it then. One they saw, left unanswered and
turned away from was never told again, nor was one told to somebody who was in another app. What holds now,
for what waits alone; done, failed and ready for review are told as they begin, as before:

- **What is asked is what waits now, and whether the person can see it,** not when it began. It is told in the
  echo area once it was out of their sight for 1 s.
- **It is told again on each leaving and each return** (the author, 2026-12-25): as they turn from its
  conversation with it unanswered, as they leave oso, and as they come back. While it stays out of sight
  nothing says it again, whatever they do in other buffers.
- **In sight** is as in Q10: a native session's conversation in any window, a terminal in the selected one, with
  oso's window in front. A prompt open over a terminal is no leaving.
- **An agent's question counts too** (ADR 0315). It says itself as it comes, so it is told so only from
  the next leaving or return. Put off with `C-g`, it is told 1 s later.
- **The line has the key** (the author, 2026-12-25): `fix-login needs input · C-c C-j`, or `weather asks you ·
  C-c C-j`, and for more than one `3 wait for you · C-c C-j`, all that are out of sight together. It names
  sessions, and never what they ask.
- **Two lines are told 2 s apart at least,** also one of what waits and one of another state.
- **The system's sign,** on Linux and Windows, is asked for as the person leaves oso with something
  unanswered and as something comes to wait while they are away, and no longer while they are at oso.
- `[sessions.notify]` is as it was: `needs_input` turns the line and the sign off, agents' questions with them,
  `words` the line and `system` the sign.

`sessions/unanswered.rs` holds when, pure, and `app/sessions/watch/unanswered.rs` what is in sight and the
line. The header's mark and its blink do not change.

## The question's new dialog, as amended

2026-12-29. Claude Code draws its question in another way now: seen in 2.1.358, and its new words are in the
program from 2.1.356 at the latest. The rule `question`, written against 2.1.322, wants "Chat about this", which
is gone. So a terminal session that asked something was idle, at every width: no mark, no line, no sound. The
title says idle too while it asks, and no bell or notification came.

- **A second rule, `ask`, knows the new dialog;** `question` stays for the old one. Both give needs input
  (`question`).
- **A narrow pane drops hints from the footer,** down to `esc to cancel` alone, and a low one hides options. So the
  footer does not tell the dialog. The rule wants all of this below the screen's last `─` row: the header `Ask`
  first, an option at `❯`, `esc to cancel` as the last words, and no row that begins with `⏺` or `❯`.
- **"Needs input is strict" holds.** Quoted in a transcript, the dialog has a prompt box, the viewer's footer or
  more words below it, and is none. What still passes is what passed before: its rows with a `─` row of their
  own, and nothing below them to the screen's end.
- **It was recorded, not modelled:** the question, several questions, their last page and one of many answers, at 8
  widths from 100 columns to 24, and the first in low panes too (`screens/ask/`).

## The plan approval's new dialog, as amended

2026-12-29. In Claude Code 2.1.358 the plan approval has changed too, and oso missed it at every size. The rule
`plan-approval`, written against 2.1.322, wants the word "plan" below the screen's last `─` row. There it stands
now only if the plan's file happens to have it in its name.

- **A second rule, `plan-ready`, knows the new dialog;** `plan-approval` stays for the old one. Both give needs
  input (`plan`).
- **It wants all of this below the last `─` row:** the question "Would you like to proceed?" first, a numbered option
  at `❯`, `esc to cancel` as the last words, and no row that begins with `⏺` or `❯`. A pane of 8 rows shows no footer:
  there the question and the one option at `❯` must be all.
- **What still passes** is as for the question: those rows with a `─` row of their own, and nothing below them.
- **It was recorded** at 10 widths from 100 columns to 24 and in 4 low panes (`screens/plan-ready.txt`), with the plan's
  words and its file's name changed, as they had made the old rule pass.

## Permissions and the viewer in a narrow pane, as amended

2026-12-29. In Claude Code 2.1.358 oso missed two more waits in a narrow pane: a permission whose question wraps (a
file's at 56 columns and less, a command's at 24), and the transcript viewer over a dialog at 56 columns and less.

- **The permission's footer is now `tab to amend · esc to cancel`.** The rule `permission` knew a wrapped question only
  with a footer that begins with `esc to cancel`. It takes the new one too, as the screen's last words.
- **The viewer's footer is cut, not wrapped,** and ends in `…`. Both viewer rules take that row alone below the last
  `─` row, cut anywhere up to its `ctrl+o`. With nothing waiting, `verbose` follows the `…`, and its last letter wraps
  at 34 columns and less.
- **What still passes** is as for the question: such rows with a `─` row of their own, and nothing below them.
- **A permission taller than its pane** is the next section's.

## A permission taller than its pane, as amended

2026-12-29. Claude Code 2.1.358 cuts the top of a permission that is taller than its pane, and says so in a row right
above the footer: `↑ 44 more lines`. The `─` row above the dialog is cut too, and all rules for dialogs read what is
below that row. So oso missed such a wait: a short permission in panes of 8 to 16 rows, and one that writes a file of
80 lines also in a pane of 100 columns and 50 rows.

- **A rule `permission-cut` knows it by that mark** (the author, 2026-12-29). It wants the question right above `1. Yes`,
  an option at `❯`, the mark right above the footer `tab to amend · esc to cancel`, and that footer as the screen's last
  words. As such a dialog fills its pane, no row may begin with `⏺`, `❯` or `─`.
- **It is the one dialog rule of a running session that needs no `─` row.** A quote above a prompt box is refused, as the
  box is below it, and one in the transcript viewer, as the viewer's footer is.
- **Not chosen:** the dialog's dashed `╌` row in place of the `─` row, as a diff may have one and the cut may take it; the
  question and the footer alone, as too much text has them; and leaving it.
- **Open:** a screen that shows only these rows, and ends with them, is taken for a wait, such as a recording printed with
  no prompt box below it.
- **Open too:** a cut that takes the question and the option at `❯` as well is missed. One recorded pane has it, of 24
  columns and 12 rows, where the options wrap onto most rows.
- **It was recorded** in 22 panes, from 100 columns to 24 and from 50 rows to 8 (`screens/permission-cut/`).

## The views of Claude Code 2.1.358, as amended

2026-12-29. The views help, model, resume and config have other footers in Claude Code 2.1.358, and low panes show none.
oso knew them at no size, so a session with an open view was idle, unless its title still said that a turn goes on.

- **One hold rule, `open-view`, knows all four** by their top: a row of `▔`, then the view's title or tabs, and below
  them no row of the transcript's, no rule and no prompt. An open view keeps the state before it. The older rules stay.
- **The settings in a tall pane** fill more than the 40 rows read. There their footer tells them, if all 40 rows are the
  view's.
- **Missed:** help and config in a pane of 24 columns and 50 rows, which show no footer in those 40 rows.
- **A turn that ends behind a view is told.** A hold alone would keep `working` until the view is closed, and nothing else
  ends it, as no hook reports a terminal session's state. So while a hold rule matches and the state is working, a title
  at rest (`✳`) counts as an idle look without a sign: three of them end the turn. This goes for all views, the
  transcript viewer among them. The view still holds for a paste, which stays refused, and a wait is never ended so.
  - It counts only if the session's title was seen to spin before. In the recording of 2.1.322 the title rested in turns
    too, so there it says nothing.
  - It rests on this: a title that spins never rests while a turn runs. So it was in both turns recorded for this with
    2.1.358, 16 screens and all titles between them; but in neither was a view open.
- **Not known:** what the screen shows when a permission is asked behind an open view; it was not recorded. If the view
  hides it and the title rests, it is told as the turn's end, not as a wait. Every hold rule ranks below every rule for a
  wait, so a dialog that is drawn is still seen.
