# 0321. A review's source is its root

- Status: Accepted (the author, 2026-12-18, through the space's orchestrator); "The head's worktree by
  its commit, as amended" (2026-12-20); "A tied worktree's file, as amended" (the author, 2026-12-21)
- Date: 2026-12-18

## Context

The author reviews a worker's change in a space: the orchestrator has an implementer change a
worktree, and the author opens a review of it. While reviewing, the source oso shows is
sometimes not the source under review: a file of the main checkout, on another branch, beside a
diff of the worktree. The author asked for this to be solved by how oso works, not by words to
agents.

A review reads its two sides from one root, the project it was opened on
([ADR 0122](0122-agent-review.md)): the old side's blobs, and the new side's blobs at a commit, the
index, or the root's work tree. The stream, the two panes and their whole files
([ADR 0201](0201-a-reviews-two-panes-show-whole-files.md)) all show that reading, so they always
agree with each other. What showed another version, from the code:

- **`RET` opens the root's file, whatever version the review shows.** In a review whose new side is
  a commit (a commit, a range, what changed since, and a pull request whose head is not checked
  out at the root), `RET` goes to "the checkout's file" (ADR 0122, step 3, Q4; ADR 0167, "The
  source": "Nothing asks git whether the checkout holds the commit"). The slot then shows an
  editable buffer of another version, and only the echo area says so.
- **A pull request's review opens on the project it was asked from.** Only review-start's `p`
  looks for the worktree the head is checked out in ([ADR 0163](0163-reviews-in-a-space.md)). The
  review menu's `p`, and `r` in a pull request's buffer or `*pull requests*`, open on the
  selected buffer's project, most often the main checkout. The review's thread then finds the
  head's worktree anyway, and `Q` and `C-c C-c` name it, while `RET` opens the main checkout's
  file.
- **Review-start's `p` falls back to the main checkout without a word** when no worktree is
  found: the head branch is checked out under another name, the worktree's `HEAD` does not hold
  the pushed head (an amend or a rebase not pushed yet), `gh` failed, or the worktree is not
  trusted.
- **The slot first shows what the selected window showed** ([ADR 0160](0160-the-review-layout.md),
  Q7), such as the main checkout's `src/foo.rs` beside a review of the worktree's. A slot put
  back from memory may show any file ([ADR 0184](0184-continue-a-review-where-it-was-left.md)).
  With one of the two open, the buffer is named `foo.rs` alone.

The author chose, on 2026-12-18 through the space's orchestrator, to make the source the review
shows the source under review by construction: B and C first, then A, below.

## Decision

A review's source is its root. A file oso opens for the review is a file of that root, and is
shown as the review's source only when it is the version under review; otherwise the version
under review shows, read-only.

### B: `RET` shows the version under review

- **Where the review's new side is the root's work tree** (session changes, uncommitted,
  unstaged, branch against base, and a pull request whose head is checked out at the root),
  `RET` is as before: the root's file is the new side, and the line is carried to its text now.
- **Elsewhere** (a commit, a range, what changed since, a pull request whose head is not checked
  out at the root, and the staged scope, whose new side is the index), `RET` compares the
  review's new side of the file with the root's file as the jump's carry already reads it (its
  open buffer's text, else the file read as a reading reads it, on the review's thread):
  - **The same text:** the root's file opens at the line, as before.
  - **Not the same, or no such file:** the new side shows read-only, as `M-RET` shows it
    (`*new: <path> · <scope>*`), at the line. The echo area says "Not this checkout's version:
    the one under review, read-only · o opens the checkout's file".
  - **Too large to compare** (past the carry's 8 MiB or 200,000 lines a side): the new side shows,
    as when not the same.
- **`o` (`review-visit-checkout`, `Person`)** opens the root's file at the line carried, as `RET`
  did before this ADR, whatever its version. The echo area says "The file as checked out now,
  not the version under review" when the review's new side is not the work tree. In a review of
  the work tree it is `RET`.
- **A file the review shows no text of** (too large or binary) in such a review opens nothing
  from `RET`: "No text of the version under review to show · o opens the checkout's file".
- `M-RET` and `C-u RET` are unchanged. Every check of `RET` stands for `o`: trust, secrets, a
  link or a second name, the latest jump only.

### C: the slot shows only the review's root

- **The slot's first buffer** (ADR 0160, Q7: what the selected window showed, else the buffer it
  showed last that is no review's) is never a file outside the review's root, and, in a review
  whose new side is not the root's work tree, never a file at all, as no file there is known to
  be the version under review. A buffer of no file (a session's terminal, `*Messages*`) is taken
  as before. With none, `*Messages*`.
- **Put back from memory** (ADR 0184): a file the slot showed outside the review's root is not
  put back, as from a saved file. The echo area says "The file the slot showed is outside the
  review's root, so it is not shown again", as it does for a saved file.
- What a jump, `o` or the person puts in the slot later is theirs: C chooses only what the slot
  shows unasked.

### A: a pull request's review opens on its head's worktree

- **Every person's open of a pull request's review** looks first for the worktree its head is
  checked out in (which one that is: "The head's worktree by its commit, as amended"), as
  review-start's `p` does (ADR 0163, `oso-review-head`): the review menu's `p`,
  `r` in a pull request's buffer and in `*pull requests*`, and review-start's `p` as before. Found
  and trusted, the review opens on that worktree's project, so its new side is that work tree and
  `RET` goes into it.
- **None found:** the review opens on the project it was asked from, as now, showing the head's
  commit, and the echo area says why, as far as the look knows: "#N's head is checked out in no
  worktree here", "the worktree of BRANCH does not hold #N's head", "#N is a fork's", "#N's
  worktree is not trusted", or "#N's worktree was not looked for: gh failed". B then holds: `RET`
  shows #N's version read-only wherever the checkout's file is another.
- **A look still running** is dropped by a newer open of a review, as a start's is. A look asked
  from review-start keeps its space checks; one asked elsewhere has none.
- **Reopening keeps the root:** `review-resume`, a continue (`C-c a v`) and a restart open a
  saved review on the root it was saved with, as now, so its comments not sent stay with it. B
  and C hold there. A review of the same pull request open on another root stays open beside the
  new one, as reviews are one per scope and project.

### Public items

- **`oso_core::editor::VisitTo::Checkout`**: the request `o` makes, the root's file whatever its
  version, beside `Source`, `Side` and `OldSide`. For approval.

The rest is in the tip crate: the comparison in the jump's carry (`review/jump.rs`, the review's
thread), the jump's choice (`app/reviews/visit.rs`), the slot's first buffer and its put-back
(`app/reviews/slot.rs`, `app/reviews/slot/laid.rs`), and the look before an open
(`app/reviews/start.rs`, its reasons from `review::pr::head_worktree`).

### Steps

1. **PR 1:** B and C.
2. **PR 2:** A.

## Changes to accepted ADRs

- **[ADR 0122](0122-agent-review.md):**
  - Step 3, "Read-only sides (Q4)": "`RET` in a review whose new side is a commit (…) goes to the
    checkout's file, and shows the new side only when the checkout has no such file". Now: it
    goes to the checkout's file only when that file's text is the new side; else it shows the new
    side read-only, and `o` opens the checkout's file (B). The staged scope compares too.
  - Step 3, "Other files": "in a review of commits the checkout's file" opens at its first line.
    Now: `RET` opens nothing there, and `o` opens it.
  - "Keys": `o` is `review-visit-checkout`.
  - Step 12b, "Opening": the review menu's `p` and `r` look for the head's worktree first and open
    on it, else say why (A).
- **[ADR 0160](0160-the-review-layout.md),** "The slot shows one thing at a time (Q7)", its first
  buffer: never a file outside the review's root, and no file in a review whose new side is not
  the root's work tree (C).
- **[ADR 0163](0163-reviews-in-a-space.md):**
  - "As built", "Only `review-start`'s `p` finds the head's worktree; the review menu's `p` opens
    as before": every person's open of a pull request finds it (A).
  - "Starting a review in a space", step 3, "else on the main checkout's, showing the head's
    tree": and the echo area says why (A).
- **[ADR 0167](0167-reviewing-a-pull-request-a-commit-at-a-time.md),** "A commit's review", "The
  source: `RET` goes to the file as checked out, as ADR 0122 says. Nothing asks git whether the
  checkout holds the commit.": `RET` shows the commit's version read-only unless the checkout's
  file is that version, which the jump compares by text, not by asking git; `o` goes to the file
  as checked out (B).
- **[ADR 0184](0184-continue-a-review-where-it-was-left.md),** "Only under the review's root, from
  a saved file": "A layout kept in memory, made by the person in this run, puts back any file it
  showed, after the same secret checks." Now: a layout kept in memory puts back only a file under
  the review's root, after the same secret checks (C).

## Consequences

- The slot never shows another checkout's file as a review's source unasked. Reviewing a commit
  or a pull request not checked out here, `RET` mostly shows a read-only side, whose name says
  `new:` and the scope; editing there needs `o`.
- A file whose work tree text differs from its blob by git's conversions (line endings, a clean
  or smudge filter) never compares the same, so its `RET` shows the read-only side in a review of
  a commit. `o` opens it.
- The comparison costs nothing new: the carry already reads both texts and diffs them on the
  review's thread, within its limits.
- A pull request opened from the main checkout runs `gh` twice, once for the look and once in the
  review, as review-start's `p` already does.
- A review of a pull request saved on the main checkout stays there when reopened; moving it,
  with its comments, to the head's worktree is left for later (open-questions).
- **Tests:** the comparison (same, changed, no file, too large, the staged scope); `o`; the slot's
  first buffer by root and scope; the put-back from memory outside the root; the look before the
  review menu's `p` and `r`, and the reasons said.
- **End-to-end flows** (protected, `crates/oso/tests/e2e/`):
  - PR 1: `review_commits.rs`'s `ret_in_a_commit_opens_the_file_now_else_its_side_and_m_ret_the_side`,
    whose `RET` on a commit's line with a changed `b.txt` in the checkout then shows the side and
    `o` opens the file; a new flow, or a step in it, for `o` and for the slot's first buffer in a
    review of a commit.
  - PR 2: `review_pr.rs`'s flow, whose `r` and menu `p` then look for the head's worktree first
    (one more `gh` run, and the echo area's reason), and `review_start.rs` for the fallback's
    words; a flow where the review menu's `p` opens on the head's worktree.

## Alternatives considered

- **Pin a review to a commit id, reading blobs only** (a snapshot of uncommitted work as a tree):
  the author dropped the head moving and edits during a review from this decision; the root rule
  covers what showed the wrong source.
- **Ask git whether the checkout holds the commit** (`merge-base --is-ancestor`): a checkout past
  the commit holds it but may have changed the file; comparing the file's text answers the
  question the person has.
- **Keep `RET` on the checkout's file and mark the slot "≠ review"**: the wrong version would
  still show first, and the mark is easy to miss.
- **Name the checkout in the slot's modeline:** a new status item in `oso-core`; with C, the slot
  shows no file of another root, so the name would say nothing new.
- **Move a review to its head's worktree once its thread finds one** (a root that changes while
  open): it would also fix reviews saved on the main checkout, but changes a review's identity
  (its saved file is named by root and scope) and its thread mid-life. Left for later.
- **`.` in a space start offering the worktrees when none is selected:** not chosen.

## The head's worktree by its commit, as amended (2026-12-20)

A worktree counted as the head's only if its branch had the name of the pull request's head branch.
Work pushed under another name, as `git push origin fix:fix-v2` does, was then found in no worktree
though its `HEAD` was the head commit: the review opened on the main checkout, and the language server
there knew nothing the pull request adds. The author, 2026-12-20, asked that the review open on the
worktree that holds the head.

**Which worktree it is**, the first of these that one fits. The main checkout counts as any other:

1. **By name**, as before: it is on the pull request's head branch, and its `HEAD` holds the head commit.
2. **By its branch, at the head:** its branch goes to the head branch, as its upstream or its push
   target, and was not cut from it; or the head commit was made on it, as its reflog says. Its `HEAD` is
   the head commit. This is how a space's pull request is tied to a worktree
   ([ADR 0243](0243-a-spaces-pull-requests.md), "Tied without the name, as amended").
3. **By its branch, past the head:** the same, and its `HEAD` holds the head commit, with commits not
   pushed yet.
4. **By its commit alone:** its `HEAD` is the head commit. Only where exactly one worktree's is, and that
   is not on the branch the pull request merges into. The echo area then says so: "Reviewing #N, checked
   out here by its commit alone, so the work tree shows".

- **Where several fit 2, or 3:** the root the review is asked on, if it is one of them; else the one whose
  branch goes to the head branch; else none.
- **A branch on the head branch's name that does not hold the head** gives way to one that fits 2 to 4.
  With none, "head is not in the worktree of its branch", also for a branch that goes to the head branch.
- **A head that is a main line,** as in a pull request of `develop` into `main`, is found by name only:
  every worktree just cut from it is at its commit. Main lines are `main`, `master`, `develop` and what
  the remote's `HEAD` names; the landing branches set in `config.toml` are not asked here.
- **A fork's** is found in no worktree, as before.
- **Where git cannot say** what the branches go to or made, 1 and 4 alone are asked.
- **One answer for all:** the look before an open, the review's own new side, where its comments and
  questions go, and where a pull request's checks and threads are sent from `*pr: #N*` (ADR 0127, step
  6b) use the same function, so a review opened on the worktree found shows that work tree.
