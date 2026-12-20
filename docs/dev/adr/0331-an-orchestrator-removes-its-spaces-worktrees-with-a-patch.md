# 0331. An orchestrator removes its space's worktrees, with a patch

- Status: Accepted (the author, 2026-12-21)
- Date: 2026-12-21

## Context

An agent's `worktree_remove` removes a worktree whose branch has landed with no question. One
whose branch has not landed goes only after the person's `y` to oso's question, asked every time
whatever the configuration ([ADR 0220](0220-removing-an-unmerged-worktree-asks-the-person.md),
[ADR 0275](0275-finishing-a-space-landed-work-leftovers-and-one-question.md)). A worktree with
uncommitted or untracked files is refused, for any caller, as ADR 0121's check 2 refuses it.
The branch is never deleted.

A space's orchestrator removes the worktrees of the work it ran. Most of them have not landed
when their work is done: a pull request still open, work handed over, or work given up. Each one
asks the person, and one with a stray file is refused until someone cleans it by hand. The
author decided on 2026-12-21 that a space's orchestrator may remove such a worktree without
asking, once what would be lost is saved, where the person's configuration allows it.

## Decision

The author, 2026-12-21.

### The setting

- `[sessions] orchestrators_remove_worktrees_without_asking`, `true` or `false`, **off by
  default**: nothing changes for anyone who does not set it.
- It widens what agents may do, so it is applied as `agents_restart_without_asking` is ([ADR
  0230](0230-agents-restart-oso-after-an-install.md)): read at oso's start only, never from a
  file a group can change (the start says it was not applied), and a later change says it
  applies from the next start. An agent's restart compares it with what the file would apply
  next and asks the person when it differs. A session that writes `config.toml` gains nothing
  in the oso that runs.
- When it applies, the start's message says so.

### Who removes without asking

- With it on, a `worktree_remove` goes with no question when the caller is its space's
  orchestrator, the person started it (with a key or a `y`, as for starts without asking, [ADR
  0135](0135-agents-start-sessions-without-asking.md)), and its own open space's record holds
  the worktree. Landed or not, and with uncommitted and untracked files.
- Any other caller is judged as before: a worker of the space, an orchestrator of another
  space, one an agent started without asking, a session in no space.
- What asks the person still asks, as today: a session of another space in the worktree ([ADR
  0221](0221-removing-a-worktree-that-holds-another-spaces-session-asks-the-person.md)), and text
  in a session's input box ([ADR
  0248](0248-a-draft-in-a-terminal-sessions-input-box-asks-on-removal.md)). Their question is
  today's, so its `y` still refuses a worktree with uncommitted files.
- What refuses still refuses: not a linked worktree, a removal of it running, an unsaved buffer
  or unsent brief, a session that is working or needs input, a background shell, a session oso
  did not start, a registry not read in full, no branch or an unread tip (checks 1, 3, 4 and 5's
  refusals).
- A session ready for review in it is stopped and archived, as the person's `y` would do (ADR
  0220).

### The patch

- Before the removal, oso saves what would be lost: the uncommitted changes and the untracked
  files, never what git ignores, as one patch against the worktree's `HEAD`. The branch stays,
  so its commits stay.
- **Made with git alone, and the repository is not written.** On the job's thread: an index and
  an object directory of oso's own under its state directory, with the repository's objects as
  their alternate, `git read-tree HEAD`, `git add --all`, then `git diff --cached --binary
  --full-index --no-renames --no-ext-diff --no-textconv HEAD`. The worktree's own index, its
  files and the repository's objects are left as they are; the directory is removed after.
  Clean filters run, as for any `git add` in a trusted repository; hooks and the file system
  monitor do not, as for every git oso runs.
- **Nothing secret is copied.** A changed, deleted or untracked file whose path matches the
  patterns that make a buffer secret ([ADR 0028](0028-secrets-handling.md), ADR 0044), or a
  repository of its own inside the worktree, which a patch cannot hold, refuses the removal,
  naming the file.
- **Bounded.** At most 64 MiB; each git run within the jobs' 10 s.
- **Whole or nothing.** The file is created new with mode `0600` in a private directory,
  `STATE/worktree-patches/REPOSITORY/WORKTREE-YYYYMMDDTHHMMSSZ.patch` (UTC, names reduced to
  ASCII letters, digits, `.`, `_` and `-`), written, synced, its length read back, and its
  directory synced. A file that fails any of these is removed.
