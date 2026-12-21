# 0333. `claude` offers the sessions of where it starts

- Status: Accepted (the author's choice, 2026-12-21, from pictures of a draft)
- Date: 2026-12-21

## Context

`C-c a c` (`claude`) starts a new session every time. Started casually from a project, sessions
pile up there, and one asked about yesterday is hard to find again among them. The author wants
the earlier sessions offered first (the author, 2026-12-21).

## Decision

The author, 2026-12-21, from pictures of a draft.

### The float

- **`claude` with no prefix argument, where sessions not archived run in the directory it would
  start in, opens a float first:** `Sessions in NAME:`, with `+ New session` first and
  selected, then those sessions, newest first by when they last changed.
- **The directory is the one `claude` would start in, and only it**, as the shared-directory
  question judges it ([ADR 0121](0121-agent-sessions-and-spaces.md)), of any space. A
  worktree's sessions show only when `claude` is pressed in that worktree. Sessions oso does not
  host are left out.
- **A session's row** has the columns of [ADR 0330](0330-rows-that-pick-a-file-or-a-buffer.md):
  its state's mark; the name Claude Code gave the session (the one the person gave it, else the
  one Claude Code made), else its recap, else its name as `*Spaces*`' tree calls it; its age, in
  one column whichever rows show; and its name, where another text stands first. Two rows that would
  read alike end with their names. A narrow row keeps the age whole, and drops the name first.
- **No repository column** ([ADR 0332](0332-session-pickers-name-the-repository.md)): every
  row's session runs in the one directory, so there is one repository, and the rows say none.
- **`+ New session`'s row** says where the session starts, and `another runs here` while
  another session runs there.
- **At most 10 sessions show,** then one row, `N older`. `RET` on it shows them all. What is
  typed is matched against every session, older ones too, on its text and its name.
- **No such session: no float.** The session starts at once, as before. `C-u C-c a c` reads a
  directory and a name as before, with no float.
- **Spaces on or off, the same.**

### Keys

- `RET` on `+ New session` starts a session there, and asks nothing more: the row has said
  whether another runs there.
- `RET` on a session shows it, switching to its space, and resumes it if it stopped.
- `TAB` marks a session, or unmarks it, and moves down. A column of `✓` shows before the rows
  once one is marked.
- `C-k` archives the marked sessions, else the selected one, as `session-archive` does, a live
  one too, and the float stays, without them. `*Spaces*`' `Archived` brings them back.
- `C-g` leaves. The float's edge says these keys.

### Not in it

- Archiving without being asked: `sessions-tidy` (`C-c a T`) stays the way to do it.
- Taking typed text as a new session's first prompt.

### Claude Code's names

- They are read from the sessions' transcripts as `session-adopt` reads a name ([ADR
  0121](0121-agent-sessions-and-spaces.md), "Adopting a session started outside oso"), on a short
  thread, `oso-session-titles`, each time the float opens, at most 64 sessions an ask. Only
  `<projects>/<slug>/<id>.jsonl` is opened, the slug made from the session's directory, as a
  native session's earlier turns are found. `docs/dev/security.md` says what is read.
- The float opens at once with the names already read: they are kept in memory, with each
  file's length and change time, and a row of the float still open takes its name when it comes.

## Changes to accepted ADRs

- [ADR 0121](0121-agent-sessions-and-spaces.md), the shared-directory question: a start from
  this float's `+ New session` does not ask it, as the row says it.
- [ADR 0076](0076-completion-and-m-x.md), `TAB`: in this float it marks a row, as there is
  nothing to insert.
- [ADR 0330](0330-rows-that-pick-a-file-or-a-buffer.md): this float's session rows have its
  columns, with a state's mark where a kind's would be. Their age keeps the column the rows
  share whatever the title's length: a longer title is cut at its end, where a file's name
  pushes its fact along and is cut in its middle.

## Consequences

- `C-c a c` takes one more key, `RET`, where sessions are already there.
- Old sessions can be archived where they pile up, several at once.
- `oso-core` gains a candidate's mark for marked rows, a candidate shown only once something is
  typed, and the session request the float's keys make. The public API snapshot changes.
- The commands `session-pick`, `session-pick-mark` and `session-pick-archive` are `Person`:
  they start, resume and archive sessions, and the float is the host's prompt.
- A stopped session's recap is not kept across a restart, so a row of a session whose
  transcript has no name reads as its name.

## Alternatives considered

- Listing the worktrees' sessions too: the casual ones would be buried under deliberate work.
- Asking the shared-directory question after `+ New session`: two prompts in a row, for what the
  row has already said.
- `C-k` on a live session refused, or asked about: the archive is brought back in `*Spaces*`,
  and a running session goes on running, so a question would cost more than it saves.
- The column of marks always there: it takes two cells from every row for what is rarely used.