- **A review saved on another root** still reopens there ("Reopening keeps the root"). Where its head is
  then in a worktree, the echo area names it and the key that opens the review there: "Reviewing #N, its
  head commit shows; p in the review menu opens it in TREE" (the author, 2026-12-20).
- **Alternatives:**
  - Any worktree whose `HEAD` holds the head commit: a branch stacked on the pull request's holds it too,
    and the review would show that branch's work as the pull request's.
  - The bare commit before the branch: a branch just cut from the head to stack on it is at the same
    commit, and comments would go to its session.
- **Tests:** each of the four; a stacked branch at the head and past it; two that fit; a detached `HEAD`;
  the base branch at the head; a main line as the head; a fork; a named branch behind; the same place
  from the main checkout and from the worktree; `*pr: #N*`'s message; and a flow where `r` opens on a
  worktree whose branch has another name.

## A tied worktree's file, as amended (2026-12-21)

A worktree whose branch was rebased, or amended, and not pushed yet holds the pull request's change,
but its `HEAD` neither is nor holds the head commit, so none of the four above fits it: the review
opens on the root it was asked from, as "None found" says, and shows the head's commit. On a main
checkout on another branch, far behind, `RET` then showed nearly every file read-only, in a buffer no
language server follows, where `M-.` said "M-. is undefined". The author, 2026-12-21, chose that
`RET` open the tied worktree's file where it is the version under review, and that `M-.` and `M-?` in
a read-only version say why they find nothing, and which key opens the file.