- It opens with a few lines that `git apply` skips: the worktree, the branch, the commit, and
  `git apply --binary FILE` in a checkout of that commit.
- **When it cannot be saved whole**, nothing is removed and the call is refused as check 2
  refuses today: "N changed and M untracked files are not committed, and they could not be
  saved: WHY". No question offers to lose them.
- **When:** the patch is built once before the app clears the worktree, so that one that cannot
  be saved stops no session, and built and written again after its idle sessions stopped, just
  before git runs. Then `git worktree remove --force`, the only removal that forces, and only
  after that patch was written; one `--force` still refuses a locked worktree, which check 1
  refuses first. A worktree with nothing to save is removed as before, without `--force`.
- **Kept.** oso never deletes a patch. The person's docs say where they are, and that the
  person deletes them.

### What is said

- The reply adds `branch`, the branch kept, and `patch`: its `path`, its size in `bytes` and its
  number of `files`, when one was saved. `deleted_ignored` and its count are as before.
- *Messages* says: "Session X removed worktree P; its branch "B" is kept, and its uncommitted
  and untracked files (N in S bytes) are saved in PATCH". A removal whose git failed after the
  patch was saved says where the patch is too.
- `worktree_remove`'s description says what the setting does and what refuses it.
- The orchestrator's text says to remove a worktree not landed only when the person asks,
  "unless this space's header says otherwise"; with the setting on, the header adds that it may
  remove its space's worktrees not landed without asking, once their work is landed, handed
  over or given up, never one a worker still needs, and tell the person what it removed and
  where the patch is.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- [ADR 0220](0220-removing-an-unmerged-worktree-asks-the-person.md), "It asks **every time**: no
  configuration lets it go unasked (`agents_start_without_asking` and the like do not reach
  it)": `orchestrators_remove_worktrees_without_asking` reaches it, for a space's orchestrator
  the person started and a worktree its own open space holds. Every other call asks every time,
  as before.
- ADR 0220, "Alternatives considered", "Let the configuration skip the question for agents, as
  it does starts": rejected then because a removal deletes what git ignores and ends the
  sessions there. Now taken for one caller, off by default, and only once what is not
  committed is saved.
- ADR 0220, "**Never `--force`, never the branch.**": never the branch. `--force` only for a
  removal that saved the worktree's files as a patch just before.
- [ADR 0121](0121-agent-sessions-and-spaces.md), check 2, "nothing uncommitted or untracked":
  still refuses every removal but the one above, which saves them first and refuses as check 2
  does when it cannot.
- ADR 0121, "An agent's `worktree_remove` does not ask (Q14)", as ADR 0220 amended it: and, with
  the setting, not for its space's orchestrator on a branch not landed either.
- [ADR 0230](0230-agents-restart-oso-after-an-install.md), the settings an agent's restart
  compares: this one too.

## Consequences

- With the setting on, an orchestrator tidies its space's worktrees as their work ends, with no
  question per worktree, and nothing uncommitted is lost: it is in a patch, and the branch keeps
  the commits.
- A prompt injection that reaches the orchestrator can remove the space's worktrees. What it
  removes stays recoverable: the branch, and the patch of what was not committed. What git
  ignores goes, as with any removal. The setting is the person's, off by default, applied at the
  start only and from a file no group can change.
- Patches gather under oso's state directory until the person deletes them. They may hold
  whatever the worktree held that was not committed, but no file whose name looks secret.
- A saving removal builds the patch twice, each run bounded by the jobs' 10 s; a worktree that
  cannot be built in time is refused.
- A file changed after the patch is written and before git removes the worktree, by a process
  outside oso, is lost; the worktree's sessions are stopped by then, and a busy one or a
  background shell refuses the removal first.

## Alternatives considered

- **Ask the person when the patch cannot be written:** their `y` could only lose the files, as
  `--force` without a patch. A refusal keeps them, and they are cleaned by hand as today.
- **Keep the patch in the repository** (a stash, a branch or a commit): it would write refs the
  person did not ask for, in a repository other sessions share; `git stash` is shared by every
  worktree.
- **Copy secret files into the patch, as the worktree held them:** a patch in oso's state
  directory is one more copy of a secret, which the secret patterns keep out of every other
  copy oso makes (the emergency save, the dev socket). Such a worktree is refused instead.
- **Let any session of the space remove its worktrees:** a worker removing another's worktree
  is a mistake the person cannot see coming; the orchestrator is the one that ran the work.
