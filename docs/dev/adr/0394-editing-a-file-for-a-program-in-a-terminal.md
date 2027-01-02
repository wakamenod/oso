# 0394. Editing a file for a program in a terminal

- Status: Accepted (the author, 2027-01-02). Step 1 and the first part of step 2 are built.
- Date: 2027-01-02

## Context

In an oso terminal, `git commit`, `git rebase -i` and `crontab -e` start the editor that `$EDITOR` names. oso does not set it, so
git starts `vi`. `oso FILE` always starts a second oso, one file at a time, and never at a line, though compilers and searches
print `FILE:120:8`.

oso's own git view has no interactive rebase ([ADR 0127](0127-source-control-and-github.md)).

## Decision

The author chose these on 2027-01-02, by pictures.

- **The running oso edits the file, and the program waits.** `oso --wait FILE` returns once the person is done (`C-c C-c`) or gave up
  (`C-c C-k`), and its exit status tells the two apart. An oso terminal sets `EDITOR` to it, so nothing needs to be configured.
- **The file opens in the terminal's own place,** and the terminal comes back after.
- **If the person has gone elsewhere, their keys stay there.** oso says that the terminal waits, and the file is there once they
  select the terminal.
- **`C-x k` on such a file asks** whether they are done, give up or go on.
- **Only a program that has the keyboard of an oso terminal may ask:** one in the terminal's foreground process group, as the system
  says. So a background job, an agent's shell and a program outside oso are refused.
- **The list of `git rebase -i` gets one-letter keys,** in a later step.
- **An `EDITOR` of the person's own wins,** also in oso's terminals.
- **The git view gets one key that folds the `fixup!` and `squash!` commits,** after the rest. A whole interactive rebase there is not
  built.

### Steps

1. `oso --version`, several files, and places in files, for an oso that the command starts.
2. The socket and its check, `oso FILE` into the running oso, `--wait`, and `EDITOR`, in tiled terminals.
3. The floating terminal, and `oso-restart`.
4. The rebase list's keys, then the fold key.

The rules of steps 2 to 4 are added here as each is built.

## Step 1, as built

- **Places:** `oso FILE:120`, `oso FILE:120:8`, and `oso +120 FILE` or `oso +120:8 FILE`, as `less` and others write it. Lines and columns
  count from 1, a column in characters. Zero means the first.
- **A name that is a file's is that file,** whatever it ends in. Only if there is none is a place cut off the end, and only where what is
  before it is there. Else the name is taken as written. So `C:\a.rs:120` works on Windows, and a missing `new.rs:12` opens as a new
  file of that name, which nothing writes until it is saved.
- **The disk is asked only about a name that ends as a place does,** before the event loop starts.
- **Up to 64 files:** the first shows, and the others load behind it in buffers of their own, in `C-x b`'s order. Each goes to its
  place as it is first shown.
- **A directory opens as the first name alone.** Among the others it is refused in the echo area, as its listing would take the first
  file's window.
- **A file named twice opens once,** at the place of the name given first. The same path is skipped. A link or a second name of the file is found
  as it loads, by device and inode, and the buffer that loaded first stays ([ADR 0087](0087-finding-files-writing-under-a-new-name-and-large-files.md)).
- **What does not open is said as with `C-x C-f`:** a file of 2 GiB or more, a directory behind the first. Each message stays in
  `*Messages*`; the echo area shows the last. A file in a missing directory opens as a new one.
- **`oso --version`** says the version and the build in one line, `oso 0.1.0 (dist-3)`, `(self-built)` or `(development)`, then the
  program's file. No build records its commit, so it cannot say that.
- **Each `oso FILE` still starts an oso of its own,** in an oso terminal too, until step 2.
- A new module of the binary, `arguments`, holds this, with no use of another module.

## Step 2, the way in, as built

`oso FILE` in a terminal of an oso that runs opens the file there, and returns at once. `--wait` and `EDITOR` come next.

- **The socket:** `<pid>-edit.sock`, a third that ships in release builds, in the control sockets' directory ([ADR 0032](0032-control-socket-transport.md)). It listens
  while oso has a terminal. One line of JSON asks, and one word answers.
- **Who may ask** is judged on the socket's thread (`channel::edit::asker`): the process at the other end, when it started and its group; then each terminal's
  foreground group, asked of its thread at that moment (`Terminal::ask_foreground`); then the process again, which must be the same. All of it is done
  before the request is read and once more just before the files open.
- **Ancestry is no part of it.** macOS's `crontab` is setuid root, and the system does not name the parent of another user's process. So the walk from its
  editor up to the shell would break off.
- **In a hosted session's terminal** the person must be in it with a key within the last 10 s, and the command's input must be a terminal. Claude Code
  2.1.358 gives its `SessionStart` hook a session of its own, so that one is refused anyway, and the editor that Ctrl+G opens has the foreground (tried,
  2027-01-02). Other hooks were not tried.
- **Where the files open:** in the window beside the terminal, as a `file:` link's do ([ADR 0120](0120-the-terminal.md)). The place that the author chose, the terminal's own, is
  for the files that a program waits for.
- **Keys typed ahead do not land in the file.** If no key came since the program started, the file takes the keyboard at once: the RET that
  started it came before. If one came, oso waits for 300 ms without a key, and after 3 s opens the file unseen. On Linux, where a start can be told a second off,
  it always waits for the 300 ms.
- **A request that was given up is never carried out later,** as when the running oso was held up: the command says to try again, and the files would
  else open twice.
- **A program under the debugger may ask** from its terminal ([ADR 0371](0371-a-debugger.md)), as any program that has a terminal's foreground.
- **No path goes to `*Messages*`,** as with `C-x C-f`. The echo area names a file that opened unseen, and agents do not read that line.
- **The command** hands its files over only to an oso that runs the same program, so that a development build started in a terminal opens them itself. With
  `--no-config`, a name that is no UTF-8, or no oso that takes it, it starts an oso as before. An oso that holds the terminal but cannot take
  the files says so, and the command ends with status 1.

## Changes to accepted ADRs

- [ADR 0085](0085-agent-channel-and-oso-mcp.md), "each new connection asks the person": the agent channel's still does. This socket is another one, asks nothing, and can only open
  files.
- [ADR 0120](0120-the-terminal.md), the environment of a terminal: it has `XDG_RUNTIME_DIR` too, where oso has it, so that the command finds the socket on Linux.

## Consequences

- A second way into a release build comes with step 2, for the programs of a terminal alone. It brings a rule of trust of its own.
- `oso dev FILE` still takes one file.

## Alternatives considered

- **A word in the environment as the proof of who asks:** every child inherits it, agents too.
- **Descent from the terminal's shell as the proof:** an agent's shell descends from it too, and could put a file before the person, or hang
  until they act.
- **A command word, `oso wait FILE`:** a file may be called `wait`, and programs add the file's name at the end, which an option allows.
- **Refusing a place after a file that is not there:** a file whose name ends in `:12` could then not be made from the command line.