### `RET` compares the tied worktree's file

- **The review is unchanged:** its root, its two sides (the head's commit against where it left the
  base), where its comments go and what `o` opens stay as "None found" has them. Only `RET` changes.
- **The tied worktree** is the one worktree, other than the root, whose branch is tied to the head
  branch and does not hold the head commit, the first of these kinds that has exactly one:
  1. on a branch of the head branch's name, as rank 1 asks, but behind or rebased;
  2. on a branch that goes to the head branch, as rank 2 asks;
  3. on a branch the head commit was made on, as its reflog says, as rank 2 asks.

  A kind with two or more names none, and the kinds after it are not asked. A main line's head is
  tied by name only. A fork's has none. It is found by the same look as the four ranks, from the same
  listing and the same reading of the branches, with no git run of its own.
- **`RET` in such a review** compares the review's new side of the file with the tied worktree's
  file, its open buffer's text, else the file read as the root's is read (from its top, following no
  link, refused with a second name), in place of the root's:
  - **The same text:** the tied worktree's file opens at the line, as a file buffer, so its language
    server follows it as any file's of a trusted project does. The echo area says "#N's version, in
    TREE: the worktree of its branch, which does not hold its head", `TREE` its directory's name,
    escaped.
  - **Not the same, no such file, or too large to compare:** the new side shows read-only, as B has
    it. The root's file is not compared then.
