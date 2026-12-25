# 0220. Removing an unmerged worktree asks the person

- Status: Accepted, amended by 0221, 0222, 0248, 0275, 0315 and 0331 (the question opens when the person goes to it; `C-g` leaves it waiting; once gone to, it takes the next key, 2026-12-25)
- Date: 2026-12-03

## Context

`M-x worktree-remove`, `D` in `*Worktrees*` and the agents' `worktree_remove` refuse a worktree
whose branch is not merged ([ADR 0121](0121-agent-sessions-and-spaces.md), check 5). A branch
with no commit of its own is not merged either. [ADR 0126](0126-sessions-and-worktrees-in-depth.md)
planned a way past it for the person: `C-u x` in `worktree-cleanup`, or `C-u M-x
worktree-remove`, after typing `yes`, with `git worktree remove --force`. Neither is built.

So a worktree whose work the person gave up on, or whose pull request is still open, stays until
the person removes it with git by hand. The author asked, through the coordinator on 2026-12-03,
to remove such a worktree when they judge it may go: oso asks them, and their `y` removes it.

Unmerged worktrees often hold a session that finished its turn and is ready for review. ADR
0121's "Merged work is not ready for review, as amended" let such a session go only because check
5 held, and said a removal that skips check 5 must keep counting it as busy. Refusing it here
would leave the author's case unmet, as the coordinator said in approving these rules.

## Decision

The coordinator approved these rules on 2026-12-03.

### The question

- **Check 5 no longer refuses by itself.** Checks 1 to 4 run first, in ADR 0121's order, and
  each still refuses: not a linked worktree, uncommitted or untracked files, an unsaved buffer or
  an unsent brief, a busy session (working, needing input, a background shell, a session oso did
  not start, a registry not read in full). Only when they all hold and the branch is not known to
  be merged does oso ask.
- **What can be asked about:** a checked-out branch whose tip git reads. No branch checked out (a
  detached `HEAD`) and a tip that cannot be read still refuse: the branch is what keeps the work,
  and a removed worktree's own `HEAD` log goes with it.
- **The words:** "Branch "B" has N commits not merged into "origin/main"", counted with `git
  rev-list --count MAIN..TIP` against the first remote's main line (`origin` first, then `main`,
  `master`, `develop`), never the branch's own copy; "has no commits of its own" when that count
  is 0; or "is" and check 5's reason when there is no main line to count against (no remote). A
  count, never the reflog, says "no commits": a branch made from another branch's work, or one
  whose reflog is gone, holds commits its reflog does not show. A reason that says the merge is
  not known, such as `gh` failing, is added in parentheses, as a squash merge holds none of the
  branch's commits. Names are quoted, the main line's too, and a reason that is not plain ASCII
  is left out, as refs and error text can be shaped by whatever writes the repository.
