# 0261. `M-!` and `M-&`: a shell command from any buffer

- Status: Accepted (the author, 2026-12-11, through the coordinator), amended by 0349 (a recipe runs in
  the buffers of `M-&`) and 0374 (a command from a session's composer)
- Date: 2026-12-11

The author approved the draft with each recommended choice: a second `M-&` asks `Use a new
buffer?` and runs in `*Async Shell Command*<2>` on `y` (Q1); `oso dev`'s handoff refuses while an
`M-&` runs (Q2); `C-u M-!` runs once and inserts at every cursor (Q3); `Sink::Stdout` is added to
the process module, with its REVIEW.md gate and the public API snapshots of oso-platform and
oso-core (Q4).

## Context

The author, in a dired listing: "dired の M-! ってないのか" (is there no `M-!` in dired?). oso has
neither `M-!` (`shell-command`) nor `M-&` (`async-shell-command`); `keys.rs` only translates the
chord. The author chose these two, not dired's `!` and `&` on marked files and not `M-|`.

In Emacs, `M-!` reads a command in the minibuffer, with its own history
(`shell-command-history`), and runs it with `shell-file-name` and `shell-command-switch` (`$SHELL`
and `-c`) in `default-directory`. Standard input is `/dev/null`; standard error joins standard output
in one stream. Output that fits the echo area is shown there; longer output is shown in
`*Shell Command Output*`, in another window. The buffer holds the output either way. With no output
the echo area says `(Shell command succeeded with no output)` or `(Shell command failed with code N
and no output)`. `C-u M-!` inserts the output at point, and a read-only buffer refuses it. A command
that ends in `&` runs as `M-&` would. Emacs waits for the process, and `C-g` kills it.

`M-&` runs the command with its output streaming into `*Async Shell Command*`, shown in another
window. When it ends, the echo area says `COMMAND: finished.` or `COMMAND: exited abnormally with
code N.` If a command is already running in that buffer, the default `async-shell-command-buffer`
(`confirm-new-buffer`) asks `A command is running in the default buffer. Use a new buffer?` and
runs it in `*Async Shell Command*<2>` on yes. With a process running, `C-x C-c` asks `Active
processes exist; kill them and exit anyway?`.

oso differs from Emacs in ways that matter here:

- Only `oso-platform::process` spawns, with an allowlisted environment and an executable found by
  its rules ([ADR 0010](0010-process-and-network-policy.md),
  [ADR 0047](0047-process-spawning-and-restart-handoff.md)). The UI thread never waits on a process.
- An app launch takes the person's login-shell environment once, at start
  ([ADR 0187](0187-oso-starts-as-a-macos-app.md)), so oso's own `PATH` is the login one.
- The agent channel ships in release builds. Every command declares its reach, and anything that
  spawns a process is `Person` ([ADR 0085](0085-agent-channel-and-oso-mcp.md)).
- A buffer has a directory it stands in ([ADR 0141](0141-the-directory-a-buffer-stands-in.md)). A
  terminal's program can move the directory its prompts start in (OSC 7), but never where a process
  starts.
- Secret buffers withhold their text, and prompts opened over them withhold their answers
  ([ADR 0044](0044-control-socket-trust-and-secret-buffers.md),
  [ADR 0079](0079-state-and-restarts-around-a-secret-buffer.md)).
- git's long runs already show the closest pattern: a process group of its own, output streamed into
  `*git log: NAME*`, `C-g` sending `SIGTERM` and then `SIGKILL`, and `C-x C-c` naming the run
  ([ADR 0127](0127-source-control-and-github.md), `git/long.rs`).

## Decision

### Commands and keys

- **`shell-command` (`M-!`) and `async-shell-command` (`M-&`)** in the global map. Both are
  `Person`. Their argument is read in a prompt, `Shell command: `, with the history
  `shell-command`, which the two share as in Emacs. The prompt names the directory, `Shell command
  in ~/src/oso: `, as Emacs's `shell-command-prompt-show-cwd` does: the person sees where it runs
  before `RET`.
- **`shell-command-interrupt` (`C-c C-c` in `*Async Shell Command*`),** `Person`: sends `SIGINT` to
  the command's process group, as comint's `C-c C-c` does.
- **An empty command does nothing.** A command of more than 64 KiB is refused.
- **`M-!` with a command that ends in `&`** (after trailing blanks) runs as `M-&`, as Emacs does.
- **In a terminal, `M-!` and `M-&` go to the program** under semi-char mode's rule: only `C-x`,
  `M-x`, the `C-c` prefix, `C-q`, `C-g` and the keys [ADR 0120](0120-the-terminal.md) lists stay
  oso's. `M-x shell-command` and copy mode reach oso's.
- **Unix only.** On Windows both say `Shell commands are not supported on Windows yet` and start
  nothing. The process group, the session and the shell's `-c` below are Unix's.

### What runs, and where

- **The shell** is the terminal's ([ADR 0120](0120-the-terminal.md), Q18), found the same way
  (`terminal::hosted::find_shell`): `[terminal] shell`, else `$SHELL` if absolute, else the
  account's shell, else `/bin/sh`. Emacs's `shell-file-name` comes from `$SHELL` too, and one
  setting names the person's shell for both.
- **The argv is `[SHELL, "-c", COMMAND]`.** `COMMAND` is the person's string, whole, as the one
  argument after `-c`. oso builds no command line: it adds nothing to the string and quotes
  nothing. Not `-l` and not `-i`, as Emacs passes neither: zsh reads `~/.zshenv` only, and bash
  reads no startup file.
- **The directory** is the one the buffer stands in (ADR 0141), by the rule for starting a process:
  a listing's own directory; a file's directory; a plain terminal's start directory, never what its
  program last sent (ADR 0141, Q3); a hosted session's directory. The prompt names this directory,
  so what the person sees is where it runs.
- **Through `oso_platform::process::spawn`,** with:
  - `Executable::absolute(shell)`;
  - `project`: the project of that directory, if there is one, so that it and everything under it
    stay out of `PATH`, as for a terminal;
  - the module's allowlist, which carries oso's `PATH` filtered by its rules. After an app launch
    that is the login shell's `PATH` (ADR 0187); from a shell it is that shell's. ADR 0187 changes
    only where the rules start, as for every child. Nothing runs a login shell again;
  - `inherit`: the terminal's `SSH_AUTH_SOCK` and `[terminal] env` names;
  - `set`: `SHELL` (the shell used) and `TERM=dumb`, as Emacs gives a child with no terminal, so
    that programs write no colors and start no pager;
  - standard input closed (Emacs's `/dev/null`);
  - standard output piped, and standard error into the same pipe (below);
  - `own_session: true`: a process group of its own, which `C-g` and quitting reach, and no
    controlling terminal, so `sudo` or `ssh` asking for a password fails at once instead of
    waiting on oso's terminal, as in a GUI Emacs;
  - `args_logged: false`: the log line gives the argument count, not the person's command
    ([ADR 0145](0145-searching-past-agent-conversations.md)'s rule for what came from outside oso
    or what a person wrote).
- **One stream, in order.** A new `Sink::Stdout` for `stderr` in `oso_platform::process` makes
  standard error a copy of standard output's descriptor (a `posix_spawn` `dup2` file action), so the
  two interleave as written. This is Emacs's default (`shell-command-default-error-buffer` is
  `nil`). It is a new public variant in the process module, a REVIEW.md gate, and the public API
  snapshot changes.
- **Off the UI thread.** A thread per command, `oso-shell`, finds the shell, spawns (which reads the
  file system for `PATH`), reads the output and waits. It hands output to the UI thread in pieces,
  at most every 30 ms, with the waker, as `grep` and the git log do.
- **Opening a file or a project still runs nothing.** A command runs only from the person's `RET` in
  the prompt. A restricted project changes nothing: the person runs it, as a terminal runs there
  ([ADR 0120](0120-the-terminal.md), Q18).

### `M-!`: running, and what the person sees

- **oso never waits.** The prompt closes, and the echo area says `Shell command… 3 s  (C-g stops
  it)` each second, as a commit's run does, unless something else was said since. The person may
  keep working.
- **`C-g` stops it.** It quits what is innermost as before (a prompt, keys in progress, an
  isearch). When none of those is open, `C-g` sends `SIGTERM` to the command's group, then
  `SIGKILL` after 5 s, as git's long runs do. A second `C-g` sends `SIGKILL` at once. The echo area
  says `Shell command stopped`.
- **One `M-!` at a time.** Another `M-!` while one runs says `A shell command is running: C-g stops
  it`. `M-&` still runs.
- **When it ends,** `*Shell Command Output*` is emptied and given the whole output, as Emacs's is.
  Then:
  - **No output:** `(Shell command succeeded with no output)`, or `(Shell command failed with code
    N and no output)`, or `(Shell command killed by signal NAME)`. The buffer is not shown.
  - **One line** (one trailing newline removed, at most 1 KiB): the echo area shows it. A failure
    adds `  (exit N)` after it. The buffer is not shown.
  - **More:** the buffer is shown in another window, as `*Help*` is
    ([ADR 0247](0247-help-in-another-window.md)), at its start, and `q` closes a window made for it
    ([ADR 0245](0245-q-deletes-a-window-made-for-display.md)). A failure says `(Shell command failed
    with code N)` in the echo area.
- **`*Shell Command Output*`** is an internal buffer: read-only, in `ShellOutput` mode, never saved,
  listed by `C-x b`, killed by `C-x k`, and not carried over a restart.

### `C-u M-!`: output at point

- **Refused in a read-only buffer** before anything runs, with Emacs's message `Buffer is
  read-only`. A terminal, a listing and every internal buffer are read-only.
- **The command runs once.** Its output goes in at every cursor, as `yank` does with several. Each
  place is kept as a mark that moves with edits while the command runs. Each cursor ends before
  its copy, and the mark after the primary's, as Emacs leaves point and mark. Nothing is shown in
  the echo area but a failure's `(exit N)`.
- **If the buffer is killed or became read-only while it ran,** the output goes to `*Shell Command
  Output*` instead, which is shown, and the echo area says why.
- **One undo step** takes the whole insert back.
- **The region is left alone:** replacing it is `C-u M-|`, which is not part of this ADR.

### `M-&`: in the background

- **`*Async Shell Command*`** is shown in another window at once, as `*Help*` is, and the output is
  appended as it comes. The window follows the end while point is at the end, as `*Messages*`
  does. The buffer is internal and read-only, in `ShellOutput` mode, never saved and not carried
  over a restart.
- **When it ends,** the buffer ends with a line in Emacs's words, `Process finished` or `Process
  exited abnormally with code N`, and the echo area says `COMMAND: finished.` or `COMMAND: exited
  abnormally with code N.`, with the command cut to 60 characters.
- **A second `M-&` while one runs in `*Async Shell Command*`** asks, as Emacs's default
  `confirm-new-buffer` does: `A command is running in the default buffer.  Use a new buffer? (y or
  n)`. `y` runs it in `*Async Shell Command*<2>` (the next free number); `n` runs nothing.
  A finished command's buffer is emptied and reused without asking.
- **At most 8 run at once.** A ninth says `8 shell commands are running` and starts nothing.
- **`C-x k` on a buffer whose command runs** asks `Buffer *Async Shell Command* has a running
  process; kill it? (y or n)`, as Emacs does. `y` ends the group as `C-g` ends `M-!`'s.
- **`C-u M-&`** runs as `M-&`. Emacs's output into the current buffer is not part of this ADR.

### A listing after a command

- **When a command ends, each listing of the directory it ran in is listed again**
  (`ListingRequest::Revert`), shown or not, keeping point on the same name. It costs one directory
  read on the lister's thread. A shown listing is already listed again within a second of its
  directory changing ([ADR 0134](0134-a-directory-editor.md)); this makes it immediate, and covers a
  listing not shown and a change in a subdirectory the watch does not see, as Emacs's dired does
  after its own shell commands. Listings of other directories wait for their watch or `g`.

### Limits

- **Output of `M-!`:** at most 32 MiB. Past it the group is stopped as `C-g` stops it, the buffer
  keeps the first 32 MiB, and the echo area says `Shell command output passed 32 MiB: stopped`.
  `yes` cannot fill the memory.
- **Output of `M-&`:** each buffer keeps its last 8 MiB, in whole lines, as the git log keeps its
  last 4 MiB, and the command goes on: a server's log can run all day.
- **Encoding:** bytes are decoded as UTF-8 on the reader's thread, a sequence split across two
  reads joined first, and invalid bytes become U+FFFD. `\r\n` becomes `\n`.
- **What a terminal would draw:** escape sequences and control characters other than tab and
  newline are taken out, and the part of a line a carriage return rewrote is dropped, by the git
  log's rule (`git`'s run text made safe to show), so a progress bar leaves its last state.
- **Very long lines:** a line longer than 64 KiB is broken into lines of 64 KiB, so that one line
  never costs the UI thread a frame.
- **A command that never exits:** `M-!` has no time limit; it is the person's, as a commit is. The
  echo area counts, and `C-g` stops it. `M-&` runs until it ends or is stopped.
- **A program left in the background** (`sleep 100 &`): once the shell has ended, what the pipe
  still holds is read for at most 200 ms, as the git log does, and the pipe is then left. The group
  is not killed: what the person put in the background keeps running, as in Emacs.
- **Each piece** that reaches the UI thread is at most 64 KiB, and pieces wait at most 16 deep, so
  a command that writes faster than the UI takes waits on its pipe.

### Agents, secrets and the log

- **No agent path.** `shell-command`, `async-shell-command` and `shell-command-interrupt` are
  `Person` and join the guard test's `PERSON` list. `look` and `change` (`run`) refuse them with
  `shell-command needs a person at the keyboard`. `commands` does not list them, so an agent learns
  only that no such command is available to it. There is no other way in: the channel sends no
  keys, `execute-extended-command` and macro replay are `Person`, and a question a command asks is
  answered only from the keyboard.
- **When `[terminal] commands-from-shell` is built** ([ADR 0120](0120-the-terminal.md), Q5), these
  three join the names that can never be listed: a shell asking oso to run a shell command gains
  nothing but a way around the prompt.
- **What a command prints is the person's.** `*Shell Command Output*` and every `*Async Shell
  Command*` are withheld from agents (`Buffer::withhold_from_agents`), as `*git log: NAME*` is: a
  command may print a token. The echo lines that carry output or the command's text are said with
  `Editor::echo_withheld_text`, so neither the control socket nor the channel reads them, and they
  do not enter `*Messages*`. A line with neither, such as `(Shell command succeeded with no
  output)`, is a plain message.
- **The prompt's text is withheld from agents** while it is open, as a terminal's draft is, and the
  command never enters the log (above).
- **Secret buffers ([ADR 0079](0079-state-and-restarts-around-a-secret-buffer.md)):**
  - A prompt opened while a buffer that may hold secrets is shown gives nothing to `get-state` and
    enters no history, by ADR 0079's rule; this command adds nothing to it.
  - `C-u M-!` into such a buffer is the person's edit, as `yank` is: it follows that buffer's rules
    (no emergency copy, secure input, withheld text) like any insert.
  - Output buffers are never saved and never copied for an emergency: like terminal text
    ([ADR 0120](0120-the-terminal.md)), it never reaches the disk.

### Quitting and restarting

- **`C-x C-c` names running commands** with the turns, terminals and git runs it lists
  ([ADR 0133](0133-keeping-terminals-over-an-update.md), Q5): `1 shell command running in *Async
  Shell Command*`, and asks, as Emacs's `Active processes exist` does. A running `M-!` counts
  too. Quitting sends each group `SIGTERM`, then `SIGKILL` at once, as git's long runs do: oso does
  not wait as it goes.
- **`oso-restart` cannot carry them:** a pipe has no screen to re-encode, unlike a terminal's PTY.
  Its question names them as quitting's does, and they end with the old instance.
- **`oso dev`'s handoff** refuses while one runs (`check-handover`: `a shell command runs in *Async
  Shell Command*; C-c C-c or C-x k there stops it`), as a running terminal did before ADR 0120's
  step 11. A restart never kills what the person started without asking.

### Code

As built, the thread and the glue are one private module of the app, so no row of
`guardrails/layers.txt` changes:

- `app/shell_command.rs`: runs requests, appends output, ends groups at quit, and reverts listings.
  `app/shell_command/run.rs` is the thread, on git's long run (`git::Long`, which now takes a child
  whose standard error joins its standard output, and gains `kill` and `interrupt`), and
  `app/shell_command/text.rs` the decoding, the line limit and the messages, on the git log's
  cleaning (`vcs::commit::log_lines`).
- `commands/shell_command.rs` and `bindings/shell_command.rs`: the commands and the keys. They ask
  the host through `ShellCommandRequest` in oso-core's `editor::shell_command`, which also keeps the
  output buffers that run (`Editor::set_shell_running`, `Editor::shell_runs`), the places of a
  `C-u M-!` (`Editor::hold_shell_places`, `Editor::insert_shell_output`) and the directory a process
  starts in (`Editor::process_directory`).
- `oso_platform::process::Sink::Stdout`: new public variant. Public API snapshots change for
  oso-core and oso-platform.

### As built

- **A fourth command, `async-shell-command-new-buffer`** (`Person`), is what `y` to the second
  `M-&`'s question runs: the host keeps the `M-&` that waits until the question closes.
- **`C-x k` on a buffer whose command runs** asks oso's existing question, `*Async Shell Command*
  runs a program; kill it anyway? (y or n)`, not Emacs's words. Killing it stops the command as `C-g`
  stops `M-!`'s.
- **`*Shell Command Output*` is emptied as `M-!` starts,** as Emacs's is, and marked running, so
  that `C-x C-c`, `oso-restart` and `check-handover` name a running `M-!` too. `C-g` stops an `M-!`
  only while its buffer runs.
- **An `M-&` that a signal ended** ends its buffer with `Process killed by signal NAME`, and one
  stopped with `Process stopped`; the echo area says `COMMAND: killed by signal NAME.` or
  `COMMAND: stopped.`
- **The prompt's text** was already withheld: the agent channel gives neither the label nor the text
  of a prompt the person opened.
- **Quit-when-idle** does not wait for a shell command: an `M-&` may run all day. Its exit asks as
  `C-x C-c` does, so it stops and says so while one runs.

## Changes to accepted ADRs

- [ADR 0047](0047-process-spawning-and-restart-handoff.md), the module's streams: a child's standard
  error may now go into the pipe of its standard output (`Sink::Stdout`).
- [ADR 0120](0120-the-terminal.md), Q5, the commands that can never be listed in `[terminal]
  commands-from-shell`: also `shell-command`, `async-shell-command` and
  `shell-command-interrupt`.

## Consequences

- `M-!` works from dired, a file, `*scratch*` or a session's terminal copy, in the directory the
  prompt names, and oso stays responsive while it runs.
- `M-! git log --oneline -3` shows three lines in a buffer; `M-! pwd` says the directory in the
  echo area; `C-u M-! date` inserts the date.
- Unlike Emacs, oso keeps working while `M-!` runs. `C-g` stops the command only when it has
  nothing else to quit, so a prompt opened meanwhile takes the first `C-g`.
- Unlike Emacs, short output and the end messages that carry output do not enter `*Messages*`,
  which agents can read. The output buffer still holds it.
- A command that asks for a password fails at once: there is no terminal to ask on. The person
  runs such a command in a terminal.
- No dev restart while an `M-&` runs.
- Windows waits for its own step.
- Tests: unit tests for the decoding, the limits, the `&` rule, the read-only refusal, the
  insert's marks, the short-output rule and its messages, the reach of the three commands and the
  listing's revert; the process module's for `Sink::Stdout`; filtered e2e flows for `M-!` from a
  listing and `C-g` on a command that never ends.

## Alternatives considered

- **Run `M-!` on the UI thread, as Emacs does:** oso would freeze until it ends. The hard rule
  forbids it.
- **Block the window while `M-!` runs:** nearer Emacs, but the person can do nothing, and a
  long-running command holds the whole editor, as it does in Emacs today.
- **A login shell (`-l`) for each command:** what ADR 0187 does once at launch would then run again
  each time, and a slow profile would delay every command. Emacs passes no `-l`.
- **Two pipes, read as one:** needs no new variant, but the order of standard output and standard
  error between reads is lost; `make` errors would land away from the line that caused them.
- **`2>&1` added to the command:** oso would build a command string, which the rule against
  building shell text forbids, and it breaks commands that end in a comment or a heredoc.
- **A new terminal for each command:** escape sequences would work and a password prompt could
  ask, but output would not be plain text a person can search and copy as a buffer, and `C-u M-!`
  has no terminal to read from.
- **For a second `M-&`, ask to kill the running one** (`confirm-kill-process`): loses the first
  command's work on one `y`. **Always a new buffer** (`new-buffer`): no question, but a mistaken
  second `M-&` leaves two running without the person noticing. Emacs's default asks for a new
  buffer, and that is kept.
- **A shown listing left to its watch:** costs nothing, but a listing not shown, or one whose
  change is in a subdirectory, stays stale until `g`.
- **OSC 7's directory for a terminal:** the command would run where a program's output said, which
  ADR 0141 forbids for a process start. The prompt names the directory, but the person types the
  command before reading it.
- **An agent path behind a question:** the person could approve each command, but a question is
  easy to approve without reading, and an agent already has its own shell under its own
  permissions.