- **Its trust is not asked** for the comparison: reading a file runs nothing. Its file opens as any
  file opens, and its project's language server starts only where that project is trusted.
- **Secrets:** the open buffer of the tied worktree's file is one more that must hold no secrets,
  before the jump is asked and when its answer comes, as the root's are.
- **The slot** may show the tied worktree's file once `RET` opened it, as what a jump puts there is
  the person's (C). Put back from memory, it is a file outside the review's root and is not shown
  again, as C says.

### `M-.` and `M-?` in a read-only version

- **A version of a file shown read-only,** a buffer of oso's own highlighted as its language's mode
  says (a review's side, a blame's file at a commit), keeps `M-.` and `M-?` in a keymap of their
  own, above its mode's: `lsp-find-definition` and `lsp-find-references`, which ask the host as
  anywhere else. No other key of the `lsp` layer is bound there, so `M-,` stays `previous-buffer`.
- **The host answers,** as no server follows such a buffer: in a review's side, "This is pull
  request #N's version of PATH, read-only, which no language server follows · o in the review
  opens the checkout's file" (for the old side, "the old side of PATH in SCOPE"); elsewhere, "No
  language server follows this buffer", as `M-x lsp-find-definition` said there before.
- **A version past the size the syntax worker highlights** is not highlighted, so it keeps no such
  keys: `M-.` there is undefined, as before.