- **Sessions ready for review** in the worktree, and not busy, are named after what `y` does:
  "it stops and archives the session ready for review in it, "X"" (at most five names, then "and
  N more"), so that a question cut short loses names, not the consequence. On `y` they are
  stopped and archived as idle and done ones are; `A` under `Archived` brings one back, and
  `session-resume` takes up its conversation.
- **The person's command:** `M-x worktree-remove` and `D` ask it in their one question:
  "Branch … not merged into "origin/main"; it stops and archives … Keep the branch and remove worktree
  P? It also deletes what git ignores there: …". A merged branch's question is unchanged.
- **An agent's `worktree_remove`:** a merged branch's worktree goes with no question, as before
  (Q14). For a branch not merged, the job removes nothing and reports what its checks found; the
  app asks the person an `Agent:` question: "let session "C" remove worktree "P", keeping its
  branch? Branch …". `?` shows what the removal does and what git ignores there. An
  orchestrator's call is judged in its space's repository that holds the worktree, at the
  question and again at `y`.
  - It asks **every time**: no configuration lets it go unasked (`agents_start_without_asking`
    and the like do not reach it).
  - Only the person answers it, from the window, after a quiet moment, as every agent's question
    (ADR 0121, step 6). It is no tool permission, so `session_answer` never reaches it.
  - The call waits for the answer with no time limit, as other asked calls do; the connection's
    end closes the question, and nothing is removed.
  - While another agent's question waits, the call is refused with "try again"; while the person
    is busy, the usual refusal of a call that changes something. The call counts once toward the
    session's 30 calls a minute (ADR 0178).
  - `n` or `C-g` answers "the person refused it" and refuses the same call (same session, same
    path, by its parts, so `/r/w/` is `/r/w`) for a minute. `y` starts the removal; its reply
    adds `"asked": true`.
- **After `y`**, the removal's job runs every check again, as before. It refuses, saying to run
  `worktree-remove` again, when the branch or its tip changed since the question, when a session
  in it became ready for review that the question did not name, when the question called the
  branch merged and it is not now, or when git ignores more there than the question named. A
  branch merged since the question is removed. As the app clears the worktree, just before git
  runs, it looks once more for a session ready for review the question did not name, and calls
  the removal off if there is one.
- **Never `--force`, never the branch.** The branch and its commits are kept, as always.

### Listings

- `*Worktrees*` says "removable after a question: its branch …" for such a row.
- `worktree_list` keeps `removable` for a worktree that goes with no question, adds
  `asks_person: true` for one whose branch is not merged and that no other check keeps, and its
  `kept_because` says "its branch …: worktree_remove asks the person".

### Words for agents

- `worktree_remove`'s description says a merged branch's worktree goes with no question, and one
  not merged only after the person's yes, to be asked for only when the person asked.
- The channel's instructions say a worktree whose branch is not merged goes only after the
  person says yes. *Since [ADR 0255](0255-what-oso-tells-claude-says-why-and-drops-rituals.md):*
  they no longer do; `worktree_remove`'s description and the orchestrator's text say it, and
  oso asks.
- The orchestrator's text: "Remove a worktree that is not merged only when the person asks you
  to: worktree_remove then asks them, and their answer is final."

### `worktree-cleanup`

ADR 0126's planned `worktree-cleanup` keeps `D` to the rows `worktree-remove` takes with no
question and whose pull request is merged or closed. An unmerged worktree is removed one at a time,
with its own question, by `worktree-remove` or `D` in `*Worktrees*`: a bulk question would name
many branches' commits and sessions at once, and one `y` should not lose track of them.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- [ADR 0121](0121-agent-sessions-and-spaces.md), "`worktree-remove` (`Person`) removes a worktree
  only when every check holds … 5. its branch is merged … No remote, or no `gh` when ancestry is
  not enough, refuses": check 5 asks the person instead of refusing, for a checked-out branch whose
  tip is read; no branch, or an unread tip, still refuses. "An agent's `worktree_remove` does not
  ask (Q14)": not for a merged branch; for one not merged it asks the person each time.
- ADR 0121, the tools' table, "`worktree_remove` | Change (Q14) | as `worktree-remove`: no question
  once every check holds; refused with the failing check otherwise": and a question to the person
  when only check 5 fails.
- ADR 0121, "Changes to accepted ADRs", ADR 0085's "A channel action never starts a process by
  itself": an agent's `worktree_remove` of a branch not merged runs `git worktree remove` only
  after the person's `y`.
- ADR 0121, "Merged work is not ready for review, as amended", *At a removal*: "Checks 2 and 5
  already refuse a worktree whose work is uncommitted or not merged, so a removal whose checks
  hold has only merged work … ADR 0126's planned `C-u` removal, which skips checks 2 and 5, must
  keep counting a session ready for review as busy": a removal of a branch not merged does not
  count a session ready for review as busy. It names it in the person's question, and their `y`
  stops and archives it. The review it waits for is the person's to give up, and the
  conversation is kept. ADR 0126's planned forced removal, for check 2, still counts it as busy.
- [ADR 0126](0126-sessions-and-worktrees-in-depth.md), "Unmerged and dirty worktrees (Q10): ADR
  0121's checks stay for agents and for the plain `worktree-remove`. The person may remove one
  that fails check 2 (uncommitted changes) or 5 (not merged) only with `C-u x` …": a worktree that
  fails only check 5 goes with the plain `worktree-remove`, an agent's call too, after the
  person's `y`, never with `--force`. `C-u x` and `C-u M-x worktree-remove` remain the plan for
  check 2 only. `D` in `worktree-cleanup` marks only rows that go with no question.

## Consequences

- The person removes a worktree whose work they gave up on, or whose pull request is still open,
  with one `y`, and its branch stays. An agent's call on a branch oso finds not merged goes only
  through that same `y`. Whether a branch is merged is still read from the repository's refs, as
  check 5 always was (ADR 0121, "Merged work is not ready for review, as amended", Accepted).
- A finished session ready for review no longer pins an unmerged worktree; the question names it,
  and the archive keeps its conversation.
- A removal of a branch not merged reads one more `git rev-list --count`, within the jobs' 10 s
  limit, only when the question is to be asked.
- An agent that calls `worktree_remove` on unmerged worktrees one after another asks the person
  each time; `n` holds each path back for a minute, and the rate limit bounds the rest.

## Alternatives considered

- **Keep refusing; build ADR 0126's `C-u` and typed `yes`:** heavier for a case that loses
  nothing, as the branch and its commits are kept and git refuses a worktree with changes.
- **Refuse while a session is ready for review:** the author's usual unmerged worktree holds one,
  so the request would go unmet; the question names it instead.
- **Let the configuration skip the question for agents, as it does starts:** a start can be
  undone by stopping it; a removal deletes what git ignores and ends the sessions there, so the
  author wanted the person asked every time.
- **Ask in `worktree-cleanup`'s bulk `x` too:** see `worktree-cleanup` above.
