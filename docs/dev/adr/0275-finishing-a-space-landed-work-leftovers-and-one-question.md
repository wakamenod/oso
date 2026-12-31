# 0275. Finishing a space: landed work, leftovers and one question

- Status: Accepted, amended by 0297 and 0140 ("A calm pane, as amended", 2026-12-19; `space X?`, 2026-12-21); "`M` and sessions in no space, as amended" (2026-12-31)
- Date: 2026-12-11

## Context

The author used spaces heavily on a project whose work flows through an integration branch.
These problems came up, described generically:

1. **"Merged" is not "landed".** A pull request first merges into an integration branch; a
   later pull request brings that branch into the production branch. Check 5 of a removal
   ([ADR 0121](0121-agent-sessions-and-spaces.md), step 4) counts a branch merged when its tip
   is in `refs/remotes/R/{main,master,develop}` or the remote's `HEAD`, or when a merged pull
   request into one of those holds it. An integration branch is often `develop`, or the
   remote's `HEAD`. So `worktree_remove` takes the worktree with no question, and `*Spaces*`
   shows `PR #N merged` ([ADR 0243](0243-a-spaces-pull-requests.md)), before the work reaches
   production. Nothing is fetched (ADR 0121, "Merged work is not ready for review, as
   amended"), so a ref can be days old. The orchestrator re-checks by hand every time.
2. **One issue, several spaces.** An issue's work was split over several spaces of similar
   names, and a worktree was made in an unrelated space. `space-new` never refuses a name: it
   makes it unique with `-2`, `-3` (`Spaces::unique`), so a second space for the same issue
   is made with no word. Which space is the real one is hard to tell, and closing or cleaning
   the wrong one risks work.
3. **No link to the issue.** A space's record has an `issue` field (ADR 0136), but no command
   or tool sets it. Space names follow whatever the description or the naming run gave.
4. **Leftover work.** Worktrees held uncommitted changes, or commits that are on no remote;
   some repositories have no remote at all. A removal refuses uncommitted files (check 2) and
   keeps the branch, but nothing lists commits that are on no remote, so the person cannot
   see what exists only on this machine before they clean up by other means.
5. **Sessions and buffers pile up.** Over 140 buffers, most of them stopped sessions' terminal
   buffers and composers. A stop and an archive keep the buffers (ADR 0179; ADR 0121, "Removal
   archives its sessions, as amended"); nothing closes them in bulk. Closing a space stops its
   idle sessions but does not archive them. Session names are unique per directory only at a
   start (`Table::name_in`), so sessions of one name sit in several spaces.
6. **Cleanup asks the person many times.** Each unmerged worktree asks (ADR 0220), each
   worktree that holds another space's session asks (ADR 0221), each draft asks (ADR 0248),
   each stop of a running session asks unless allowed (ADR 0179), each one separately.
7. **Closed spaces pile up.** Closing only archives a space: its record, directory and
   worktrees stay, and nothing deletes a space (ADR 0136: "oso deletes no space directory").
   At most 256 spaces are kept, archived ones included. Long-lived spaces (a coordinator,
   oso's own development) sit in one list with per-issue ones.

The author proposed: record the pull requests a space waits on and say in `*Spaces*` when they
land in `main` or a configured production branch; a `space-finish` that asks once, then
removes landed worktrees, archives the sessions, closes their buffers and closes the space; a
"permanent" mark on spaces; and deleting old closed spaces in bulk.

### What exists to build on

- **The space's pull-request record** (`<state>/space-pulls`, ADR 0243): per space, each pull
  request's repository, number, head branch, title, state (`open`, `draft`, `merged`,
  `closed`), times, worktree and sessions, kept past the worktree's removal. Read by `gh pr
  list --state open` and `gh pr view N`, at most once a minute per repository, on the person's
  doing or a native session's `gh pr create`, never on a timer.
- **The merged test** (`sessions/worktree/merged.rs`): ancestry against the remotes' main lines
  as last fetched, then `gh pr list --head B --state merged` for a squash merge, base in the
  main lines.
- **The removal's checks and questions** (ADR 0121 step 4, 0220, 0221, 0222, 0248), and the
  close of a space (ADR 0136 Q9, 0219).
- **All git and `gh` runs** go through `oso_platform::process`, on the `oso-sessions-git` pool
  and `oso-sessions-remove`, off the UI thread.

## Decision

The author accepted this ADR on 2026-12-11, through the orchestrator session, choosing (a) for
every question below ("The author's choices"). They also approved the items `REVIEW.md` gates:
the tools `space_pull_add` and `space_finish`, `space_status`'s pull requests, `worktree_list`'s
`landed` and leftover fields, `space_new`'s `issue` and `duplicate`, oso's bounded `git fetch`
in trusted repositories, and moving a space's directory on a delete. Sizes: **S** up to about 400 lines with tests, **M** about 400 to 1,200, **L** more.

### 1. Landed: a second state after merged (M)

- **Landing branches.** A repository's work is *landed* when it is in one of its landing
  branches on its remote. They are set in the person's `config.toml` only, never from a
  repository or an agent (a repository could otherwise call its own branch production):

  ```toml
  [git]
  landing = ["main", "master"]          # the default

  [[git.repository]]
  root = "~/src/service"                # a main checkout, matched by path and identity
  landing = ["production"]
  ```

  With no `main` or `master` on the remote and no setting, the branch the remote's `HEAD`
  names is the landing branch, as today. `develop` is no longer one by default.
- **Merged and landed are kept apart.** A branch or pull request merged into a main line that
  is not a landing branch (an integration branch) is `merged` with its base named; one whose
  work is in a landing branch is `landed`. The record (ADR 0243) gains the state `landed`,
  the base branch, the merge commit and when oso first saw it landed. Old builds read the
  extra fields as absent and the state `landed` as a bad line: the record is written with a
  version bump, so an older build does not drop the line (Q1).
- **How landed is found,** cheapest first, each on the worker:
  1. *Base is a landing branch:* a merged pull request into it is landed. This covers squash
     and rebase merges with no ancestry at all.
  2. *Base is another branch B:* landed when the pull request's merge commit (`gh`'s
     `mergeCommit`, one more field on today's calls) is an ancestor of a landing branch's
     remote ref. This covers B brought in by a merge or a rebase.
  3. *B brought in by a squash:* landed when a merged pull request from B into a landing
     branch has a head commit that the first merge commit is an ancestor of: `gh pr list
     --head B --base L --state merged --json number,headRefOid,mergedAt`, at most 10, newest
     first. Ancestry is asked within B's history, which the fetch below brings.
  4. *A worktree with no pull request known:* its tip is an ancestor of a landing branch's
     ref, as check 5 reads ancestry today.
  Nothing else counts as landed: a branch's own upstream, an integration branch, or a
  closed pull request.
- **A fetch, bounded.** Ancestry is only as good as the remote refs, so oso fetches, for a
  trusted repository only: `git fetch --no-tags --no-recurse-submodules --no-write-fetch-head
  R` with refspecs for the landing branches and the recorded pull requests' base branches,
  each into its own `refs/remotes/R/…`, with `GIT_TERMINAL_PROMPT=0`, 30 s and the git
  runner's usual environment. It never fetches into a local branch and never prunes.
  - **When:** on the person's `g` in `*Spaces*` and `*pulls*`, on entering the pane, on
    opening `space-finish`'s plan, before a removal whose record says merged but not landed,
    and on an agent's `worktree_list` or `space_finish`. At most once in 5 minutes per
    repository, `g` and the finish plan once a minute. Never on a timer, as ADR 0243 says.
  - **Failing:** offline, a refused login or a time-out keeps the refs as they were; every
    view says how old the landed judgment is ("as of fetch 14:02"). A stale ref can only
    make work look *not* landed, which asks, never removes.
  - **Security:** a fetch runs what the repository's config names for transport (a credential
    helper, `core.sshCommand`) and its `reference-transaction` hook. oso runs git only in
    trusted repositories (ADR 0114), and the person's own `git fetch` there runs the same, so
    this adds no new trust; it is a new network effect of oso's doing, which `REVIEW.md` gates
    (Q2).
- **Removal before landing.** An agent's `worktree_remove` goes with no question only when the
  branch is *landed* (today: merged). A branch merged but not landed asks the person, as a
  branch not merged does (ADR 0220), in words that say where it is: `Branch "B" is merged into
  "origin/develop" (PR #12) but not yet in "origin/main"`. The person's `worktree-remove`
  question says the same. The branch is still never deleted.
- **What `*Spaces*` shows:** a worktree row `PR #12 merged → develop` (amber, waiting) or `PR
  #12 landed` (dimmed, done); a space's row `2/3 landed` while it waits on any, and `ready to
  finish` once every recorded pull request is landed or closed and nothing in section 3 keeps
  a worktree. `*pulls*` gains a `landed` state and the base column.
- **What agents see:** `worktree_list` gives `merged_how` and a new `landed` (`true`,
  `false`, or `null` when unknown), and `space_status` gives the space's recorded pull
  requests with their state, base and `landed` (today it gives none, ADR 0243 Q7). This is
  what the orchestrator now checks by hand (Q3).

### 2. The pull requests a space waits on (S)

- **Recorded by branch, as now, and by hand.** Beyond the pull requests found from the space's
  worktrees (ADR 0243), the orchestrator or the person can add one by repository and number:
  the integration-to-production pull request that carries the work, or one in a repository
  the space holds no worktree of.
  - `space-pull-add` (`Person`, in `*pulls*` as `+`) and a new tool `space_pull_add { repo,
    number }` (`Change`, `Asks::No`, the caller's own space only, a member repository only).
    It writes only the record and causes one `gh pr view`, bounded as ADR 0243's reads (Q4).
  - `space-pull-remove` (`Person`, `D` in `*pulls*`) forgets one; no tool removes.
- A pull request added by hand counts toward `ready to finish` like any other.

### 3. Leftover work, listed before any removal (S)

- **What a worktree holds that a removal or a deletion could lose,** read by the job that reads
  its row (`*Worktrees*`, `worktree_list`, the finish plan), all local, no network:
  - uncommitted and untracked files (today's check 2, refused);
  - **commits on no remote:** `git rev-list --count TIP --not --remotes`, and whether the
    branch has an upstream;
  - **a repository with no remote:** every commit is local; said once per repository;
  - **stashes made on the branch:** `git stash list` entries whose subject names it (the stash
    is shared by every worktree, so a stash made in a removed worktree is easy to forget);
  - what git ignores there and a removal deletes (today's list: `.env`, build output).
- **Shown** as one line per worktree in `*Worktrees*`, the finish plan and `*Spaces*`' `?`, and
  in `worktree_list` as `unpushed`, `upstream`, `stashes` and `no_remote`.
- **Rules:** none of these refuses more than today, as a removal keeps the branch and its
  commits. But a finish (section 4) never removes a worktree with commits on no remote unless
  the person marks it in the plan, and a space deletion (section 7) is refused while the space
  holds any worktree.
- **As built, step 2 (2026-12-11):** `sessions::worktree::leftovers` reads them on a listing's
  job, through the git runner every worktree job uses: the stash once per listing (`git stash
  list`, at most 1,000 entries, counted by the branch the subject names), then for each row
  `git rev-list --count HEAD --not --remotes` by the commit id git listed (not run when the
  repository has no remote, so a whole history is never walked) and the branch's upstream from
  the `for-each-ref` the facts already read (`RepoFacts::upstreams`). A listing now reads what
  git ignores too, as a removal does. They are kept on the row (`Looked::leftovers`,
  `Looked::ignored`) for the finish plan. `*Worktrees*` gives a row an `on this machine only:`
  line when anything is left, at most three ignored names and a count of the rest, and says
  `No remote` once under its heading. `worktree_list` gives the four fields as counts and flags;
  no ignored file's name goes over the agent channel. `*Spaces*`' `?` waits for the finish
  (step 5).

### 4. `space-finish`: one plan, one question (L, the tool M)

- **The person's command** `space-finish` (`Person`, menu `f`, `F` on a space's row) opens
  `*finish: SPACE*`, built on the worker after the fetch, showing the record first:

  ```
  Finish space login-timeout (fetched 14:02)

  Worktrees
    x  login-timeout/api      PR #12 landed               clean
    -  login-timeout/web      PR #15 merged → develop     kept: not landed
    -  login-timeout/spike    no PR, 2 commits on no remote   kept: unpushed
    -  login-timeout/docs     draft in session "docs"     kept: draft
  Sessions (archived, buffers closed)
    x  orch, api, web, spike   4 stopped, 1 idle (stopped first)
  Buffers
    x  9 session buffers;  kept: *claude: docs* (draft), notes.md (unsaved)
  Then the space is closed.
  ```

  - Every row a removal would take with no question is marked `x`; every other row says why it
    is kept. The person may mark a kept worktree with `m` when the only reason is "not landed"
    or "unpushed" (the branch is kept either way); a draft, an unsaved buffer, uncommitted
    files and a busy session cannot be marked.
  - `x` (or `y`) asks once: `Finish space "login-timeout": remove 1 worktree, archive 5
    sessions, close 9 buffers, close the space?` Every check runs again in the jobs, as today;
    a row whose state changed since the plan is skipped and said, and the rest goes on.
  - `g` rebuilds the plan; `q` leaves with nothing done.
- **What a finish does, in order:** stop the settled sessions in the space; archive every
  session of the space, stopped ones too; remove the marked worktrees (ADR 0121's removal,
  never `--force`, never the branch); close each archived session's buffers (section 5); close
  the space (ADR 0136 Q9), browser pages too (ADR 0253). A finish with worktrees kept still
  closes the space; the kept worktrees stay in its record, and `*Spaces*` shows the closed
  space with `2 worktrees kept`.
- **The tool** `space_finish { space }` (`Change`, hosted sessions only, the caller's own
  space or any open one, as `space_close`): builds the same plan and **always asks the
  person**, one `Agent:` question whose `?` shows the plan buffer. Only the rows marked `x`
  are done: an agent cannot mark a kept row, and the person can before answering. The
  caller's own space finishes after its turn, as ADR 0219's close of one's own space waits.
  The reply says what was done and what was kept, with reasons (Q5).
- **A permanent space** (section 6) cannot be finished, only tidied (section 5).

### 5. Sessions and buffers (M)

- **An archive closes the session's buffers.** Archiving a session, by any path (the person's
  `A`, `session_archive`, a removal, a finish, `sessions-tidy`), kills its terminal or
  transcript buffer and its composer, except:
  - a composer or a terminal input box holding the person's draft (kept, as ADR 0248 says a
    draft must not be lost unasked);
  - a buffer shown in the selected window right now (closed once it is no longer shown).
  The conversation stays in Claude Code's transcript; `session-resume` and `A` under
  `Archived` bring the session back with new buffers. Setting `[sessions]
  archive_closes_buffers = false` keeps today's behaviour (Q6).
- **`sessions-tidy`** (`Person`, `C-c a T`): one plan buffer, as the finish's, listing stopped
  and failed sessions in closed spaces and stopped sessions untouched for 7 days (prefix
  argument: days), to archive with their buffers; one question. No tool.
- **Closing a space archives its stopped sessions** too (today it only stops them), so a
  closed space leaves no stopped session behind; `space-reopen` lists them under `Archived`.
- **Same-named sessions:**
  - A start's name is unique among every session not archived, whatever its directory or
    space (today: per directory), the suffix `-2` as now. Rename already requires this.
  - Where a name is shown outside its space (`*Spaces*`' other spaces, buffer names, the
    session switch, questions), a name shared with an archived session or a session of another
    space is shown qualified, `name@space`. `session_list` and the tools' name lookup take
    `name@space` as well as an id.
  - `SendMessage` names are Claude Code's; oso does not change them.

### 6. Permanent spaces (S)

- A space's record gains `permanent` (default false). `space-toggle-permanent` (`Person`,
  menu `P`). No tool sets it.
- `*Spaces*` shows permanent spaces in a section of their own above the issue spaces.
- A permanent space is never closed, finished or deleted by an agent (`space_close` and
  `space_finish` refuse it), and the person's `space-close` asks first. Its sessions and
  buffers are still tidied by `sessions-tidy`.

### 7. Deleting closed spaces (M)

- **`space-delete`** (`Person`, `D` on an archived space's row) and **`spaces-delete-closed`**
  (`Person`; archived for 30 days or more, prefix argument: days; permanent spaces never). One
  plan, one question. No tool.
- **Refused** for a space that still holds a worktree (finish or remove them first), and for
  an open one.
- **What a delete does:**
  - forgets the space's record, its pull-request record and its instructions file;
  - forgets its archived sessions' records (their conversations stay in Claude Code's
    transcripts, which ADR 0145's search still finds);
  - **moves the space's directory** (with `handoff.md` and the orchestrator's notes) to
    `<[spaces] root>/.deleted/<slug>-<YYYYMMDD>`, a rename on the same file system, checked
    as a start checks it (owner, mode, not a link, recorded identity). oso never deletes a
    file there; the person empties `.deleted` themselves (Q7);
  - leaves Claude Code's own memory and transcripts under `~/.claude/projects/` untouched:
    they belong to Claude Code, and keyed by the old path they are found by nothing new.
- The plan names each space with its issue link, its age, and whether `handoff.md` is there.

### 8. The issue link, duplicates and names (M)

- **Setting it:** `space-new` asks for an optional issue after the description (empty skips),
  `space-set-issue` (`Person`) sets it later, and `space_new` gains an optional `issue`.
- **Its form:** a URL `https://HOST/OWNER/REPO/issues/N` (or `/pull/N`), `OWNER/REPO#N`, or
  `#N` read against the space's first member's GitHub remote; kept canonical as
  `HOST/OWNER/REPO#N`. Other text (a tracker's key) is kept as typed, cleaned, at most 200
  bytes. Never fetched: oso only builds the address, as ADR 0243 builds a pull request's, and
  `o` on the space's row opens it in the browser area.
- **Duplicates:** a space is a duplicate when another space not deleted has the same canonical
  issue, or its slug would only differ by today's `-N` suffix from an open space's.
  - The person's `space-new` asks: `Space "login-timeout" already has this issue (open): RET
    enters it, y makes another`.
  - An agent's `space_new` is refused, naming the existing space and saying to use it; with
    `duplicate: true` the call always asks the person, whatever ADR 0135's setting.
  - `*Spaces*` marks every space that shares its issue with another (`⧉ also in web-login`).
- **Names:** with an issue, the slug starts with its number, `123-login-timeout`, and the
  display name ends with `#123`; the rest comes as today (ADR 0159). The orchestrator's text
  asks for branches `<slug>/<task>`, as now; a worktree whose branch starts with another open
  space's slug is marked in `*Spaces*` (`branch of space X?`), and `M` on it moves it there
  (step 9; ADR 0151's move is a session's from outside oso, and cannot carry a worktree).
- **Merging two spaces** (`space-merge-into`, `Person`): moves one space's worktrees,
  sessions and pull-request records into another and closes it. A later PR, only if the marks
  above are not enough (Q8).

### 9. Which questions fold into one

| Question today | In a finish or tidy plan |
|---|---|
| Unmerged or not-landed worktree (ADR 0220) | Folded: a kept row the person marks `m`; the plan names the commits |
| Another space's session in the worktree (ADR 0221) | Folded: named on the row, archived by the plan's `y` |
| Stopping a running, settled session (ADR 0179) | Folded |
| What git ignores and a removal deletes | Folded: listed on the row |
| Commits on no remote | Folded: listed; the row is kept unless marked |
| Draft in an input box or composer (ADR 0248) | **Not folded**: the row is kept; the person sends or clears it |
| Unsaved buffer, uncommitted files, busy session, background shell | **Not folded**: kept, as today's refusals |
| Closing a permanent space | **Not folded**: the finish is refused |

A plan with per-row marks keeps ADR 0220's reason for no bulk question ("one `y` should not
lose track of them"): each branch and session is on its own row before the one `y`.

## Plan

Each step is one pull request, in this order.

1. **Landed** (section 1), in two pull requests:
   - **1a:** the landing setting, the fetch, check 5 for removals, the words, `worktree_list`'s
     `landed`. M. Touches the agent channel's replies.
   - **1b:** the record's `landed`, its base and merge commit, the version bump (Q1), and the
     `*Spaces*` and `*pulls*` rows, with their fetch on `g` and on entering the pane. M.
2. **Leftovers** (section 3): the per-worktree lines and `worktree_list`'s fields. S.
3. **Permanent spaces** (section 6). S.
4. **Sessions and buffers** (section 5): archive closes buffers, a close archives stopped
   sessions, names unique and qualified, `sessions-tidy`. M.
5. **`space-finish`, the person's command** (section 4), on 1 to 4. L.
6. **`space_finish` and `space_pull_add`, the tools**, `space_status`'s pull requests
   (sections 2 and 4). M. New tools: the author approves them.
7. **The issue link, duplicates and names** (section 8), `space_new`'s `issue`. M.
8. **Deleting closed spaces** (section 7). M.
9. *(Only if asked)* `space-merge-into`. M.

Steps 2, 3 and 7 are independent of 1 and can go in parallel.

### Step 1a, as built (2026-12-11)

- **The setting:** `[git] landing` and `[[git.repository]]` (`root`, `landing`) in
  `config::git`; a branch name must be one a refspec carries as it is (`landing::plain_branch`), at most
  16 a list and 64 repositories. A repository's root is matched to its main checkout by path,
  links resolved (`same_place`), not by device and inode: the setting names a place, and a
  repository moved there takes it.
- **Where it is read:** `sessions::worktree::landing` (`Landing`, `Fetches`, `fetch`). The app
  makes them from `[git]`, `~/` expanded, and gives the jobs the settings in force each time it
  asks for one (`Jobs::set_landing`);
  `RepoFacts` gains `landing` and `fetch_failed`, and a configured landing branch counts as a
  main line too, so a session's work merged into it is not ready for review.
- **`Merged`** gains `Promoted` (landed through an integration branch) and `Integrated`
  (merged, not known landed); `is_merged` keeps its meaning for reviews, and `is_landed` is
  what a removal with no question needs. Neither ever counts the branch's own copy, which a
  remote's `HEAD` may point to. `gh pr list`'s merged fields gain `mergeCommit`; the promotion
  test asks the same `gh pr list --head B --state merged` with the integration branch as `B`,
  so no new kind of `gh` call is made.
- **When it fetches:** after a listing's rows are out, so no row waits for it, then each row
  not landed is judged again: the person's `*Worktrees*` listing at most once a minute per
  repository;
  an agent's `worktree_list`, and a removal or its check whose work is merged but not landed,
  or pushed and not known merged, once every other check holds, at most once in five minutes.
  A fetch that fails keeps the refs and adds its reason to the row's and the question's words.
  Nothing in 1a fetches for `*Spaces*` or `*pulls*`; 1b does, and says how old a judgment is.
- **Words:** `worktree_remove`'s and `worktree_list`'s descriptions, and the orchestrator's
  text, say "landed"; `worktree_list` gains `landed`.

### Step 1b, as built (2026-12-11)

- **The record, version 2** (Q1 (a)): a space's pull request keeps its base, head and merge
  commit, when it was last judged and when oso first found it landed; the file writes the
  state `landed` for it. Version 1 had no version line, and a build that reads it drops a line
  of a state it does not know and then writes the file without it: so version 2 is a file of
  its own, `space-pulls-2`, its first line `{"version":2}`. It is read in place of
  `space-pulls` once it exists; until then `space-pulls` is read, and never written. An older
  build keeps its own file as it was, and never sees version 2's lines; what it records after
  the upgrade is found again by the next read of the repository's pull requests. A file of
  another version is neither read nor replaced.
- **Judged where:** the tree's read of a repository's pull requests (`g` in `*Spaces*`,
  entering the pane, `g` in `*pulls*`, after a native session's `gh pr create`), at most once a
  minute and never for an agent's doing, judges up to eight merged pull requests not known to
  have landed, those judged longest ago first. `gh pr view` gains `baseRefName`, `headRefOid`
  and `mergeCommit`, and is asked again for a merged one whose base or head the record lacks.
  Before judging, the landing branches are fetched if a fetch for the person is due: the same
  limit, once a minute per repository, as `*Worktrees*`.
- **How:** `merged::PullJudge` (`merged/promotion.rs`), the worktree's judgment without its
  worktree: base a landing branch; else its merge commit in one; else a merged pull request
  from its base into a landing branch whose head its merge commit, or head, leads to. `gh` is
  asked once per integration branch for one read. A worktree's own merged test sends whether
  its work landed with its pull request, so a listing or a removal records it at once.
- **Shown:** a worktree's row says `PR #12 landed`, `PR #12 merged into develop, not landed`,
  or `PR #12 merged` until judged; `*pulls*` the same, with `checked N min ago` for one not
  landed. Once landed, a pull request stays landed.
- **Shared:** `plain_branch` moved to `git::path`, as the record, the status read, the review
  of a pull request and the configuration check a branch's name by one rule.

### Step 3, as built (2026-12-11)

- **The record:** a space's line in `spaces` gains `"permanent":true`, written only when set,
  as `made_by` is. A build before this one leaves it out of its next write: a downgrade loses
  the mark, and the person sets it again. A mark that is not a boolean makes the line no space.
- **The command:** `space-toggle-permanent` (`Person`, the space menu's `P`) marks the open
  space in front, or unmarks it, and says which. It reaches the host as
  `SpaceRequest::TogglePermanent`, a new variant of oso-core's request.
- **`*Spaces*`:** the open permanent spaces come first, each row saying `(permanent)`. Each
  space is already a section of the tree, with its own heading row, so no heading is added
  above them. Which space shows a repository's worktrees is still chosen in the record's
  order.
- **Closing:** an agent's `space_close` is refused for a permanent space at the call, again
  after the registry's look, and again before a close that waited for the caller's turn
  archives: the person may mark it meanwhile. The person's `space-close`, and `A` on its row,
  ask `Space NAME is permanent: close it anyway? (y or n)` through the space questions; `y`
  closes it as before, and a later question drops the one asked. `space_finish` comes in step 6
  and refuses it there.

### Step 4a, as built (2026-12-12)

- **An archive closes buffers:** each archive notes the session; after each event, before the
  terminals' and the native sessions' syncs, an archived session that no longer runs has its
  terminal or transcript killed, which takes a native session's other buffers with it, as a
  person's `C-x k` does. Kept while its terminal, transcript, composer or answer is in the
  selected window. Kept while a terminal's input box holds text or is scrolled back, or a
  native composer or answer holds text; such a draft is read again only after the person went
  to the session and left it, as reading a screen costs. A stopped TUI's screen that draws no
  input box holds no draft. The person's `A` on a running session leaves it running, as
  before; its buffers close once it ended (choice B).
- **Closing a space** archives its sessions that it stops and those stopped already, pinned
  ones too.
- **`[sessions] archive_closes_buffers = false`** keeps every buffer, as before (Q6 (a)).

### Step 4b, as built (2026-12-12)

- **`sessions-tidy`** (`Person`, the agents menu's `T`, `C-c a T`) reaches the host as
  `SessionRequest::Tidy { days }`, a new variant of oso-core's request. `days` is a numeric
  prefix argument's number, a negative one refused; without one, the host takes 7.
- **What it lists** (`sessions::tidy::offered`): sessions not archived, not pinned and not
  running, that are stopped or failed in a closed space, or stopped and untouched for the
  days; a failed one in an open space is the person's to look at.
- **The plan** is `*sessions tidy*`, an internal buffer withheld from the agent channel, one
  row each: name, why, directory. The question, `Archive N sessions and close their buffers?`,
  is asked through the space questions; `y` archives each one listed that is still not
  archived, pinned or running, and the plan goes. Their buffers close as step 4a's archive
  does. Unmarking rows one by one waits for the finish's plan (step 5).

### Step 4c, as built (2026-12-12)

- **A start's name** is unlike that of every session not archived, wherever it runs, and of
  every session in its directory, archived too, as before; held names count, wherever they
  are held. A rename already checked every session.
- **`name@space`** (`identity::qualified`, `split_qualified`): the space's slug after the last
  `@`, as a cleaned name holds none. `find_named` looks a name up whole first, so a name kept
  from before cleaning still finds its session, then as `name@space`. A plain name that
  several sessions share is refused, saying to give the id or `name@space`.
- **Shown:** the session switch gives two rows that still read alike after their names as
  `name@space`, before their buffers' names. A session buffer made while another session oso
  keeps has its name is called `*claude: name@space*`; a live buffer is never renamed (choice
  C). `*Spaces*`' `Archived` rows already say each session's place, and are left as they are.
  Questions and echoes keep the plain name.
- **Tools:** the `session` argument of `session_state`, `session_answer`, `session_resume`,
  `session_archive` and `session_rename` takes `name@space`; `session_list` already gives
  each session's `space`. A native session's SendMessage name stays Claude Code's (choice D).

### Step 5a, as built (2026-12-12)

- **`space-finish`** (`Person`, the space menu's `f`, `C-c a S f`) reaches the host as
  `SpaceRequest::Finish(None)`, the space in front; the plan's keys as `FinishGo` (`x`, `y`)
  and `FinishRefresh` (`g`); `q` is `quit-window`. `*finish: SPACE*` is an internal buffer of
  a new mode, `Mode::SpaceFinish`, as keymaps are chosen by mode alone; it is withheld from the
  agent channel. A permanent space is refused, naming `sessions-tidy`.
- **The plan** is read by a listing of each of the space's repositories (`Jobs::list_for_finish`:
  the person's fetch bound, `Due::Person`, a stop of its own, no `gh` list of open pull
  requests), kept to the worktrees the space's record holds, and judged by
  `sessions::spaces::finish`: `x` when every check of a removal holds and nothing is on this
  machine only, else kept with the first reason. "Not landed" and "commits on no remote" are
  marked markable, for step 5b. A worktree landed by its pull request is not kept for commits on
  no remote: a squash merge leaves the branch's commits on no remote-tracking branch, but the
  pull request keeps them on the host. A repository not trusted leaves its worktrees kept,
  saying so.
- **Busy sessions, the author's answer to Q-b:** a busy session of the space is named in the
  plan and in the question (`Finish space "NAME": stop busy sessions "A" (working), remove 1
  worktree, archive 5 sessions, close 9 buffers, close the space?`), and the person's `y` stops
  it with the settled ones, through the stop every close uses; it keeps no worktree. A busy
  session that holds the person's draft, or one that runs a background shell, is never stopped:
  the plan lists it as kept running, the question says why, its worktree is kept, and the space
  stays open. A session that turned busy after the plan was read stops nothing: `g` reads it
  again.
- **What `y` does:** the sessions are stopped and archived (step 4a closes their buffers); once
  they ended, or after 10 seconds, each `x` worktree is removed by the job every removal uses,
  agreeing to the count of ignored names the plan showed and to no unmerged branch, so a row
  that changed is kept and said; then the space is closed through `archive_space`, its browser
  pages with it. The plan's buffer then says what was done and what was kept.
- **Waits for step 5b:** `m` on a row (Q-c (a): it also turns a default `x` row to kept), `F` on
  a space's row of `*Spaces*`, and a closed space's `N worktrees kept`.

### Step 5b, as built (2026-12-12)

- **`m`** in the plan (`space-finish-mark`, `SpaceRequest::FinishMark { line }`) turns the
  worktree on its line: a row marked `x` is kept, and a row kept only as its branch has not
  landed or holds commits on no remote, or as its repository has no remote, is removed. That is
  the author's answer to Q-c, (a): `m` also turns a default `x` row to kept. A draft, unsaved
  buffers, uncommitted files, a busy session of another space or a background shell keep a row
  whatever is marked. The plan says `marked by you` and `unmarked by you`, and the question
  `remove N worktrees (M marked by you)`; `g` reads the plan again keeping the marks, each
  judged again.
- **A marked row whose branch has not landed** is removed with the person's agreement to its
  branch, as a removal's question gives it (ADR 0220): the job refuses a branch whose tip moved
  since, and the clear refuses a session ready for review the plan did not know.
- **`F` on a space's row** of `*Spaces*` (`sessions-finish`, `RowAction::Finish`) shows its
  plan, as the space menu's `f` does for the space in front; `?` names it.
- **A closed space's row** in `Archived spaces` says how many worktrees its record still holds,
  `2 worktrees kept`, before its title: those its finish or its close kept.

### Step 6a, as built (2026-12-12)

- **`space_status`** gives `pull_requests`: the space's recorded pull requests, as `*pulls*`
  orders them, each with `repo`, `number`, `branch`, `state` (`open`, a draft too, `merged` or
  `closed`), `base`, `landed` (`null` while a merged one is not judged yet) and
  `added_by_hand`; never a title, anyone's words (Q6-4 (a)).
- **`space_pull_add { repo, number }`** (`Change`, `Asks::No`) is the space's current
  orchestrator's only (Q6-1 (a)): `repo` names a trusted repository of its space as
  `space_status` does. It runs one `gh pr view` on the worktree jobs, as the tree's reads do,
  and adds the answer to the record, or says it was there already; a fork's head, another
  space's pull request, or a space that keeps 64 open ones refuses it. Past the calls' own
  rate, a session adds at most 10 an hour (`AddRate`, memory only).
- **`+` in `*pulls*`** (`space-pull-add`, `SpaceRequest::PullAdd`) reads `NUMBER`, or
  `REPO#NUMBER` where the space has more than one repository, and adds it the same way; `D`
  (`space-pull-remove`, `PullAct::Forget`) forgets the one at point. A pull request added by hand
  has its repository's root as its worktree, so no row of `*Spaces*` shows it, and `*pulls*`
  says `added by hand`; a worktree's branch that later finds it takes it as found.
- **The record** marks one added by hand with `"added": "hand"` and no new version (Q6-3 (a)):
  a build before it ignores the key, shows the pull request as found in its repository's root,
  and drops only the mark when it writes the file.

### Step 6b, as built (2026-12-12)

- **`space_finish { space }`** (`Change`, `Asks::Each`, destructive) is any hosted session's,
  for an open space by the name the person sees or its slug, as `space_close`. The plan is the
  request (Q6-2 (B)). `space-finish`'s plan is read and shown, the echo area naming the agent;
  the person may mark it with `m`, and `x` or `y` asks the one question, `Agent "NAME" asks:
  Finish space …`.
- **Refused:**
  - by the person: `n` to the question, `q`, killing the plan, or any other buffer shown in its
    place, which leaves no window showing it. The plan stays the person's, as their own
    `space-finish` would leave it.
  - by oso: a permanent space; a finish under way, asked, or waiting for another agent; a person
    busy at a prompt or keys; and the calls' own rate. While the call waits, no other agent's
    question opens.
- **The reply:**
  - for another space, it comes once the finish is done: each worktree removed or kept with why,
    the worktrees a removal's own checks kept, the sessions archived and stopped, whether the
    space closed, and the plan's last words.
  - for the caller's own space, it comes at the person's `y` and says what will be done. The
    finish then waits for the caller's turn: oso sees it at work, then settled, or stopped. The
    run then goes as the person's `y` does, its plan read again. After 10 minutes of waiting the
    plan is the person's again, and `x` finishes it.
- **A connection that goes** drops the call; the plan stays the person's.
- **Two details, reviewed by the orchestrator session:**
  - showing another buffer in the plan's place counts as `q`, so that `q` (`quit-window`) is
    caught with no new request;
  - after 10 minutes waiting for its caller's turn, a finish goes back to the person, who still
    decides, rather than being dropped.
- **What changed before the run is kept and named**, in the person's path and the agent's alike.
  At the `y`, or once the caller's turn ended, the plan is read again. A worktree the person
  agreed to remove that this plan keeps is kept: the plan's last text names it, `it changed
  since the plan: WHY`, and so does the agent's reply under `kept_at_removal`.

### Step 7a, as built (2026-12-12)

- **The record** keeps the issue in the field it already had, `issue`, at most 200 bytes:
  `HOST/OWNER/REPO#N`, `#N` or `OWNER/REPO#N` as typed, a tracker's key, or empty. No version
  bump: an older build reads and writes it as it did.
- **Its forms** (`sessions/spaces/issue.rs`): `https://HOST/OWNER/REPO/issues/N` or `/pull/N`
  become `HOST/OWNER/REPO#N`; any other text is cleaned as a description is and kept as typed.
  The address is built only for `github.com` or the host `GH_HOST` names, when `o` or `y` asks
  for it (Q7-1); a record written under another `GH_HOST` has none.
- **`#N`** is kept as typed, then read against the repository on GitHub that the space's first
  member's remotes name: `git` on the worktree jobs' pool, only for a trusted project of it,
  nothing fetched. With none it stays as typed (Q7-2). `OWNER/REPO#N` takes that remote's host,
  else `github.com`.
- **Setting it:**
  - `space-new` asks `Issue (RET for none):` after the description, through
    `space-issue-to`'s prompt;
  - `space-set-issue` (`Person`, the space menu's `I`) opens that prompt holding the issue now;
  - an agent's `space_new` takes `issue`, shown in the question's name and its `?`.
  - Two `SpaceRequest` variants carry it: `AskIssue` and `Issue(String)`.
- **Names:**
  - a number starts the slug (`12-fix-login`) and ends the display name (`Fix login #12`),
    after `claude`'s names too;
  - a later issue changes only the display name's `#N`, and only where it still ends with the
    old one's, or there was none (Q7-3). oso keeps no mark of a rename: a display name that no
    longer ends with the old `#N` is what tells that the person renamed the space.
- **Shown:** `*Spaces*` names an issue on the space's row where its name does not end with its
  `#N`; `o` and `y` on the row open it in the browser area or copy it; `space_status` gives
  `issue`.
- **e2e:** the shared `answer` helper of the e2e flows answers `space-new`'s issue question with
  `RET` after the description, so the flows that make a space go on as before.

### Step 7b, as built (2026-12-12)

- **Two places where the plan did not fit oso**, and the author's answers:
  - (1a) a question takes no `RET`, so the duplicate's question is `y` or `n`: `Space "X"
    already has this issue (open): y makes another, n enters it`. `y` is `space-confirm`, which
    makes the space; `n` runs `space-enter-duplicate` (`SpaceRequest::EnterDuplicate`), which
    enters it, reopening a closed one first (Q7-4); `C-g` does nothing. A question whose `n`
    runs a command is guarded (ADR 0191, E5): the author extended its callers on 2026-12-12 to
    `app/sessions/spaces/duplicate.rs`, which asks it once.
  - (2a) ADR 0151's move is a session's from outside oso, and oso has no move of a worktree
    between spaces. So 7b marks such a worktree, `branch of space X?`, and `M` comes with the
    merging step (section 8's last item, Q8).
- **A duplicate** (`sessions/spaces/duplicates.rs`) is a space oso keeps, open or closed, with
  the same issue, compared as kept with `OWNER/REPO#N` read as on `github.com`; or an open space
  whose slug differs only by a `-N` from `2`. The slug compared is the one oso's fallback names
  give, the issue's number first: `claude`'s names come later.
- **The person's `space-new`** asks once the repository is known; the space is made only at `y`.
- **An agent's `space_new`** is refused, naming the space and its state, with `use it, or ask
  the person with duplicate: true`. With `duplicate: true` the person is always asked, whatever
  ADR 0135's setting, and the question adds `; a duplicate of space "X" (open)` (Q7-6).
- **`*Spaces*`** marks a space's row `⧉ also in NAME`, the first other space sharing its issue,
  and a linked worktree's row `branch of space NAME?` where its branch starts with another open
  space's slug and `/`.

### Step 8a, as built (2026-12-12)

- **`space-delete`** (`Person`; by completion over the closed spaces, or `D` on a closed
  space's row of `*Spaces*`, `sessions-delete`, `RowAction::Delete`) reaches the host as
  `SpaceRequest::Delete(NAME)`. `*delete: spaces*` is an internal buffer of a new mode,
  `Mode::SpaceDelete`, withheld from the agent channel, the one shape for one space and for
  `spaces-delete-closed` (8b), the author's Q8-1 (a). `x` or `y` there is `space-delete-go`
  (`SpaceRequest::DeleteGo`), which asks once through `space-confirm`; `q` leaves. There is no
  marking and no tool.
- **Refused** for an open space, one whose record holds a worktree, and one with a session not
  archived, still running, or whose buffer is still open; checked again at `y`.
- **The plan** is read on a thread apart (`SpaceJob::LookAside`): the space's issue, "closed N
  days ago" from the record's `changed` (Q8-5 (a)), whether `handoff.md` is a file in its
  directory, its instructions' line count, and where its directory goes, or why it is kept.
- **The move** (`SpaceJob::MoveAside`, `sessions/spaces/delete/disk.rs`): the directory is
  checked as a start checks it (`dir::movable`, the first half of `dir::check`: the one oso
  made, by its identity, private, under a root others cannot change), then moved by one rename
  that follows no link and replaces nothing (`Directory::rename_to`, `replace` false) into
  `.deleted` beside it (Q8-2 (a)), made `0700` by `PrivateDir`, as `SLUG-YYYYMMDD`, then `-2`
  and on where the name is taken. A directory already gone is only forgotten; any other
  refusal keeps the space, said on its row.
- **The instructions** (Q8-4 (b)): after the rename, copied whole into a new `instructions.md`,
  `0600`, never over a file; only then is oso's file removed. A copy that fails keeps the file,
  and the plan says so. A file over 1 MiB is not copied.
- **What is forgotten** once the move is done: the space (`Spaces::delete`), its pull requests
  (`SpacePulls::forget_space`) and its sessions' records (`forget_started_session`). The ids
  stay known, so the next writes drop their lines; the pull requests' write now keeps only the
  spaces this instance never knew, deleted ones included.
- **Tombstones** (Q8-3 (a), `sessions/spaces/deleted.rs`): the `spaces` record keeps a line
  `{"deleted": ID, "slug": SLUG, "on": MS}` for each deleted space, at most 128, the newest
  first, after the spaces as room is left. A new space's slug skips them (`slug_taken`), and no
  space with a deleted id is read or written, so another instance's write does not bring it
  back. A build before 8a leaves those lines out, logging how many, and its next write drops
  them: a slug may then be given again.
- **The API** changed from the plan in one line: `SpaceRequest::Delete` takes the name, not an
  `Option`, as a row's `D` goes through `RowAction::Delete`.

### Step 8b, as built (2026-12-12)

- **`spaces-delete-closed`** (`Person`, no key, no tool) reaches the host as
  `SpaceRequest::DeleteClosed(DAYS)`: the plan of deleting every closed space whose record last
  changed 30 days ago or more, or the prefix argument's days, `C-u 0` for every closed one.
  Permanent spaces are never in it. It is `*delete: spaces*` again, one row a space: a space
  refused (a worktree, a session not archived) is listed as kept with why, and not read. `x`
  or `y` asks once, `Delete N closed spaces? Their directories move to .deleted beside them`,
  and each space is then moved and forgotten as 8a's one is; the echo area says how many.
- With none old enough, it says so and shows no plan.

### The duplicate's mark, as a tag (2026-12-12)

- `*Spaces*` marks a space that shares its issue with another as `⧉ NAME`, not `⧉ also in
  NAME`, in a quiet tag of its own after the name, as a worktree's row has its branch. The name
  and the tag are each cut on their own, so a narrow pane never cuts the mark out of a row's
  middle; with less than 6 cells left after the name, the tag is left out.

### A slug from the repository's name is no duplicate (2026-12-16)

The author's choice, after a `space-new` with a description only in Japanese was asked about
the open space `oso`, a name the author never gave.

- **The slug rule:** the slug is compared only when the description's own ASCII words make it
  (for an agent's `space_new`, its `name`, else its description). With none, ADR 0159's
  fallback takes the repository's name, which says nothing of the work, so only the issue is
  compared (`Spaces::duplicate_of_new`, `stored::slug_from_words`).
- **The words:** the person's question for a slug is now `Space "X" (open) differs from the
  new one's name only by a -N: y makes another, n enters it`, and an agent's refusal `an open
  space "X" differs from the new one's name only by a -N: use it, or ask the person with
  duplicate: true`. The issue's question and refusal are as before.

### Step 9, `M`: moving a worktree to another space (2026-12-12)

The author's answers: Q-M1 (a), Q-M2 (a), Q-M3 (a), below.

- **`M`** on a linked worktree's row of `*Spaces*` (`sessions-move`, `RowAction::Move`,
  `Person`, no tool) opens `Move worktree to space:` (`worktree-move-to`), completing over the
  open spaces; the space its branch names (`branch of space X?`) is in the prompt already. The
  answer reaches the host as `SpaceRequest::MoveWorktree(NAME)`.
- **What moves, in one step on the UI thread:** the worktree is held in that space and in no
  other; every hosted session whose directory is in it, archived ones too, is recorded in that
  space; and every pull request found in it is given to that space, `MAX_PER_SPACE` holding
  as before. Nothing on disk moves: a linked worktree lives in its repository. The echo area
  says what went: `Worktree tax moved to space Billing, with 1 session and 1 pull request`.
  `M` from there moves it back.
- **A moved session's parent:** a link to the old space's orchestrator, or an earlier one, is
  dropped, so that the old orchestrator no longer reaches it as its child. A worker's own
  children keep theirs. A resume never puts a session back in its parent's space (that is
  only done for a session new to the table); the directories a worker also read are left out
  of its resume, as they are its old orchestrator's, and the resume says so.
- **Refused:** off a linked worktree's row (`M moves a worktree: on a linked worktree's row`);
  while a hosted session in it runs, as it was given the old space's directories and
  orchestrator (`stop it first`; resumed after the move, it reads the new space's); while a
  finish of its space is open; into its own space, a closed one, or one holding
  `MAX_WORKTREES`.
- **Q-M1 (a), a space that lacks the worktree's repository:** one question, `Space Billing
  doesn't have repo web: add it and move worktree tax?`, then the repository is added as a
  member, as the old space keeps it. Refused when the space holds `MAX_MEMBERS`, or the
  repository is not trusted.
- **Q-M2 (a):** this step is here, and section 8's `M` points to it.
- **The worktree's mark, as a tag** (the author's (a), 2026-12-12): `space X?`, not `branch
  of space X?`, in a quiet tag of its own right after the worktree's name, before its branch
  and pull request. Each is cut on its own: the mark keeps its room, and the branch is cut or
  left out first, as the duplicate's `⧉ NAME` tag is. The *Spaces* legend says what it means.
- **Q-M3 (a):** no agent is told: the person moved it, and an orchestrator reads its space
  again when asked. Agents see the result in `worktree_list`, `session_list` and
  `space_status`.

## Questions for the author

Each has a recommendation, marked first.

### The author's choices

On 2026-12-11, through the orchestrator session: Q1 (a), Q2 (a), Q3 (a), Q4 (a), Q5 (a), Q6 (a),
Q7 (a), Q8 (a).

- **Q1. The record's version.** (a) Bump `space-pulls`' version so an older build keeps unknown
  states (recommended); (b) map `landed` to `merged` for old builds.
- **Q2. Fetching.** (a) oso fetches the landing and base branches, bounded as in section 1
  (recommended); (b) no fetch: landed judged from `gh` alone (cases 1 and 3; misses a merge
  promotion of a branch never fetched); (c) no fetch: the person fetches.
- **Q3. `space_status` gives the pull requests.** (a) Yes, with `landed` (recommended: it is the
  orchestrator's manual check); (b) only `worktree_list`'s `landed`.
- **Q4. `space_pull_add` as a tool.** (a) Yes, own space, no question (recommended); (b) the
  person's command only.
- **Q5. `space_finish` asks.** (a) Always one question (recommended); (b) no question when the
  plan marks every row and keeps none.
- **Q6. An archive closes buffers.** (a) Yes, with the setting to keep (recommended); (b) only a
  finish and `sessions-tidy` close them.
- **Q7. A deleted space's directory.** (a) Moved to `<root>/.deleted/` (recommended); (b)
  deleted, as dired's `D`; (c) left where it is, only the record forgotten.
- **Q8. Merging spaces.** (a) Not now: the duplicate warning and marks first (recommended);
  (b) build `space-merge-into` with step 7.

On 2026-12-12, for step 8, through the orchestrator session: Q8-1 (a), Q8-3 (a), Q8-4 (b); Q8-2
(a), Q8-5 (a) and Q8-6 (a) were the orchestrator's calls.

- **Q8-1. The plan's shape.** (a) `*delete: spaces*` for one space and for the bulk alike
  (recommended); (b) a question alone for one space.
- **Q8-2. Where `.deleted` is.** (a) Beside the directory, so one rename on one file system
  even after `[spaces] root` changed (recommended); (b) under the root in force.
- **Q8-3. A deleted space's slug.** A new space of the same name would take the same path, and
  Claude Code keys memory and transcripts by it. (a) Tombstones in the record, which also stop
  another instance's write bringing the space back (recommended); (b) skip only the names in
  `.deleted`; (c) accept it.
- **Q8-4. The instructions.** (a) Removed with the record; (b) copied into the moved directory
  as `instructions.md`, then removed.
- **Q8-5. "Closed 30 days".** (a) From the record's `changed` (recommended); (b) a new `closed`
  field.
- **Q8-6. The split.** (a) 8a the deletion of one space, 8b `spaces-delete-closed`
  (recommended); (b) one.

On 2026-12-12, for step 6, through the orchestrator session: Q6-1 (a), Q6-2 (B), Q6-4 (a); Q6-3
(a) was the orchestrator's call.

- **Q6-1. Who calls `space_pull_add`.** (a) The space's current orchestrator only
  (recommended); (b) any session of the space.
- **Q6-2. How `space_finish` asks.** oso's question takes no key but its answers, so the person
  cannot mark the plan while an agent's question waits. (B) The plan is the request: the call
  shows `*finish: SPACE*`, where `m` marks and `x` or `y` asks the one question, named as the
  agent's; `n`, `q` or killing the buffer refuses it (recommended); (A) the question first, its
  `?` showing the plan, with no marking.
- **Q6-3. Marking one added by hand in the record.** (a) A new key with no new version
  (recommended); (b) `space-pulls-3`.
- **Q6-4. Titles in `space_status`.** (a) None (recommended); (b) given, marked as anyone's
  words.

On 2026-12-12, for step 7, through the orchestrator session: Q7-1 (a), Q7-4 (a), Q7-6 (a); Q7-2
(a), Q7-3 (a) and Q7-5 (a) were the orchestrator's calls.

- **Q7-1. Which hosts become an address.** (a) Only `github.com` and the host `GH_HOST` names;
  any other host is kept as text, so an agent cannot make `o` open a site it picked
  (recommended); (b) any host.
- **Q7-2. `#N` with no GitHub remote.** (a) Kept as typed, with no address (recommended); (b)
  refused.
- **Q7-3. An issue set later.** (a) Only the display name's `#N` changes, and only where the
  space was not renamed; the slug stays (recommended); (b) the names never change.
- **Q7-4. `RET` on a closed duplicate.** (a) Reopens it and enters it, as `space-reopen` does
  (recommended); (b) only an open one is entered.
- **Q7-5. The split.** (a) Two pull requests: 7a the issue, its forms, `o` and the names; 7b
  the duplicates and marks (recommended); (b) one.
- **Q7-6. An agent's issue held by a closed space.** (a) Refused as an open one is, naming it as
  closed; `duplicate: true` asks the person (recommended); (b) allowed.

## Changes to accepted ADRs

Each passage stays as written; what holds now follows it.

- [ADR 0121](0121-agent-sessions-and-spaces.md), step 4, check 5, "an ancestor of
  `refs/remotes/<remote>/{main,master,develop}` or of the remote's `HEAD`": the main lines stay
  for "merged"; a removal with no question needs "landed", in a landing branch (section 1).
  "Nothing polls and nothing fetches": oso fetches as section 1 bounds it.
- [ADR 0220](0220-removing-an-unmerged-worktree-asks-the-person.md): a branch merged but not
  landed asks too, in section 1's words. "`worktree-cleanup`" keeps no bulk question; a
  finish's plan marks rows one by one (section 9).
- [ADR 0243](0243-a-spaces-pull-requests.md): the record gains `landed`, the base, the merge
  commit and pull requests added by hand; `space_status` gives them (its Q7 reversed, by Q3 (a)).
- [ADR 0136](0136-issue-spaces.md), "A space (Q2, Q9)": the issue reference is set and
  canonical; a space may be permanent; "oso deletes no space directory": a delete moves it
  aside (Q7 (a)). "Lifetime (Q9)": a close archives stopped sessions too.
- [ADR 0159](0159-space-new-starts-the-orchestrator-and-display-names.md) and
  [ADR 0265](0265-agents-make-spaces.md): a slug starts with the issue's number; a duplicate
  asks the person, or refuses an agent.
- [ADR 0179](0179-agents-archive-sessions.md): an archive closes the session's buffers
  (Q6 (a)).
- [ADR 0219](0219-agents-close-spaces.md): `space_close` refuses a permanent space.

## Consequences

- Removal without a question waits for production, so the orchestrator no longer re-checks by
  hand; work merged into an integration branch asks first.
- One plan and one `y` end a space, and nothing on a kept row is lost: drafts, unsaved
  buffers, uncommitted files and unpushed commits keep their worktree or buffer.
- oso makes network requests through `git fetch` of its own accord, bounded and only in trusted
  repositories; a person offline sees how old the judgment is.
- Buffers go with archived sessions, so a long day ends with the buffers of live work only;
  the terminal scrollback of an archived session is gone (its conversation is not).
- Closed spaces can be deleted; their directories are kept aside until the person empties them.
- On Linux a space's directory deleted and made again at its path within one clock tick can
  take its old inode and birth time, so the new one is moved aside in its place
  ([ADR 0285](0285-a-directorys-birth-time-on-linux.md)).

## Alternatives considered

- **Treat `develop` as landed, as now, and let the person configure exceptions:** keeps the
  problem by default for every integration-branch workflow.
- **Landed from `gh` alone:** no fetch, but a merge promotion of an integration branch is
  invisible to `gh pr list --head`; ancestry after a fetch sees it.
- **`space-finish` as a sequence of today's questions:** the problem the author named.
- **A single bulk question with no plan:** ADR 0220 rejected it, as one `y` would hide which
  branches and sessions go.
- **Delete closed spaces' directories outright:** `handoff.md` holds the issue's history; a
  move keeps it recoverable at no cost.
- **Unique session names by space prefix always (`space/name`):** long names in the narrow
  pane; qualifying only shared names keeps the common case short.

## `M` and sessions in no space, as amended

Amended on 2026-12-31, the author's choice of that day. A session can be in no space
([ADR 0194](0194-spaces-on-and-off.md), "Sessions started while spaces are off, as amended"), so `M`
of step 9 moves sessions in and out, one at a time; there is no command that moves many.

- **`no space` is a choice of `M`'s prompt.** On a linked worktree's row it takes the worktree out of
  its space, its sessions with it, under step 9's refusals; no space holds it then. Its pull requests
  stay with the space whose work they were. A worktree with no session is refused, as nothing would
  show it.
- **On a session's own row `M` moves that session** (`session-move-to`, `Person`, no tool), read in
  `Move session to space:`. The usual answer is in the prompt already: for a session in a space
  `no space`; for one in none the space ADR 0136's rule would give, or `new space`, one of its folder,
  where the rule finds none.
- **In:** the space must have the session's repository or folder, else it could not show it. One it
  lacks is asked about once, then added, with step 9's limits and only if trusted. A linked worktree
  is then held by that space; where another space holds it, `M` on the worktree's row moves both.
  The session may run meanwhile, as no space gave it anything.
- **Out is refused** for a space's orchestrator, for a session in a space's own directory, where
  nothing else may run, for a running session that a space's orchestrator started or that reads
  directories of the space (`stop it first`), and while the space's finish is open.
- **A link to an orchestrator of the space left** is dropped, as step 9 does, and no agent is told.

### Changes to accepted ADRs

- This ADR, step 9, "Refused: off a linked worktree's row": and off a session's own row.
- [ADR 0140](0140-a-spaces-pane-with-sections-and-guides.md), the keys of a row a worktree shares with
  its session: `M` still moves the worktree there, now also to no space.
