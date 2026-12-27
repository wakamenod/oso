# 0243. A space's pull requests

- Status: Accepted, amended by 0275 and 0284; "The open list read in two steps, as amended"
  (2026-12-20); "The list by state, as amended" (2026-12-20); "Tied without the name, as amended"
  (2026-12-20); "Adding by a name or an address, as amended" (2026-12-20);
  "Past the newest 100, as amended" (2026-12-20); "The list in a float, as amended" (2026-12-20);
  by 0140's "`C-c a s` shows and hides, `C-u` enters, as amended" (2026-12-21) and
  "`C-c a o` enters the pane, as amended" (2026-12-27)
- Date: 2026-12-06

## Context

A session in a space opens a pull request with `gh pr create` in its own shell, and says its
address once in its transcript. The author then cannot find that address again, and asks the
orchestrator each time. What oso shows today:

- **Open pull requests only, and only while the worktree is there.** ADR 0127 step 5b-2 reads
  each repository's open pull requests (`gh pr list --state open --limit 100`) and matches them
  to worktrees by head branch. `*Worktrees*` and the worktree rows of the `*Spaces*` tree show
  `PR #12 open, approved ✓ 3 ✗ 0 ● 1` beside the branch. The tree reads when it first shows a
  repository and on `g`, at most once a minute per repository, never for an agent's doing and
  never on a timer.
- **Nothing once a pull request is merged or closed.** The row's line goes. Once the worktree is
  removed (ADR 0121 step 4, which reads `gh pr list --head BRANCH --state merged` for its
  merged test) the row goes too, and with it every trace of the pull request in oso.
- **No key on a `*Spaces*` row opens or copies the address.** `C-x v N v` and `*pr: #N*` (ADR
  0127 step 5a-1) do, but only for the branch checked out in the current project, and `o`
  opens the system's browser, not oso's browser area (ADR 0234).

The orchestrator offered the author three proposals: (1) each worktree row in `*Spaces*` shows
its pull request and a key opens it in oso's browser area; (2) a command lists the space's pull
requests, merged ones staying after their worktree is removed; (3) `space_status` returns each
session's pull request. All three need the same thing underneath: oso must keep, per space,
which pull requests its work opened, and their last known state, past the worktree's removal.

## Decision

Build **the space's pull-request record**, and two views of it: **the rows in `*Spaces*`**
(proposal 1) and **the list `*pulls: SPACE*`** (proposal 2). `space_status` and `session_list`
are unchanged (proposal 3 is not taken; the author, Q7).

### The record

- **What it keeps, per space:** for each pull request, the repository (`HOST/OWNER/NAME` as
  `GhRepo` names it) and the member's root, the number, the head branch, the title, the state
  (`open`, `draft`, `merged`, `closed`), when it was made and merged or closed (from `gh`), the
  worktree it was found in, the sessions that ran there (id and name, at most 4), and when it
  was last read. The address is not kept: oso builds it from the repository and the number,
  `https://HOST/OWNER/NAME/pull/N`, as ADR 0127 step 5a-1 does for `o`.
- **Where:** a new file `oso/space-pulls` (since ADR 0275, version 2's `oso/space-pulls-2`,
  under a version line) in the per-user state directory, beside `spaces` and
  `sessions`, one JSON object a line, read and written by the sessions worker as `spaces` is
  (ADR 0136): only a private directory and a regular file of this user's, at most 256 KiB; a
  bad line is left out and counted in the log; a write replaces the file whole through a
  `.part`, and keeps lines of spaces this instance does not know. Not in `spaces` itself, so
  that a state change does not rewrite every space, and a build before this ADR, which rewrites
  `spaces` without fields it does not know, loses nothing.
- **Bounds:** at most 64 pull requests a space (the oldest merged or closed go first; an open
  one is never dropped for room), 2,000 in all; a title escaped as ADR 0127's Q13 says and cut
  at 200 characters; a branch as git allows it, at most 255 bytes.
- **Lifetime:** a record lives as long as its space's record. Closing a space keeps it;
  forgetting a space forgets its pull requests.

### How a pull request is tied to a space

