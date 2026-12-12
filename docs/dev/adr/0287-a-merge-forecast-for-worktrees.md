# 0287. A merge forecast for worktrees

- Status: Accepted (the author, through the coordinator, 2026-12-12)
- Date: 2026-12-12

## Context

oso hosts many worktree sessions at once
([ADR 0121](0121-agent-sessions-and-spaces.md), [ADR 0220](0220-removing-an-unmerged-worktree-asks-the-person.md)).
`*Worktrees*` and the agents' `worktree_list` show each worktree's changes, whether its branch is
merged or has landed ([ADR 0275](0275-finishing-a-space-landed-work-leftovers-and-one-question.md)),
and what it holds on this machine only. Nothing says whether a branch that has not landed still
merges cleanly into its landing branch. The person learns of a conflict only when a merge, a
rebase or a pull request fails, often after several sessions have moved the landing branch on.

`git merge-tree --write-tree` (git 2.38) merges two commits without a work tree or an index and
says which files conflict. It writes no ref, index or work tree. It does write the merged trees
and blobs as loose objects in the repository's object directory: a probe in a scratch repository
found three objects after one run, and `--quiet` writes some too. A merge driver that the
repository's configuration defines (`merge.NAME.driver`, chosen by a `merge=NAME` attribute)
runs a command during the merge. `merge.renormalize` runs clean and smudge filters. Agents can
write the shared `.git/config` and the branch's `.gitattributes`.

## Decision

The coordinator approved these rules for the author on 2026-12-12.

### What is shown

- **`*Worktrees*`:** a row whose branch is not merged (`Merged::No`) gets one more line after its
  changes and merge: `merges into "origin/main": clean`, `merges into "origin/main": conflicts in
  2 files: a.rs, b.rs` (at most three names, then "and N more"), or `merges into "origin/main":
  not known (why)`. The line comes when the forecast does; until then there is none. A row that
  is merged, landed or only integrated (merged into an integration branch and not landed) gets
  no line.
- **`worktree_list`:** each row gains `merge_forecast`: `{"into", "conflicts", "files"}`, with
  `conflicts` the number of conflicted files (0 for a clean merge) and `files` at most 20 of
  their paths; or `{"into", "unknown"}` with why it is not known; or `null` when the row was not
  forecast, its branch is merged, or the reply went before the forecast came. These are tracked
  files' paths, which the agent can already read in the repository; what git ignores never
  goes over the channel ([ADR 0275](0275-finishing-a-space-landed-work-leftovers-and-one-question.md),
  section 3). Names are shown through `printable`, as every untrusted name is.
- The tool's description names the field.

### When, and at what cost

- Only inside a listing job that already runs: the person's `worktree-list` and `g`, and an
  agent's `worktree_list`. A space finish's listing forecasts nothing. Nothing forecasts on a
  timer, at startup, or when a project or file opens.
- The forecast comes last in the job: after the rows, the fetch of the landing branches when it
  is due, and `gh`'s answers, so it uses fresh refs and skips a branch `gh` found merged.
- One row at a time, on the `oso-sessions-git` threads (two at most), each run within the
  runner's 10 s and its output bounded. At most 32 rows a listing. A newer listing of the
  person's stops an older one between rows, as before.
- What was forecast is kept by the repository and the pair of commit ids (the landing tip and the
  branch's tip), shared by every job, at most 256 entries, then emptied. A listing with nothing
  moved runs no `merge-tree`. Only a result is kept, never a failure.

### The run

- `git -c merge.renormalize=false merge-tree --write-tree --name-only -z --no-messages LANDED
  TIP`, run in the main checkout by the worktree jobs' git ([ADR 0121](0121-agent-sessions-and-spaces.md)):
  no hook, no file system monitor, `GIT_OPTIONAL_LOCKS=0`, no lazy fetch, a ceiling at the
  project's parent. Both arguments are object ids that oso resolved, never a person's or an
  agent's text. Exit 0 is clean, 1 is conflicts, 129 is an older git ("needs git 2.38 or
  later"); anything else is not known, with git's first line.
- **No object reaches the repository.** Each run gets a fresh directory under oso's state
  directory (`worktrees/forecast/PID-N`, beside the empty hooks directory, never in it) as
  `GIT_OBJECT_DIRECTORY`, with the repository's own object directory as
  `GIT_ALTERNATE_OBJECT_DIRECTORIES`. The directory is removed after the run; one an earlier
  process left is removed at the next listing's forecast. A repository whose path holds the
  list separator, or starts with `"`, cannot be an alternate and is not forecast.
- **No command of the repository's runs.** The listing reads `git config --get-regexp
  '^merge\..*\.driver$'` once. If any merge driver is defined, no row of that repository is
  forecast, and each says "not known (a merge driver is configured; oso runs none)". The
  built-in drivers (`text`, `binary`, `union`) run no command, and an attribute that names a
  driver no configuration defines falls back to `text`.
- **The landing branch** is the first remote's (`origin` first), choosing among its landing
  branches in the order the settings name them (else `main`, then `master`, then the one its
  `HEAD` names), never the branch's own remote copy. With no remote it is the local branch of
  the first such name that exists, other than the branch itself. With none, the row says "not
  known (no landing branch)".

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- [ADR 0121](0121-agent-sessions-and-spaces.md), `worktree-list`'s row (its path, branch,
  changes, merge, sessions, buffers and whether `worktree-remove` takes it) and `worktree_list`'s
  fields: a row whose branch is not merged also gives its merge forecast.
- ADR 0121, the worktree jobs' git runs only reads in a worktree job: `merge-tree` writes
  objects, so it writes them only to oso's own scratch directory.

## Consequences

- The person sees which worktrees will conflict with the landing branch, and which files, while
  their sessions are still around to fix them; an orchestrator can see it too, and tell a worker
  to rebase.
- A listing with many unmerged rows takes longer to end, up to one `merge-tree` per row; an
  agent's reply waits for it within the usual time limit, and a row cut short gives `null`.
- A repository with a merge driver is never forecast. Turning the guard into "skip only the
  files the driver covers" would need attributes read per path, and is left out.
- git older than 2.38 says so on each row; nothing else changes.

## Alternatives considered

- **`merge-tree` with the repository's own object directory:** simplest, but each run would add
  loose objects until gc, which the read-only promise rules out.
- **`--quiet`:** exits early with no file names, and still writes objects.
- **A temporary index and `git read-tree -m`:** writes an index file, needs a work tree for a
  content merge, and is slower.
- **Forecasting in the background on a timer:** costs git runs the person did not ask for;
  listing is when the answer is wanted.
- **Forecasting integrated rows:** their work is already merged into an integration branch; a
  forecast against the landing branch would describe the integration branch's merge, not theirs.
