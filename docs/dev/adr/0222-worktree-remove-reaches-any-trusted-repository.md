# 0222. `worktree_remove` reaches any trusted repository

- Status: Accepted
- Date: 2026-12-03

## Context

An agent's `worktree_remove` acts in one repository only: the caller's own project's
([ADR 0121](0121-agent-sessions-and-spaces.md), Q14), or for a space's orchestrator the
space's repository that holds the path ([ADR 0136](0136-issue-spaces.md), step 4,
*Worktrees*). A session asked to tidy finished worktrees across several repositories oso
trusts was refused for every one but its own: "that path is in no repository of your space".
Each repository's worktrees then waited for the person, or for a session started in that
repository, though oso trusts them all and every check of a removal is the same wherever the
caller runs.

## Decision

The author chose, through the coordinator on 2026-12-03: the same rules as today, with no
extra question for a worktree outside the caller's repository.

- **Where a removal acts:** a `worktree_remove` path is acted on in the repository oso trusts
  now that holds it, from any hosted caller: a worker, an orchestrator current or former, or a
  session in no space. The repository is found without touching the disk: the one git listed
  the path under for the worktree pane, else the deepest trusted root that holds the path,
  where oso makes its worktrees (`.claude/worktrees`). It must be trusted by the trust list's
  path and identity, and the job checks that identity on the disk again and asks git whether
  the path is a linked worktree of it, as for any removal.
- **An orchestrator** still acts first in its space's repository that holds the path, with the
  space's kept identity, as before. A path in none of them reaches any other trusted
  repository as above.
- **Nothing else changes.** Every check and question stays as it is: a merged branch's clean
  worktree with no busy session goes with no question (Q14); a branch not merged asks the
  person ([ADR 0220](0220-removing-an-unmerged-worktree-asks-the-person.md)); a session outside
  the caller's own space asks the person ([ADR 0221](0221-removing-a-worktree-that-holds-another-spaces-session-asks-the-person.md));
  uncommitted or untracked files, unsaved buffers, a busy session and a background shell
  refuse. The worktree the caller's own session runs in is refused. The loop guard and the
  per-minute limit count the call as before.
- **A path in no trusted repository:** an orchestrator's call is refused, "that path is in no
  repository of your space nor any other oso trusts". Any other caller's call keeps its own
  repository's scope, whose job then refuses it, as before.
- **A worktree outside its repository's root** is found only while the worktree pane lists
  that repository (a trusted buffer of it is open, or a space holds one of its worktrees).
  Finding it otherwise would read the worktree's `.git` file, which belongs on a thread; oso's
  own worktrees and Claude Code's are inside their repository's root.
- **`worktree_list`'s `repo`** may also be an absolute path, from any hosted session: a
  trusted repository's root, or any path inside it or one of its worktrees, found as above. The
  listing is then that repository's, so the caller sees what it may remove. A name keeps its
  meaning: a space's repository for an orchestrator, the caller's own for any other session.
  A path in no trusted repository is refused, and a connection that is no hosted session still
  names no `repo`. The listing's limits (one at a time, six a minute) are unchanged.
- **Trust asked again before git:** a removal that acts in a repository found this way, or
  in an orchestrator's space's repository, asks the trust list again by path and identity as
  the app clears the worktree, just before git runs; one no longer trusted is kept: "its
  repository is no longer trusted".
- **The descriptions** of both tools say so.

### As built

`App::scoped_to_path` and `App::scoped_listing` in `app/sessions/tools/space.rs` decide the
repository; `App::trusted_repository_of` finds it from the trust list and the pane's listings.
All are inside the `oso` binary crate; no public item of a library crate changes.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- [ADR 0121](0121-agent-sessions-and-spaces.md), Q14 and the tool table ("`worktree_remove`
  … as `worktree-remove`"): the caller's repository is any repository oso trusts that holds
  the path.
- [ADR 0136](0136-issue-spaces.md), step 4, *Worktrees* ("`worktree_remove` from an
  orchestrator acts in the repository git listed the path under, else the one whose root holds
  it"), and "A closed space's orchestrator, an earlier one … reach no repository of the space":
  a space's repository first, then any other trusted repository, from any caller; a former
  orchestrator reaches them by a worktree's path as any caller does, and still names none by
  `repo`'s name.
- [ADR 0220](0220-removing-an-unmerged-worktree-asks-the-person.md) and
  [ADR 0221](0221-removing-a-worktree-that-holds-another-spaces-session-asks-the-person.md):
  their questions are asked the same way for a worktree of another repository; the second
  judgment after `y` finds the repository again from the path.

## Consequences

- One session can tidy finished worktrees across every repository oso trusts, each under the
  same checks and questions as its own.
- A prompt injection in any hosted session can remove a merged, clean, idle worktree of any
  trusted repository unasked, where before it reached only its own repository's. What goes is
  the worktree's directory and what git ignores there (such as copies `.worktreeinclude`
  made, `.env` among them, and local build output, which cannot be got back), never a branch,
  uncommitted work or a busy session; anything else asks the person.
- `worktree_list` with a path tells any hosted session whether a directory is in a repository
  oso trusts, and gives that repository's branches, worktree paths and their counts of
  uncommitted and untracked files, and runs `gh` there as for its own repository. The trust
  list itself is no secret oso keeps from agents, but a session now learns it without reading
  the file.
- A session whose own project is not trusted still reaches a trusted repository by a worktree's
  path, as it acts under that repository's trust, not its own.

## Alternatives considered

- **Ask the person for a worktree outside the caller's repository:** the author chose not to;
  the existing questions already guard what cannot be got back.
- **Find any worktree's repository from its `.git` file:** a disk read on a thread before the
  job; left for when a worktree outside its repository's root needs it.
- **A separate `worktree_list` argument for the path:** `repo` already names the repository
  listed, and a name never holds a path separator, so an absolute path cannot be mistaken for
  one.