- **By head branch, in a worktree the space holds.** A pull request is the space's when its
  head branch is the branch of a linked worktree in the space's `worktrees` (each worktree is in
  one space only, ADR 0136), in one of the space's member repositories, and its head is in that
  repository (a fork's is left out, as in step 5b-2).
- **Since 2026-12-20 an open one is also tied without the name,** by its number, by where a branch
  goes and by its commit: see "Tied without the name, as amended".
- **Not the main checkout** (Q4 (a)). A member's main checkout is shared by every space of that
  repository, so its branch's pull request belongs to none.
- **Branch names are reused.** A merged or closed pull request counts only if it was made
  after the worktree was (its `.git` file's change time, which the tree reads already), less a
  minute for clocks. An open one always counts: a worktree moved into the space (ADR 0151) may
  carry one made before.
- **The sessions** are the hosted sessions whose directory is that worktree, as the tree
  nests them, kept by id with their name at the time; a rename later updates the name while
  the session is known.
- **After the worktree is removed,** the record keeps the worktree's path (shown as gone), the
  branch and the sessions' names. Nothing is matched any more; the record's state changes only
  through the reads below, by number.

### Where the data comes from

No new kind of `gh` call is made. Every read is one of today's, or `gh pr view` by number,
which `*pr: #N*` already runs.

1. **The open list** (step 5b-2's read: `gh pr list --repo R --state open --limit
   100 --json …,isCrossRepository`). Each open pull request that matches a space's worktree is
   added to, or updated in, that space's record. Since 2026-12-20 the tree reads it without the
   reviews and the checks, which follow by number; see "The open list read in two steps, as
   amended".
2. **A state follow-up,** right after 1 in the same job: each of the record's pull requests of
   that repository that the record calls open and that is no longer in 1's answer is read by
   number, `gh pr view N --repo R --json
   number,state,isDraft,title,headRefName,isCrossRepository,createdAt,mergedAt,closedAt`. At
   most 8 a read, the most recently seen first; the others wait for the next read. A pull
   request whose answer names another head branch or a fork is dropped from the record.
3. **The merged test, for free.** ADR 0121 step 4's `gh pr list --head B --state merged`
   (the person's removal, `*Worktrees*`, an agent's `worktree_list` and `worktree_remove`)
   gains `title,createdAt,mergedAt` in its `--json` fields: the same call, no new request. A
   merged pull request it finds for a space's worktree goes into the record. So a pull request
   made and merged between two reads is still recorded when its worktree is removed.
4. **oso's own `N c`** (ADR 0127 step 5a-2), in a space's worktree, adds the pull request it
   made.

**When 1 and 2 run,** each at most once a minute per repository, the limit step 5b-2 has:

- as today, when the tree first shows a repository and on `g` in `*Spaces*`;
- when the person opens the list (`space-pulls`) or presses `g` there, and when the person
  enters the pane (`C-c a s`);
- since 2026-12-20, when the person opens `review-start`'s `p`
  ([ADR 0322](0322-a-spaces-review-starts-from-its-lists.md), "`p` reads as it opens, as
  amended");
- **after a hosted session's `gh pr create`** (Q1 (b)): once a native session's `Bash` tool
  call whose command runs `gh pr create` has its result, whatever the result, the repository of
  the session's worktree is read. "Runs" is: a part of the command, split at `&&`, `||`, `;`,
  `|` and line breaks, whose first three words are `gh pr create`. The command and its output
  are the agent's words: they only start a read, which the once-a-minute limit bounds; nothing
  from them goes into the record. A session in no worktree of a space starts none.
  - A TUI session's tool calls are not seen by oso (ADR 0121, Q15), so its `gh pr create` is
    found by the next read the person causes. A hook for it, as `steer_worktrees`'s, is left
    for later.
- never on a timer, and never when the worker sees worktrees change.

**In numbers:** 1 is one GraphQL query per repository (about 1 point of GitHub's 5,000 an
hour); 2 adds at most 8. Even with a read every minute all hour in a one-repository space: at
most 60 + 480 points, about a tenth of the hourly budget, shared with the person's own `gh`.
Real use is a few reads an hour.

- **Timeouts and sizes:** each run as `gh` runs for step 5b-2 today: in the empty private
  directory, with ADR 0121's variables and tokens of the one host asked about, 10 s and the
  list's byte limit for 1, 10 s and 64 KiB for each run of 2. On the worktree jobs' pool, at
  most 2 `git` and `gh` jobs at once; a read never holds a row back.
- **No `gh`, a remote off GitHub:** nothing is read, and the record keeps what it had. Rows say
  nothing, as step 5b-2's listings do; the list's header says "gh not found" or "not a GitHub
  remote".
- **Not logged in** (`gh` exits 4) **or offline** (no answer in 10 s, or `gh`'s network error):
  the record keeps its last state and its time; the list's header says "gh is not logged in
  (gh auth login)" or "gh did not answer: shown as read at 14:02". Nothing retries.
- **Caching:** the record is the cache. Every view draws from it at once, with its age; a read
  only updates it. The open list stays in memory per repository as today.

### Privacy and security

- **Nothing new leaves the machine.** Only `github.com`, or the host `GH_HOST` names, is asked,
  through `gh`, about repositories the person already reads this way, by repository, branch and
  number, which step 4 and step 5b-2 send today. No address is fetched by oso; no other host.
- **The record holds no transcript text:** numbers, branches, paths, session names, and titles,
  which are GitHub's words. It is in the private state directory.
- **GitHub's words are data:** a title is escaped on every row, as Q13 of ADR 0127 says.
- **Only oso's own address opens:** `https://HOST/OWNER/NAME/pull/N`, built from the record,
  never an address `gh` or a session gave.

### Agent reach

- **No agent tool changes.** `space_status`, `session_list` and `worktree_list` reply as
  today. `worktree_list` keeps its own `gh` exception (ADR 0121, step 6) and only feeds the
  record from answers it already gets.
- **An agent can cause one read**, through `gh pr create` in a native session, bounded as above;
  it cannot cause more, and sees nothing back.
- **The new commands are `Person`:** opening the list and `g` run `gh`; `o` opens a page; `w`
  and `y` write the clipboard. An agent may read the list's buffer through `text`, as data, as
  it reads `*pull requests: NAME*`. (Since "The list in a float, as amended", it may not.)
- **An agent wanting the person to see a pull request** uses `browser_show`, which asks first,
  as today.

### The rows in `*Spaces*`

- **A worktree's row** keeps step 5b-2's line for an open pull request. With no open one and a
  merged or closed one in the record, it shows `PR #12 merged` or `PR #12 closed`, dimmed, as a
  merged worktree's other words are.
- **A session's row** shows nothing new: its worktree's row, right above it, has the line, and
  the pane is 24 to 80 columns.
- **Keys** on a worktree row, or a session row under one; and on the orchestrator's row, for
  the space's newest open pull request, else its newest (Q3 (a)):
  - `o`: open the pull request in the browser area (ADR 0234), as `browser-open` places a page,
    the selection staying in the pane. In a build without the browser (Linux, Windows, an Intel
    Mac) the system's browser opens it, as `N o` does.
  - `y`: copy its address (`w` already starts a worktree session here).
  - With several (a worktree whose branch had a closed one and then an open one), the open one,
    else the newest.
  - With none: "No pull request known for BRANCH: g reads them".
- `RET` keeps its meaning: it shows the session.
- **A removed worktree's pull requests** are not in the tree; the list has them (Q2 (a)).
- `?` and the user docs' key table name `o` and `y`.

### The list: `*pulls: SPACE*`

Its header, its order and its columns are, since 2026-12-20, those of "The list by state, as
amended", and where it shows and its keys those of "The list in a float, as amended". The rest of
this section holds.

`space-pulls` (`C-c a p`, the space menu's `p`) shows the space in front's record, newest first,
open ones on top:

```
Pull requests of oso-2, read 14:02 (1 min ago)

  #911  open    ✓ 12 ✗ 0 ● 1  space-prs-plan   space-prs-plan        A space's pull requests
  #908  merged  12-06 13:40   pdf-view-hide    pdf-keys (gone)       Hide a page's view only…
  #904  closed  12-05 22:10   org-tangle-win   org-tangle (gone)     Plan Org tangle targets…
```

- Columns: number, state (with checks for an open one, as step 5b-2's line; the day and time
  for the others), branch, the session (or the worktree's directory, with `(gone)`), and the
  title, cut to the window.
- **Keys,** as `*pull requests: NAME*` and `*pr: #N*` have them:
  - `RET`, `o`: open it in the browser area, as above.
  - `w`: copy its address, as in `*pr: #N*` (`y` too, as in `*issues: NAME*`).
  - `v`: `*pr: #N*`, with its checks and threads, in that member's project (trusted only).
  - `g`: read again (once a minute; sooner says when it may).
  - `n`, `p`, `q`, `?`, as every list.
- **Opening it reads** (1 and 2 above, if due), and shows the record first, so it never waits
  on `gh`.
- **`C-u C-c a p`** lists every open space's, grouped by space (Q5 (a)).
- `o` in `*pr: #N*`, `*pull requests: NAME*` and `N o` stay on the system's browser (Q8 (a)); a
  later ADR moves ADR 0127's openers to the area together.

### Library items

- `oso-core`: `Mode::SpacePulls` for the list's buffer, and the editor's record of its rows, as
  `Mode::GitPrList` has (ADR 0127 step 5a-1).
- `oso`: `sessions::spaces::pulls` (the record, its file and matching), the record's reads in
  `sessions::worktree::jobs`, and the commands `space-pulls`, `space-pull-open`,
  `space-pull-copy-link` and `space-pull-view`. No new crate, crate edge or trait; no
  dependency.

### Tests

- **No real `gh`.** Every test uses a stand-in `gh` script, as `sessions/worktree/tests.rs` and
  `vcs/pr/work/tests.rs` do, and the e2e tests `OSO_DEV_GH` (dev builds only), as
  `tests/e2e/git_pr.rs` does. The stand-in logs its arguments so tests can say which calls ran.
- **The record:** matching by branch; a fork's, the main checkout's, and a merged one made
  before its worktree left out; an open one from before kept; the 64 and 2,000 bounds, open ones
  never dropped; the file: private directory, bad lines, other spaces' lines kept, a write that
  fails leaves it whole; property tests over titles and branches for the escaping and the cut.
- **The reads:** open becomes merged and closed through 2; 2's limit of 8; 3 recording from the
  merged test; `gh` missing, exit 4, a run past its time (the stand-in sleeps; the time is made
  short in the test), a run that says too much, JSON of another shape: the record unchanged and
  the header's words; at most one read a minute; none for an agent's `worktree_list` beyond 3's
  free answers.
- **The `gh pr create` trigger:** the command splitter (`cd x && gh pr create`, `echo "gh pr
  create"`, `gh  pr  create`, `gh pr list`, `ghx pr create`), with a property test; the read
  started once at the result and bounded by the minute; none for a session outside a space's
  worktree.
- **The views:** a worktree row's merged and closed line, escaped; `o` and `y` asking for the
  built address (the opening itself is asserted at the request it makes; no test opens a
  browser); the list's rows, order and keys; `C-u`'s grouping.
- **e2e:** one flow with the stand-in: a worktree session's branch gets an open pull request,
  `*Spaces*` shows it, the stand-in merges it, the worktree is removed, `C-c a p` lists it as
  merged, `w` copies the address. The rest is unit-tested.
- **In the app:** `verify-in-app` with a scratch state directory and the stand-in `gh`, for the
  rows' look and `o` placing the page in the area.

### PR split

| PR | What | About |
|---|---|---|
| 1 | The record: file, matching, reads 1–4 and their person triggers, the merged test's fields; no view yet | 900 lines with tests |
| 2 | The list: `*pulls: SPACE*`, `C-c a p`, the space menu's `p`, `C-u`, keys, user docs | 700 |
| 3 | The rows: merged and closed lines, `o` and `y` in `*Spaces*`, `?`, user docs | 400 |
| 4 | The read after a native session's `gh pr create` | 250 |

Each PR updates `docs/user/daily-use.md` where it changes what the person sees, and this ADR's
"As built".

## Changes to accepted ADRs

- **[ADR 0127](0127-source-control-and-github.md), step 5b-2:** "It reads when the tree first
  shows the repository and on the person's `g`": it also reads when the person opens
  `space-pulls`, presses `g` there, or enters the pane, and after a native session's `gh pr
  create`, under the same once-a-minute limit. "It never reads for an agent's doing" holds but
  for that one read. Its answers also feed the space's record. "With no `gh` … nothing shows and
  nothing is said" holds for rows; the list says why.
- **[ADR 0121](0121-agent-sessions-and-spaces.md), step 4's squash test:** its `--json` fields
  gain `title,createdAt,mergedAt`, and a merged pull request it finds for a space's worktree is
  recorded. Its decision is unchanged.
- **[ADR 0136](0136-issue-spaces.md):** a space's record gains a companion file,
  `space-pulls`, forgotten with it.

## Consequences

- The author finds every pull request a space's sessions opened, in one list or on the rows,
  for as long as the space is kept, with no question to the orchestrator.
- A native session's new pull request shows within a minute; a TUI session's at the person's
  next read.
- A pull request opened from a main checkout is not found. One from a branch pushed under another
  name is, while it is open, since "Tied without the name, as amended".
- Orchestrators still answer "where is the PR" with `gh` or their transcript.
- One more file in the state directory; no new dependency, process kind or host.

## Alternatives considered

- **`space_status` returning the record** (proposal 3): no new process, and orchestrators
  answer without `gh`. Not taken (the author, Q7).
- **Taking the address from a session's `gh pr create` output.** No `gh` call is needed, but the
  output is the agent's words, and an agent could name any address. It only starts a read.
- **`gh pr list --state all` in place of `--state open`.** One call, but its 100 newest pull
  requests of a busy repository cover a few days: an open one older than that would vanish from
  the rows, which `--state open` keeps.
- **One `gh pr list --head B --state all` per worktree.** Exact, but a call per worktree on every
  read, against one per repository.
- **Keep the record in `spaces`.** Every state change would rewrite every space, and a build
  before this ADR rewrites `spaces` without the field.
- **A timer.** Fresh without asking, but step 5b-2 ruled out reading on a timer, and it spends
  the person's rate limit while no one looks.
- **A group row under each space in `*Spaces*` for removed worktrees' pull requests** (Q2
  (b)). Not taken: the list holds them.

## The author's answers (2026-12-06, through the orchestrator)

1. **Freshness:** (b) the person's doing, and one read after a hosted session's `gh pr create`,
   at most once a minute per repository. oso sees only a native session's tool calls, so a TUI
   session's is read at the person's next read (see "When 1 and 2 run").
2. **Removed worktrees in `*Spaces*`:** (a) only in the list.
3. **The orchestrator's row:** (a) `o` and `y` act on the space's newest open pull request,
   else its newest.
4. **The main checkout:** (a) its branch's pull request belongs to no space.
5. **`C-u C-c a p`:** (a) every open space's, grouped by space.
6. **A per-session field:** dropped with proposal 3.
7. **Which proposals:** 1 and 2; not 3.
8. **`o` elsewhere:** (a) ADR 0127's openers stay on the system's browser for now.

## As built

### PR 1: the record (2026-12-06)

- `sessions/spaces/pulls.rs` keeps the record (`SpacePulls`) and ties what a read found to a
  held worktree; `sessions/spaces/pulls/record.rs` reads and writes `space-pulls`;
  `vcs/pr/status.rs` reads `gh pr view N`'s answer; `app/sessions/watch/pane/pulls.rs` feeds
  the record from the tree's reads and the merged tests. The worker writes it as `SpaceJob::
  RememberPulls`, beside `Remember`, and gives it back with the recalled spaces.
- **The follow-up's numbers are the root's:** the app asks the job to follow up the numbers the
  record calls open among those found in that repository's root, the most recently read first;
  the job leaves out those its open list holds and reads at most 8.
- **A tree's read that fails is now reported** (`Report::TreePulls` carries a `Result`), so
  that the list can say why; the rows keep what they showed, as before, and the app only logs
  it until PR 2.
- **The merged test** reports what merged a branch as `Report::MergedPull`, from a listing's
  `gh` answers (the person's and an agent's) and from a removal's checks, before the removal
  clears the worktree from its space. `Merged::PullRequest` carries the pull request read, not
  only its number.
- **Deviations:** (1) Read 4, oso's own `N c`, does not parse the number from `gh pr create`'s
  run: it starts a read of the repository, as a native session's `gh pr create` does, and is
  built with that in PR 4. (2) oso never forgets a space today, so nothing but the bounds
  removes a record. (3) `gh` exiting 4 is said as "gh is not logged in (gh auth login)" for the
  worktree jobs' `gh` reads only.

### PR 2: the list (2026-12-06)

- `commands/agent_sessions/pulls.rs` has `space-pulls`, `space-pulls-refresh` (the list's `g`,
  named apart so that `M-x` offers `space-pulls` everywhere, as `worktree-list-refresh` is),
  `space-pull-open`, `space-pull-copy-link`, `space-pull-view` and `space-pulls-keys` (`?`);
  they ask the host through `SpaceRequest::Pulls`, `PullsRefresh` and `Pull(PullAct)`.
  `space-pulls` is refused while spaces are off.
- `sessions/spaces/pulls/view.rs` lays the list out, a plain function of the record, now and
  the local offset; `app/sessions/watch/pane/pulls/list.rs` keeps each list's buffer, its scope
  (a space, or every open one) and which pull request each line names, and lays every list out
  again when a read comes, point staying on its pull request.
- **Deviation:** the list's rows are kept by the app with the list, as `*Worktrees*` keeps its
  rows, not in an editor record as `Mode::GitPrList` has: the list belongs to no project.
- The header's time is the last answer of the space's repositories' reads; "reading…" shows
  while one is under way, and why the last gave nothing (a listing that failed, `gh` missing or
  not logged in) is said there.
- `g` sooner than a minute says when it may read again; a repository with no trusted project
  open is not read, and `g` says so.
- `w` and `y` copy the address in the person's kill ring and clipboard as plain text.

- In a session's buffer, `C-c C-p` stays the pane (ADR 0143), so the Agents menu's `p` has no
  `C-c C-<letter>` twin there; `C-c a p` reaches it everywhere.

### PR 3: the rows (2026-12-07)

- A worktree's row keeps the tree's line for an open pull request. With none, it shows
  `PR #12 merged` or `PR #12 closed` when its newest one in the record ended. A worktree whose
  newest one is open, but which the tree's last read did not list, shows nothing until the next
  read. `SpacePulls::ended_lines` makes these lines in one pass over the record when the tree
  is built. The line goes in the row's tag, which is drawn dimmed and escaped as the open line
  is.
- When a merged test records a merge, the tree's cached open list drops that number and the
  tree draws again. The row says merged at once, not after the next read up to a minute later.
- `o` and `y` in `*Spaces*` are `sessions-pull-open` and `sessions-pull-copy-link` (`Person`).
  They ask the host through `RowAction::Pull(PullAct)`.
  `app/sessions/watch/pane/pulls/row.rs` finds the row's pull request in the record:
  - a worktree's row: the pull requests found in that worktree;
  - a session's row: those of the worktree row it hangs from;
  - an orchestrator's row, as its space's record names it: the space's.
  `sessions::spaces::pulls::first_of` picks the open one, else the newest, in the list's order.
  The opening and the copy are the list's own (`act_on_pull`). With none, the echo says "No
  pull request known for BRANCH: g reads them", or SPACE on an orchestrator's row.
- Any other row (a space, a repository, a group) says what `o` and `y` act on. The space's
  row is not taken as its orchestrator's: Q3 names the orchestrator's row only.
- `?`'s legend and the user docs' key table name `o` and `y`.

### PR 4: the read after `gh pr create` (2026-12-07)

- `sessions::spaces::pulls::runs_pr_create` splits a command at `&&`, `||`, `;`, `|`, a lone
  `&` and line breaks, and finds a part whose first three words are `gh pr create`.
  - Unit tests cover the ADR's cases.
  - Property tests check that the words after any separator count, and that a command without
    "create" never does.
- `app/sessions/hosting/native/pull_create.rs` looks at each batch of a native session's events
  before they are folded into its rows. It looks for a result of a `Bash` call that runs
  `gh pr create`, whatever the result.
  - The call is found among the rows by its id (`Rows::call`), or among the batch's own
    assistant messages, as a call and its result may come in one batch.
  - `hosting/native.rs` gains two lines for it.
- `read_after_pull_create` (`app/sessions/watch/pane/pulls.rs`) finds the linked worktree that
  the session's directory is in, as git last listed it, and reads that repository with its pull
  requests (reads 1 and 2), as `g` does. It does so only when a space holds that worktree, and
  under the same once-a-minute limit.
  - A main checkout, or a place in no space's worktree, starts no read.
  - A listing already under way is not asked again.
- **Read 4, `N c`:** a `gh pr create` run that oso starts carries `AfterRun::ReadSpacePulls`
  with its project's root, and the same read follows once the run ended. It follows only a run
  that went: a failed `N c` made nothing.
- A TUI session's `gh pr create` is still found by the next read the person causes, as the
  decision says.

## The open list read in two steps, as amended (2026-12-20)

In a large repository the author's list gave nothing: "gh took more than 10 s". The list asks for
every check of up to 100 pull requests. Measured on two large public repositories, 100 pull
requests took 5 to 6 s with the checks, and about 0.6 s without the authors, the reviews, the
addresses and the checks. That the checks caused the author's timeout is inferred from this: the
author's own repository was not measured. The author, 2026-12-20, asked for a read that gives its
answer there too. The tree's read is now:

1. **The open list, light:** `gh pr list --repo R --state open --limit 100 --json
   number,title,headRefName,isDraft,isCrossRepository`. It is reported as soon as it comes, so the
   record, `*pulls: SPACE*` and the rows have the pull requests before anything else is read.
2. **The reviews and the checks, by number:** `gh pr view N --repo R --json
   number,isDraft,reviewDecision,statusCheckRollup`, one run for each open pull request of the
   list that a row shows, at most 16 a read, 4 at once, and 10 s for all of them together. Their
   order: those of the worktrees the space in front holds, then the other open spaces'; then the
   others the record calls open, as one whose worktree is gone; then those of the repository's
   other worktrees.
   - A row keeps the review and the checks it showed until this read ends.
   - A pull request whose run failed, or that the 16 or the 10 s left out, then shows none.
   - A failure here is only logged. It takes back nothing the list found, and the header of
     `*pulls: SPACE*` does not say it.
3. **Then the follow-up by number and the judgment of the merged ones** (ADR 0275), as before, in
   a report of their own.

- **The limits stay:** once a minute a repository, 10 s a run, for the person's doing only, and
  the one read after a hosted session's `gh pr create`. "At most 2 `git` and `gh` jobs at once"
  holds for the jobs; one of them may now run 4 `gh`.
- **In numbers,** this adds at most 16 requests a read. With a read every minute all hour, that is
  at most 960 points more of the 5,000.
- Every run is still `gh pr list` or `gh pr view` by number, in the same empty directory.
- `*Worktrees*` (`worktree-list`) and `*pull requests: NAME*` still read the whole list.
- **Alternatives:**
  - A longer limit than 10 s: the rows would wait for all the checks, and a larger repository
    would pass that limit too.
  - One GraphQL query for the checks of several pull requests: one run in place of up to 16, but
    a new kind of `gh` call.
- **Tests,** with a stand-in `gh`: the list asks for no check and is reported before one is
  answered; a check read that fails or runs out of time leaves what the list found; a row keeps
  its checks until theirs are read; the order, and the 16.

## The list by state, as amended (2026-12-20)

With many pull requests in several repositories the list was hard to read. One row that said
"merged into release/2026-12-payments, not landed 12-19 07:45, checked 0 min ago" made the state's
column 79 cells wide for every row, so that at 97 columns no title showed. No row named its repository, and
nothing set what is open apart from what is done. The author, 2026-12-20, chose from pictures of
three drafts: by state, one line each, with every done one listed:

```
payments   3 open, 1 merged but not landed, 2 done   read 10:46

Open
  api #1284        ● 1  Retry a webhook that timed out                       webhooks           retry-webhooks
  web-client #431  ✗ 2  Check the address as typed       changes requested   address-form       checkout-form
  infra #88        ✓ 4  Alarm when the queue grows       review required     alarms             queue-alarms

Merged, not landed   checked 5 min ago
  web-client #429       The cart no longer loses a line  in develop          cart-race (gone)   cart-race

Landed or closed
  api #1281             Keep idempotency keys for a day  landed 12-20 06:45  idem-keys (gone)   idem-keys
  api #1270             Limit refunds to ten a minute    closed 12-18 06:45  rate-limit (gone)  rate-limit
```

- **Three groups, in this order:** the open ones; the merged ones judged not to have landed (ADR
  0275); the rest. The newest comes first in each, as before. A group with none is left out. While
  one of the rest is merged and not judged, their heading is "Merged, landed or closed".
- **The columns,** lined up over the groups, the first to leave a narrow window last:
  1. The number. In a space of two or more repositories its repository's name in the space comes
     before it, as `review-start`'s `p` has it (ADR 0322).
  2. The worst of its checks alone: `✗ 2` failed, else `● 1` still run, else `✓ 13` passed.
     `*pr: #N*` (`v`) has all three counts.
  3. The title, cut to 56 cells.
  4. The state, where the heading does not say it: the review or `draft`; the branch a merged one
     is in; `landed` or `closed`, with the day and the time.
  5. The session, or the worktree's directory, with `(gone)`; or `added by hand`.
  6. The branch.
- **The header** counts each group and says when the repositories were last read. Each repository
  whose last read gave nothing has a line of its own under it:
  `✗ web-client not read: gh took more than 10 s`.
- **How old the judgments are** is said once, in the heading of those not landed: the oldest one's.
  This and the groups replace the row's words ADR 0275 gave `*pulls*`; a row of `*Spaces*` keeps
  them.
- **The faces are those of `*Spaces*`,** by ADR 0326's roles: the error's for what failed and for
  "changes requested", attention's for what has not landed, success's for checks that run or
  passed and for "approved". What is done is quiet. No face is the only sign: a check has its
  mark, and a state its word or its heading.
- **Unchanged:** the keys, what is read and when, `C-u`'s list of every open space, and the
  escaping of every word from GitHub or a session. A row no longer says when a pull request that
  has not landed was merged.
- **Alternatives,** drawn for the author too:
  - By repository: shorter rows, but what is open is spread over the sections.
  - Two lines for each that is not done: all of it shows at 60 columns, at twice the height.
- **Tests:** the groups, the columns and their faces; the header; words of any kind and width.

## Tied without the name, as amended (2026-12-20)

In a space of four repositories the list was empty though each had an open pull request of the
space's work: the worktrees' branches had one name and were pushed under another, with `git push
origin fix:fix-v2` and no upstream. The author, 2026-12-20, asked that such a pull request be tied
too, and that an empty list say why it is.

**An open pull request is tied to a space** by the first of these that holds. A fork's never is, as
before.

1. **By name,** as decided above. It takes over one tied by 3 or 4. One whose head branch is checked
   out in the main checkout, or in a worktree no space holds, is that one's: 3 and 4 are not tried.
2. **By number:** the record has it. It keeps its space and its worktree, and takes the title and
   the state read. So a later commit, or the worktree's removal, does not lose it.
3. **By where a branch goes:** exactly one local branch has the pull request's head branch, on the
   remote `gh` is asked about, as its upstream or its push target, and a worktree is on it. Not
   where that branch was made from the head branch, as git then sets the same upstream; nor where an
   open pull request has that branch's own name.
4. **By commit:** a worktree's branch made the pull request's head commit, as its reflog says: by a
   commit, a cherry-pick, a revert, a patch, a merge or a rebase. Or it stands at that
   commit, moved since it was made, and was not made from the head branch; with no reflog, standing
   there is enough. So commits made after the push do not hide it, and a branch just cut from
   another's work, or brought up to date with it, does not take it.

- **Only worktrees the open spaces hold,** each on a branch, count in 3 and 4: never the main
  checkout (Q4), nor one on no branch. Of several in one space, the one made first has it, as a
  later one was cut from its work. Of several spaces, none has it.
- **A main line's pull request,** as from `develop` into `main`, is tied by name only: `main`,
  `master`, `develop`, what the remote's `HEAD` names, and the landing branches set (ADR 0275).
- **The record keeps the pull request's head branch,** not the worktree's, so the follow-up by number
  still drops only one whose head moved to another branch. Its file does not change.
- **In numbers:** no new `gh` call; the light list asks for one more field, `headRefOid`. Only when
  an open pull request is neither named nor known, three local git runs follow: the branches'
  upstreams and push targets, the remote branches, and the reflogs of the held worktrees' branches.
  Should one fail, names and numbers alone tie, and the log says so. Nothing is fetched.
- **Left over:** one merged before any read is not found, and `+` adds it. A branch cut from
  another's by its commit's id, whose upstream was then set to it, takes that one's; `D` forgets
  it until the next read.
- **Not changed:** the merged test of a removal, and the lines of the worktrees' rows in `*Spaces*`
  and `*Worktrees*`, still ask by the branch's name. The first decides a deletion, so widening it is
  a decision of its own.

**An empty list** says, once a repository was read, "No pull request of this space's worktrees",
and how many are open in its repositories, which `+` adds by number; or that none is open from a
branch of them. A repository in which no trusted project is open, where `gh` does not run, has its
line under the header, as one whose read failed: "✗ api not read: no trusted project of it is open".

- **Alternatives:**
  - Any pull request whose head commit the worktree contains: a stacked branch contains the one
    below it, and would take its pull request.
  - Only the commit the worktree stands at: one commit after the push would hide it.
  - Only an upstream: `git push origin fix:fix-v2` sets none.
- **Tests,** against real git: work pushed under another name, committed to, rewritten and rebased
  since; an upstream, a push target, and two branches that go to one; a branch cut from the head
  branch, idle, brought up to date, or pushed there; a main line's; the main checkout's; a worktree
  on no branch, or no space's; the record's order of the rules; and the words of an empty list.

## Adding by a name or an address, as amended (2026-12-20)

In a space of four repositories `+` seemed to do nothing: it refused a name that was not the
repository's in the space, and said so only in the echo area. The author, 2026-12-20, asked that the
reason stand in the list, that the prompt name the repositories, that `+` take a repository's name on
GitHub and a pasted address, and that a repository oso trusts be read with no buffer of it open.

**What `+` takes:** `NUMBER`, where the space has one repository; `REPO#NUMBER`; or the pull
request's address, `https://HOST/OWNER/REPO/pull/N`, with or without a tail. `REPO` is the first of
these that names one repository of the space:

1. its name in the space, as written;
2. its name on GitHub, as written: the last part of the address of the remote `gh` is asked about;
3. either of them, letter case ignored.

`OWNER/REPO`, `HOST/OWNER/REPO` and an address mean the repository whose remote names exactly that,
letter case ignored, never one that shares the last part alone.

- One that names none is refused with the names that do, each with its owner and name on GitHub where
  that calls it otherwise. One that could mean several is refused with those, unless they are
  checkouts of one repository.
- The remotes are read with `git` on the worktree jobs' pool, nothing fetched, only when the name in
  the space does not say, and only in repositories oso trusts. Nothing is asked of GitHub about a
  repository the space does not have.
- The prompt names the space's repositories where it has several.
- An agent's `space_pull_add` is unchanged: it names a repository as `space_status` does.

**Why one was not added** stands under the list's header, with what was typed, until the next `+`,
`g` or opening of the list. It is broken into short lines, as the list is not wrapped. An agent's
failed add is told to the agent alone.

**Read with no buffer open.** Opening the list, `g` and `+` also read a repository of the space that
no trusted project is open in, if the stored list of trusted projects trusts it by its path and by
the identity the space kept, as `space_pull_add` and a worker's start do (ADR 0136, step 4).

- Only on the person's key in the list. `*Spaces*` still reads only what is open, and shows nothing
  of what such a read listed; `v` and `review-start` still need an open project.
- It is the whole read: `git` and `gh`, and the fetch of the landing branches when one is due (ADR
  0275).
- The trust is made anew for each read, and the directory's identity is looked at again before git
  runs, so one made again at a trusted path is refused.
- A repository that is not trusted is not read: "✗ api not read: oso does not trust it", in place
  of "no trusted project of it is open".

**An open list that came back full** holds the newest 100 alone, forks' among them, so the empty list
then says "or more" after its number: "96 or more are open in its repositories".

- **Alternatives:**
  - The last part of an address alone: it would take another owner's repository for the space's.
  - Trust by the path alone: another directory put at that path would be read.
  - The reason in the echo area alone: the next message takes it away, which is how it was missed.
- **Tests:** what the prompt takes, and which of four repositories it means; names that differ in
  letter case alone, two checkouts of one, another owner's and another host's; the list's words; and
  a flow with a space of four repositories, three trusted and none open.

## Past the newest 100, as amended (2026-12-20)

`gh pr list` is asked for the newest 100 open pull requests. In a repository with more, an older one
of a space's worktree was never seen. The author, 2026-12-20, decided that the person's own are then
asked for too.

- **When:** the list came back full, and a worktree an open space holds has no open pull request:
  none in the record, and none in that list by its branch's name or by a tie. One on no branch, or on
  a main line, is not counted.
- **What:** one more `gh pr list` with `--author @me`, the same fields and limit, in the same read, so
  at most once a minute for a repository. `@me` is the login `gh` uses: oso neither reads nor keeps it.
- **Order:** the list is reported first. What the second run adds is joined to it, tied by the same
  rules and reported again; the checks are read after it, so that such a one has its own at once.
- **If it fails,** the list stays as it came, and the log says why.
- **Missed:** one opened by another account, and the person's own past their newest 100. `+` adds it.
  The empty list still says "or more".
- **Alternatives:**
  - One `gh pr list --head BRANCH` for each branch pushed: exact whoever opened it, but as many runs
    as there are such worktrees.
  - A higher limit: more requests at every read, and the same fault further on.
- **Tests:** a full list with a worktree that lacks one asks once more and ties what it finds; a
  failure leaves the list; none lacking, or only one on a main line, asks no more.

## The list in a float, as amended (2026-12-20)

The list took a window, and said its keys nowhere. The author, 2026-12-20, from pictures, chose that
it show in a buffer float ([ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)), as the
lists of pages, downloads and bookmarks do, with their panel, title, bar and keys on the edge
([ADR 0315](0315-where-floats-appear-and-how-they-are-answered.md)).

- **Its place:** centred on the editing area, at most 150 columns and 90% wide, at most 24 rows and 60%
  high, so that a row's every column shows in a wide window. In a narrow one the last columns go past
  its edge: the branch, the session, then the review. (Not chosen: the other lists' 62%, which cut the
  branch off in a window of 185 columns.)
- **Its keys on the edge:** `RET open  v view  w copy  D forget  + add  g read  a all spaces  q close`.
  The first four are dim while the list has no pull request, and `+` in every space's list. Where
  they do not all fit, they leave from the end, but `q close` stays. `o`, `y` and `?` work and are not
  named.
- **`a`** is new: it lists every open space's, and from there, as `this space`, the space in front's
  again. `C-u C-c a p` still lists every space's.
- **The bar** is always on a pull request, never on a heading: `n`, `p`, `C-n`, `C-p` and the arrows go
  from one to the next. It stays on its own as the text changes, or goes to the next once that is gone.
- **What closes it:** `RET`, `o` and `v`, which show the pull request where they did before, as from the
  window beneath; `?`, as the float would cover `*Help*`; `q` and `C-g`; and any key it lacks, which then
  acts beneath, as in any buffer float. A `v` that has no trusted project leaves it open and says why.
  Closed, its buffer is gone.
- **`+`:** its prompt hides the list, which then comes back. Why one was not added stands in the list,
  wrapped to its width, and no longer in the echo area too; that says it once the list is closed.
- **Lost, and accepted by the author:** the list does not stay open beside the work, opening several
  takes `C-c a p` for each, and it has no isearch. There is no key back to a plain buffer.
- **Agents** no longer read it with `text`: a float's buffer is withheld from them (ADR 0193).
  `space_status` still gives an orchestrator its space's, with no title.
- **Tests:** the dev socket gives none of a float's text either, so the flows check that it opens, what
  `gh` was asked, the address `w` copies for each row, and that a failed `+` leaves it open. The words,
  the bar, the edge and what the record and the reads make of the list have unit tests.