### Public items

None. The tied worktree is a field of the tip crate's `PrFound`, and the keymap is the tip crate's.

### Changes to accepted ADRs

- **This ADR, "Decision":** "A file oso opens for the review is a file of that root" holds but for
  `RET` in a review whose head no worktree holds, which may open the tied worktree's file.
- **This ADR, A, "None found":** "B then holds: `RET` shows #N's version read-only wherever the
  checkout's file is another": the file compared is the tied worktree's where there is one.
- **[ADR 0138](0138-language-servers.md), "Keys in buffers a server follows":** `M-.` and `M-?` are
  also bound in a read-only version of a file, which no server follows, so that they say why.

### Alternatives

- **Count the tied worktree as the head's, and open the review on it:** its work tree is the head
  rebased onto a newer base, so the review would show the base's newer changes as the pull
  request's, and its new side would no longer be the head's.
- **Find a worktree whose tree is the head's tree:** a rebase onto a moved base changes the tree, so
  none would be found.
- **Check out the head in a new worktree** when none holds it: always the right version, but it
  writes a work tree, needs that tree trusted and its server's first index; not chosen.
- **A language server over a copy of the read-only version,** or **`M-.` sent through the root's
  file:** one file has no project around it, and the root's project is another version.

### Tests

- The look: a branch of the head's name behind, a branch that goes to the head branch amended, a
  branch rebased that made the head, and two that made it, which name none.
- The jump: a jump that names a tree reads its file, not the root's, and one it cannot open gives
  the side.
- The keys: `M-.` and `M-?` ask in a review's side, and nothing in a buffer of oso's own of no
  language.
- The words `RET` says, escaped.
