# 0395. Input histories kept over a quit

- Status: Accepted (the author, 2027-01-02)
- Date: 2027-01-02

## Context

Each prompt keeps the answers given to it, for `M-p` and for the order of its list
([ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md), [ADR 0076](0076-completion-and-m-x.md)). They were in
memory only. `oso-restart` carries them ([ADR 0090](0090-oso-dev-carries-unsaved-text.md)), but a quit lost them.

Some answers are harmless to keep, such as a command's name. Others may hold a secret or what the person wrote, such as a
shell command or a note.

## Decision

The author chose on 2027-01-02 which histories are kept over a quit, by groups:

- **Kept:** names of commands and things chosen from a list, and places of files.
- **In memory only, as before:** words searched for and replaced, commands that run, expressions, and text written on the
  spot, such as notes, messages and names of new things.

### What is kept

- **One list in the app crate says which histories are kept** (`app/input_history/kept.rs`). A history that is not on it is in
  memory only, so a new one is not kept until someone adds it. A second list beside it names the others, with why. A test wants
  each history that a command reads in exactly one of the two.
- **Of a list, only its rows.** Many lists also take text typed past them: a branch's start, a remote's branch to pull from, a
  model. The history records it before the command has judged it, so an address with a token could be among it. Only an answer
  that was a row goes in the file.
- **Of `C-x b`,** a buffer that is there, may not hold secrets and is no web page. A page's name holds its site's, and some pages
  are kept out of the browser's history on purpose.
- **`apropos` keeps words typed,** the only one that does.
- **A place is a whole path, typed or chosen.** It is left out if a name on it may hold secrets
  ([ADR 0385](0385-names-of-files-that-may-hold-secrets.md)), if it holds `://`, and if nothing is there 2 s after the answer. The
  last is for text typed there by mistake, such as a password. So the name of a new file that is not saved by then is not kept.
  The look follows no link and reads no file.
- **Left out of any:** an empty text, one over 4096 bytes, and one with a control character. What a history never had, no file
  gets: an answer given around a buffer that may hold secrets, one a secret was yanked into, and one the control socket gave.
- **Lines are judged again as the file is read,** so what a later oso would not keep leaves the file at its next write.

### The file

- **`input/input-history`** in the per-user state directory, in the form of ADR 0295's file and by its code (`app/stamped`): a
  first line with the version and the last clear, then a line for each answer with its history, its text and its time, the
  newest first. It is private (`0600`, in a private directory), replaced whole, merged under a lock, and written by a thread of
  its own. A file that cannot be read is never replaced.
- **Each answer is once in its history,** at its latest time; at most 100 a history, as in memory, 256 histories and 1 MiB. The
  oldest goes first.
- **The agent channel** never opens, changes or saves it: a planted name would stand first at `M-x`, where `RET` runs it. A name that
  is no command is no row and runs nothing.
- **No log and no message** holds an answer.

### How it joins what is there

- **At a start** the file is read after the first event, off the UI thread. Its answers go behind those the instance has, so what
  `oso-restart` carried keeps its order.
- **Carried answers are not written:** the instance before wrote its own.
- **Of several instances** none loses another's answers. They show in the others from their next start, so that `M-p` does not
  change while the person uses it.
- **At an exit and a restart** what waits is written at once, within the one second all files have. The places that wait are looked
  for first, for at most 0.3 s. One on a volume that does not answer is not kept.
- **The lists' order** has no new rule.

### Clearing it

- **`M-x input-history-clear`** empties every prompt's history, in memory and in the file, also those that no file keeps (the author,
  2027-01-02). It is `Reach::Person`. What another instance would write back stays out; its memory keeps what it has until it
  quits.
- **There is no setting to turn it off** (the author, 2027-01-02).

## Consequences

- After a quit, the commands and files used last come first again at `M-x` and `C-x C-f`, and `M-p` brings them back.
- The file says in clear text which files, projects, branches, sessions and spaces the person used. Any process of the same user
  can read and write it, as it can oso's other files.
- A secret typed by mistake at `C-x C-f` is kept only if a file of that name is there.
- `oso_core` gains `minibuffer::RecordedAnswer`, `Editor::take_recorded_answers`, `Editor::clear_histories` and
  `Editor::take_histories_cleared`.

## Alternatives considered

- **Every history:** searches and shell commands would be in a file, which the author did not want.
- **A list of those that are not kept:** a new history would be kept until someone thought of it.
- **What is typed past a list too, judged by its looks:** no rule tells a token from a branch's name.
- **A setting to turn it off,** as `[sessions] prompt_history`: the clear empties it, and what is most private is never in it.

## Changes to accepted ADRs

- **[ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md),** "History": a history was "never written to disk". Those
  named here are.
- **[ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md):** the history of a project that a restart leaves out comes
  back from the file.
