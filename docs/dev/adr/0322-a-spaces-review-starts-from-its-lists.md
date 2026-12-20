# 0322. A space's review starts from its lists

- Status: Accepted (the author, 2026-12-18, through the space's orchestrator); "`p` reads as it
  opens, as amended" (2026-12-20)
- Date: 2026-12-18

## Context

In a space whose orchestrator is recorded, `C-c a v` with no review left or saved, or
`C-u C-c a v`, starts a review in steps (ADR 0163): the repository, by completion over the
space's trusted members when it has two or more; then `review-start`'s menu, `p` a pull request,
`w` a worktree, `.` this checkout.

- `p` reads a number in the prompt the review menu's `p` uses, with that prompt's history. It
  lists nothing, and its history holds numbers typed in any repository and space, so what it
  offers is not the space's work.
- The space already keeps its pull requests (ADR 0243): those whose head branch is a branch of
  a worktree it holds, with their state, kept past the worktree's removal, and those added by
  hand (ADR 0275). Nothing in a review's start reads that record.
- Once `p` and `w` list rows labelled with their repository, the repository step only asks what
  the row picked says.

The author asked that `p` pick from the space's pull requests, each labelled with its
repository, and that the repository step go, the pick deciding the repository, for `w` and `.`
as well.

## Decision

### The start

- **No repository step.** `C-c a v` (with no review left or saved) and `C-u C-c a v`, in a space
  whose orchestrator is recorded and which has a trusted repository, open `review-start`'s menu
  at once. Its line names the space, and the repository when it has one trusted repository.
- **A space with no trusted repository** opens the review menu as before.
- **Only trusted repositories are listed,** as the repository step listed them. A repository is
  named by its member name in the space, the name the repository step completed over: unique in
  the space, and short. Its `HOST/OWNER/NAME` would read the same for two clones of one
  repository.

### `p`: the space's pull requests

- **A new command, `review-space-pull-request`** (`Person`), is `review-start`'s `p`. It reads
  one of the list `review-space-pulls`, by completion, in a prompt that says `Review pull request
  (a row, or #N):`, kept in a history of its own. The review
  menu's `p` stays `review-pull-request`, a number in a prompt, as before.
- **The rows** are the space's record (ADR 0243) for its trusted repositories, as `*pulls:
  SPACE*` keeps it:
  - Its text is `NAME #N`, the repository's member name and the number.
  - Its annotation gives the state as `*pulls: SPACE*` words it (`open`, `merged`, `landed`,
    `closed`), the head branch and the title, escaped and cut as there.
  - The open ones come first, then the others, each newest first, across the repositories.
  - A pull request added by hand (ADR 0275) is listed as any other.
- **The list is the record as it is when the menu opens.** Opening the menu runs no `gh` and
  starts no read; the record's own reads keep it fresh (ADR 0243, "When 1 and 2 run"). Since
  2026-12-20 `p`'s prompt starts the reads that are due; see "`p` reads as it opens, as amended".
- **Typed input is taken.** `N` or `#N` names pull request N of the default repository: the
  selected buffer's, else `space-use-repo`'s, else the only trusted one; with none of these it
  says "Which repository's #N? Pick a row, or type NAME #N". `NAME #N` names it in the trusted
  repository NAME.
- **The pick decides the repository:** its project is found as the repository step found it.
  Then ADR 0321's A applies, as for every open of a pull request's review: the head's worktree
  is looked for, and the review opens on it, else on the repository's main checkout, and the
  echo area says why.
- **A merged pull request whose worktree was removed** is listed, and its review opens on the
  main checkout with A's reason. Its commits are fetched as objects as before.
- **An open pull request whose worktree is gone** is listed too; it opens on the main checkout,
  with A's reason.
- **No rows:** the prompt opens with none listed, and its label already says a number may be
  typed.

### `w` and `.`

- **`w`** lists the worktrees of every trusted repository of the space: for each, the main
  checkout first, then those git listed under it for `*Spaces*`, and those the open spaces hold
  in it. A row's text is its path, as before; its annotation is the repository's member name.
  The pick decides the repository. `w` is unavailable only when the space has one trusted
  repository with only its main checkout, where `.` reviews it.
- **`.`** takes the selected buffer's project when it is trusted and one of `w`'s worktrees, of
  any of the space's repositories. Otherwise:
  - with one trusted repository, its main checkout, as before;
  - with several, `w`'s list opens, as the selected buffer is in none of them (from the
    orchestrator's terminal, for one).
- Either way the review menu opens for the worktree chosen, its target, as before.

### What stays

- A step is checked against what the host listed for the space in front that the start began
  in. An answer that comes once another space is in front is dropped, as before. So is a row
  whose repository is no longer a trusted one of it.
- The review menu's target, a found project's checks against the repository (ADR 0114), and the
  head's look and its stops (ADR 0163, as built) are unchanged.
- One repository at a time: a review is of one repository.

### Public items

- **`oso_core::editor::ReviewStart`**: `Repository(String)` goes, and
  `PullRequest(String)` comes, the row or the text typed in `p`'s prompt, which the host alone
  can check against its list. `Worktree(String)` and `Checkout` stay. For approval.
- **`oso_core::editor::Editor::front_space_label`**, public (it was the crate's own): what the
  modeline calls the space in front, which `review-start`'s line names.

The rest is in the tip crate: the commands and lists (`commands/review/start.rs`), the start
(`app/reviews/start.rs`), the menu's line and notes (`commands/review/menu.rs`) and the
record's rows (`sessions/spaces/pulls.rs`).

### Steps

- **PR 2** of ADR 0321 builds this with 0321's A.

## Changes to accepted ADRs

- **[ADR 0163](0163-reviews-in-a-space.md):**
  - "Starting a review in a space": step 1, the repository, goes. Step 2's menu opens at once.
    Step 3's "For `p`, the number, as `p` in the review menu reads it": the space's pull
    requests, labelled, or a number. "For `w`, the worktree by completion over the repository's
    worktrees": over the space's trusted repositories' worktrees, labelled.
  - "As built": `review-repository` and the list `review-repositories` go. "`p` is
    `review-pull-request` itself": `p` is `review-space-pull-request`. "its line names the
    repository": the space, and the repository when there is one. "which asks for the
    repository, or takes the one there is": which opens `review-start`. "The worktrees listed are
    the main checkout, those git listed under the repository …": of each trusted repository,
    labelled; and "With only the main checkout, `w` is unavailable": only with one trusted
    repository. "`.` takes the selected buffer's project when it is trusted and one of those
    worktrees, else the main checkout's": with several repositories, else `w`'s list.
  - "Changes to accepted ADRs", ADR 0160: "the host asks for the repository, and
    `review-start` opens once its project is found": `review-start` opens as the host takes the
    request, with no project to find first; the pick's project is found after it.
  - "Public items": `ReviewStart::Repository(String)` goes, and `ReviewStart::PullRequest(String)`
    comes.

## Consequences

- ADR 0243's record gains a reader, `review-start`'s `p`; nothing in how it is filled changes.
- From the orchestrator's terminal, the start is one menu and one list: `C-c a v p`, then the
  row. Neither the menu nor the list waits on `gh`.
- A pull request made since the record's last read is missing from the list until the next one
  (entering the pane, `*pulls*`, `g` in `*Spaces*`, a hosted session's `gh pr create`). Typing
  its number reaches it.
- A pull request of the main checkout's branch belongs to no space (ADR 0243, Q4), so it is not
  listed unless added by hand; typing its number reaches it.
- With several repositories, a typed bare number goes to the default repository, which may not
  be the one meant; the row, or `NAME #N`, says which.
- `.` from a buffer in none of the space's repositories asks which worktree, where it took the
  chosen repository's main checkout before.
- **Tests:** the rows (the space's alone, trusted repositories only, order, labels, escapes, a
  removed worktree's, a hand-added one); typed input (`N`, `#N`, `NAME #N`, an unknown name, no
  default); a row of a repository no longer trusted, or of another space; `w`'s rows across
  repositories and its availability; `.` with the selected buffer in a repository, in none with
  one repository, and in none with several; the menu's line.
- **End-to-end flows** (protected, `crates/oso/tests/e2e/`), with 0321's A in PR 2:
  - `review_start.rs`: `in_a_space_c_x_v_r_takes_its_repository_and_dot_reviews_this_checkout`
    (no repository step) and `in_a_space_p_opens_a_pull_request_on_the_worktree_its_head_is_checked_out_in`
    (`p` picks a recorded row; a typed number still opens).
  - `review_pr.rs`, as 0321 says, for the review menu's `p` and `r`.

## Alternatives considered

- **Keep the repository step and list that repository's pull requests:** each row would name
  the repository just chosen; the step asks what the row says.
- **`gh pr list` for the repository at each prompt** (ADR 0163, Q10 (b)): `gh` on every prompt,
  and the repository's pull requests, not the space's.
- **A key in the list for every pull request of the repository:** no such list exists without
  `gh`; a typed number already reaches any.
- **Label a row with `OWNER/NAME`:** longer, and two clones of one repository in a space would
  read the same.
- **Open pull requests only:** the author chose every state, the open ones first, so a merged
  one can be reviewed after its worktree is gone.

## `p` reads as it opens, as amended (2026-12-20)

`p` listed only what earlier reads had kept, so it was often empty. The author, 2026-12-20, asked
that it read the space's pull requests from GitHub as it opens, and say so meanwhile.

- **As `p`'s prompt opens,** the trusted repositories it lists are read as `C-c a p` reads them
  (ADR 0243, reads 1 and 2): each at most once a minute, only in a trusted project, never for an
  agent's doing. The menu itself still starts no read.
- **The rows kept show at once** and can be picked at once, as a typed number can. Nothing waits
  on `gh`.
- **While a read is on its way** the prompt says "Reading from GitHub…", also while the person
  types.
- **As an answer comes,** the open list takes the record's rows as they are now. What is typed
  stays. So does the row moved to, or the first row while nothing is typed, if it is still
  listed. With something typed and no row moved to, the best match is selected, as on any key.
- **A read that gave nothing** says why until the next key, in the words `*pulls: SPACE*` has:
  "Not read: gh took more than 10 s", with the repository's name when the space has several. It is
  said as the prompt opens too, when the last read failed less than a minute ago.
- **Not added:** the repository's other open pull requests, and more words for an empty list.
- **Public items:** none new. `Editor::give_rows` (ADR 0191) now also gives newer rows to a prompt
  that has some: it keeps what was selected and takes away what the prompt said. So the contest
  prompt's "Fetching JUDGE's contests…" goes as the contests come, not at the next key.
- **Alternatives:**
  - The menu starts the reads, a key earlier: `w` and `.` would run `gh` for nothing.
  - `RET` waits for the read, as in the contest prompt: the kept rows could not be picked at once.
- **Consequences, as amended:** "Neither the menu nor the list waits on `gh`" holds. "A pull
  request made since the record's last read is missing from the list until the next one": opening
  `p` is now such a read. Within a minute of the last one, typing the number still reaches it.
- **Tests:** what the prompt says, through typing, an answer and a failure; the selection kept
  over newer rows; and the flow `in_a_space_p_reads_its_pull_requests_as_it_opens`.
